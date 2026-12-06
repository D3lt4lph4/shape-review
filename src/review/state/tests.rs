//! Tests of the settings and the sync results in the database, each in a schema of its own.

use super::settings::{self, change, read, result, results, updated, write, write_result};
use super::test_db;
use crate::hosting::db::Db;
use crate::hosting::settings::{Platform, PlatformKind, Repo, Settings};
use crate::review::manage::{self, RepoFields};
use crate::review::sync::repos_file::RepoEntry;
use std::sync::Barrier;

fn platform(name: &str, kind: PlatformKind) -> Platform {
    Platform {
        name: name.to_string(),
        kind,
        host: None,
        cli: true,
        token_env: None,
    }
}

fn repo(name: &str, platform: Option<&str>) -> Repo {
    Repo {
        name: name.to_string(),
        source: format!("https://example.com/team/{name}.git"),
        platform: platform.map(str::to_string),
        project: None,
        target: None,
        lang: None,
        branches: true,
        enabled: true,
    }
}

fn now(db: &Db) -> Settings {
    read(&mut *db.conn().unwrap()).unwrap()
}

fn names(settings: &Settings) -> (Vec<&str>, Vec<&str>) {
    (
        settings.platforms.iter().map(|p| p.name.as_str()).collect(),
        settings.repos.iter().map(|r| r.name.as_str()).collect(),
    )
}

#[test]
fn the_settings_read_back_in_the_order_they_were_added() {
    let (_schema, db) = test_db("order");
    assert_eq!(now(&db), Settings::default());
    let mut lab = platform("lab", PlatformKind::Gitlab);
    lab.host = Some("gitlab.example.com:8443".into());
    lab.cli = false;
    lab.token_env = Some("LAB_TOKEN".into());
    let mut beta = repo("beta", Some("lab"));
    beta.project = Some("team/beta".into());
    beta.target = Some("develop".into());
    beta.lang = Some("rust".into());
    beta.branches = false;
    beta.enabled = false;
    let written = Settings {
        platforms: vec![lab, platform("zed", PlatformKind::Git)],
        repos: vec![repo("zulu", None), beta, repo("alpha", Some("zed"))],
    };
    let copy = written.clone();
    let (returned, ()) = change(&db, move |s| {
        *s = copy;
        Ok(())
    })
    .unwrap();
    assert_eq!(returned, written);
    assert_eq!(now(&db), written);
    // Written again unchanged, the order holds; a new one goes last.
    change(&db, |s| s.add_repo(repo("mid", None))).unwrap();
    assert_eq!(
        names(&now(&db)),
        (vec!["lab", "zed"], vec!["zulu", "beta", "alpha", "mid"])
    );
}

#[test]
fn every_change_of_the_settings_goes_through_a_transaction() {
    let (_schema, db) = test_db("changes");
    change(&db, |s| {
        s.put_platform(platform("lab", PlatformKind::Gitlab), false)
    })
    .unwrap();
    change(&db, |s| {
        s.put_platform(platform("hub", PlatformKind::Github), false)
    })
    .unwrap();
    let refused = change(&db, |s| {
        s.put_platform(platform("lab", PlatformKind::Git), false)
    });
    assert_eq!(
        refused.unwrap_err().to_string(),
        "there is already a platform called `lab`"
    );
    // Replaced in place: it keeps its place.
    let mut replaced = platform("lab", PlatformKind::Gitlab);
    replaced.host = Some("git.example.com".into());
    change(&db, |s| s.put_platform(replaced.clone(), true)).unwrap();
    assert_eq!(now(&db).platforms[0], replaced);
    assert_eq!(names(&now(&db)).0, ["lab", "hub"]);

    change(&db, |s| s.add_repo(repo("a", Some("lab")))).unwrap();
    change(&db, |s| s.add_repo(repo("b", None))).unwrap();
    let unknown = change(&db, |s| s.add_repo(repo("c", Some("nope"))));
    assert_eq!(
        unknown.unwrap_err().to_string(),
        "there is no platform called `nope`; add it with `shape platform add`"
    );
    change(&db, |s| {
        let r = s.repo_mut("a")?;
        r.target = Some("dev".into());
        r.enabled = false;
        Ok(())
    })
    .unwrap();
    let a = now(&db).repo("a").cloned().unwrap();
    assert_eq!((a.target.as_deref(), a.enabled), (Some("dev"), false));

    let used = change(&db, |s| s.remove_platform("lab"));
    assert_eq!(
        used.unwrap_err().to_string(),
        "the platform `lab` is used by a; change or remove them first"
    );
    let (_, removed) = change(&db, |s| s.remove_repo("a")).unwrap();
    assert_eq!(removed.name, "a");
    change(&db, |s| s.remove_platform("lab")).unwrap();
    assert_eq!(names(&now(&db)), (vec!["hub"], vec!["b"]));
    let missing = change(&db, |s| s.remove_repo("a"));
    assert_eq!(
        missing.unwrap_err().to_string(),
        "there is no repository called `a`"
    );
}

#[test]
fn the_table_refuses_to_remove_a_platform_in_use_as_the_settings_do() {
    let (_schema, db) = test_db("foreign");
    change(&db, |s| {
        s.put_platform(platform("lab", PlatformKind::Gitlab), false)?;
        s.add_repo(repo("b", Some("lab")))?;
        s.add_repo(repo("a", Some("lab")))
    })
    .unwrap();
    // Settings that leave the platform out but keep its repositories, written without the check.
    let mut settings = now(&db);
    let expected = settings
        .clone()
        .remove_platform("lab")
        .unwrap_err()
        .to_string();
    settings.platforms.clear();
    let refused = db
        .transaction(|t| {
            settings::lock(t)?;
            write(t, &settings)
        })
        .unwrap_err()
        .to_string();
    assert_eq!(refused, expected);
    assert_eq!(
        refused,
        "the platform `lab` is used by b, a; change or remove them first"
    );
    assert_eq!(names(&now(&db)), (vec!["lab"], vec!["b", "a"]));
}

#[test]
fn a_refused_change_leaves_nothing() {
    let (_schema, db) = test_db("refused");
    change(&db, |s| s.add_repo(repo("a", None))).unwrap();
    let before = now(&db);
    let refused = change(&db, |s| -> anyhow::Result<()> {
        s.add_repo(repo("b", None))?;
        anyhow::bail!("changed my mind")
    });
    assert_eq!(refused.unwrap_err().to_string(), "changed my mind");
    // The check runs before writing: a repository naming an unknown platform is refused.
    let unchecked = change(&db, |s| {
        s.repos.push(repo("c", Some("nowhere")));
        Ok(())
    });
    assert!(unchecked.is_err());
    assert_eq!(now(&db), before);
}

#[test]
fn the_sync_results_are_kept_apart_from_the_settings() {
    let (_schema, db) = test_db("results");
    let mut conn = db.conn().unwrap();
    assert!(results(&mut *conn).unwrap().is_empty());
    assert_eq!(updated(&mut *conn).unwrap(), None);
    change(&db, |s| {
        s.add_repo(repo("a", None))?;
        s.add_repo(repo("b", None))
    })
    .unwrap();
    // Never synced: an empty result, with what the settings say.
    let listed = results(&mut *conn).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(
        (listed[1].name.as_str(), listed[1].folder.as_str()),
        ("b", "b")
    );
    assert_eq!(listed[1].source, "https://example.com/team/b.git");
    assert_eq!(listed[1].source_kind, "url");
    assert!(listed[1].enabled && listed[1].last_sync.is_none());
    assert!(updated(&mut *conn).unwrap().is_some());

    let entry = RepoEntry {
        name: "b".into(),
        folder: "b".into(),
        outcome: Some("ok".into()),
        open: 3,
        classes: Some(7),
        seconds: 1.5,
        ..RepoEntry::default()
    };
    write_result(&mut *conn, &entry).unwrap();
    let kept = result(&mut *conn, "b").unwrap().unwrap();
    assert_eq!((kept.open, kept.classes, kept.seconds), (3, Some(7), 1.5));
    assert_eq!(kept.source, "https://example.com/team/b.git");
    assert_eq!(result(&mut *conn, "nope").unwrap(), None);
    // A change of the settings keeps the result, and the settings win for what they say.
    change(&db, |s| {
        s.repo_mut("b")?.enabled = false;
        Ok(())
    })
    .unwrap();
    let kept = result(&mut *conn, "b").unwrap().unwrap();
    assert_eq!((kept.open, kept.enabled), (3, false));
    assert_eq!(
        results(&mut *conn)
            .unwrap()
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    // The result of a repository removed meanwhile goes nowhere.
    change(&db, |s| s.remove_repo("b")).unwrap();
    write_result(&mut *conn, &entry).unwrap();
    assert_eq!(results(&mut *conn).unwrap().len(), 1);
}

#[test]
fn changes_made_together_are_all_kept() {
    let (_schema, db) = test_db("together");
    let home = std::env::temp_dir().join(format!("shape-state-together-{}", std::process::id()));
    let count = 12;
    let start = Barrier::new(count);
    std::thread::scope(|s| {
        for i in 0..count {
            let (db, home, start) = (&db, &home, &start);
            s.spawn(move || {
                let fields = RepoFields {
                    source: Some(format!("https://example.com/o/r{i}.git")),
                    ..RepoFields::default()
                };
                start.wait();
                manage::add_repo(db, home, format!("r{i}"), fields, true).unwrap();
            });
        }
    });
    let settings = now(&db);
    let mut added: Vec<&str> = settings.repos.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(added.len(), count);
    // The order is the order they were added in, the same everywhere it is read.
    let listed = manage::list_repos(&db, &home).unwrap();
    let in_list: Vec<&str> = listed.json["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(in_list, added);
    let shown = results(&mut *db.conn().unwrap()).unwrap();
    assert_eq!(
        shown.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        added
    );
    added.sort_unstable();
    let mut expected: Vec<String> = (0..count).map(|i| format!("r{i}")).collect();
    expected.sort_unstable();
    assert_eq!(added, expected);
}
