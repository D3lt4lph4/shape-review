//! `GET /api/repos/{name}/compare?base=<ref>&head=<ref>`: the graph that compares `head` with
//! `base` in the repository's mirror, in the format of a synced branch graph. The refs are
//! checked and resolved, and the graph built and kept, by `review::compare`; here are the query,
//! the kept file looked up first, and the wait for a comparison computed by
//! [`crate::service::compare`].

use crate::graph::tables::TablePaths;
use crate::hosting::settings::{check_name, Settings};
use crate::model::Language;
use crate::review::compare::{self, Refused};
use crate::review::sync::{data_dir, mirror};
use crate::service::compare::Outcome;
use crate::service::http::{decode_path, Answer, Incoming};
use crate::service::routes::repos::no_repository;
use crate::service::store;
use crate::service::Context;

/// The answer when the time limit passed while the comparison is still computed.
pub const STILL_RUNNING: &str = "the comparison is still being computed: ask again in a moment";

/// The two refs of the query, `base` and `head`, each given once, decoded and checked by
/// [`compare::check_ref`]; no other key.
pub fn refs_of(query: &str) -> Result<(String, String), String> {
    let (mut base, mut head) = (None, None);
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let slot = match key {
            "base" => &mut base,
            "head" => &mut head,
            _ => return Err("the only query keys are base and head".to_string()),
        };
        if slot.is_some() {
            return Err(format!("{key} is given twice"));
        }
        let value = decode_path(value).ok_or_else(|| format!("{key} is not well encoded"))?;
        *slot = Some(value);
    }
    let base = base.filter(|b| !b.is_empty()).ok_or("base is needed")?;
    let head = head.filter(|h| !h.is_empty()).ok_or("head is needed")?;
    compare::check_ref("base", &base)?;
    compare::check_ref("head", &head)?;
    Ok((base, head))
}

/// Answers a comparison of the repository `name`.
pub fn compare(ctx: &Context, request: &Incoming, name: &str) -> Answer {
    let (base, head) = match refs_of(&request.query) {
        Ok(refs) => refs,
        Err(refused) => return Answer::error(400, &refused),
    };
    let data = data_dir(&ctx.home);
    let Some(entry) = store::entry(&data, name) else {
        return no_repository();
    };
    if check_name(&entry.name).is_err() {
        return no_repository();
    }
    let dir = match store::repo_dir(&data, &entry) {
        Ok(dir) => dir,
        Err(refused) => return refused,
    };
    let lang = match Settings::load(&ctx.home) {
        Ok(settings) => settings
            .repo(&entry.name)
            .and_then(|r| r.lang.as_deref())
            .and_then(Language::from_name),
        Err(_) => return Answer::error(500, "the settings cannot be read"),
    };
    let mirror = mirror::path(&ctx.home, &entry.name);
    let comparison = match compare::prepare(&mirror, &dir, lang, &base, &head) {
        Ok(comparison) => comparison,
        Err(refused) => return refusal(refused),
    };
    if let Some(kept) = compare::read_kept(&comparison) {
        return Answer::new(200, "application/json", kept);
    }
    let key = comparison.file.display().to_string();
    let repo = entry.name.clone();
    let task = Box::new(move || {
        compare::compute(&mirror, &repo, &comparison, &TablePaths::default()).map_err(|e| {
            eprintln!("comparison of {repo} failed: {e:#}");
            "the comparison failed".to_string()
        })
    });
    match ctx.compare.ask(&key, task, ctx.compare_limit) {
        Outcome::Done(bytes) => Answer::new(200, "application/json", bytes.to_vec()),
        Outcome::StillRunning => Answer::error(504, STILL_RUNNING),
        Outcome::Failed(why) => Answer::error(500, &why),
        Outcome::Panicked => Answer::error(500, "the comparison failed"),
    }
}

/// The answer to a comparison that is not made.
fn refusal(refused: Refused) -> Answer {
    match refused {
        Refused::BadRef(why) => Answer::error(400, &why),
        Refused::NoMirror => Answer::error(
            409,
            "this repository has not been synced yet: there is nothing to compare",
        ),
        Refused::NoSuchRef(side) => Answer::error(
            404,
            &format!("{side} names no branch or commit of this repository"),
        ),
        Refused::NoHistory => Answer::error(422, "base and head share no history"),
        Refused::Failed(e) => {
            eprintln!("comparison refused: {e:#}");
            Answer::error(500, "the comparison could not be prepared")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_holds_base_and_head_once() {
        assert_eq!(
            refs_of("base=main&head=feat%2Fx").unwrap(),
            ("main".to_string(), "feat/x".to_string())
        );
        assert_eq!(
            refs_of("head=abc1234&base=main").unwrap(),
            ("main".to_string(), "abc1234".to_string())
        );
        let refused = [
            ("", "base is needed"),
            ("head=main", "base is needed"),
            ("base=main", "head is needed"),
            ("base=&head=main", "base is needed"),
            ("base&head=main", "base is needed"),
            (
                "base=main&head=x&x=1",
                "the only query keys are base and head",
            ),
            (
                "base=main&head=x&Base=y",
                "the only query keys are base and head",
            ),
            ("base=main&base=x&head=y", "base is given twice"),
            ("base=%zz&head=x", "base is not well encoded"),
            (
                "base=-x&head=main",
                "base is not a branch name or a commit id of 7 to 40 hex digits",
            ),
            (
                "base=%2Dx&head=main",
                "base is not a branch name or a commit id of 7 to 40 hex digits",
            ),
            (
                "base=main&head=a..b",
                "head is not a branch name or a commit id of 7 to 40 hex digits",
            ),
            (
                "base=HEAD~1&head=main",
                "base is not a branch name or a commit id of 7 to 40 hex digits",
            ),
            (
                "base=x:y&head=main",
                "base is not a branch name or a commit id of 7 to 40 hex digits",
            ),
            (
                "base=main%20x&head=main",
                "base is not a branch name or a commit id of 7 to 40 hex digits",
            ),
            (
                "base=main%0A&head=main",
                "base is not a branch name or a commit id of 7 to 40 hex digits",
            ),
            (
                "base=main@%7B1%7D&head=main",
                "base is not a branch name or a commit id of 7 to 40 hex digits",
            ),
        ];
        for (query, expected) in refused {
            assert_eq!(refs_of(query).unwrap_err(), expected, "{query}");
        }
    }
}
