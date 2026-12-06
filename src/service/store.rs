//! The service's storage: which repository a name in a URL stands for (its last sync result,
//! in the database), where its folder is, and the check that a file the service reads or writes
//! is inside the data folder. A name from a URL never becomes a path by itself: the folder comes
//! from the repository's result. And the answer to a request the database fails.

use crate::hosting::db::Db;
use crate::review::state;
use crate::review::sync::repos_file::RepoEntry;
use crate::service::http::{plain_name, Answer};
use std::path::{Component, Path, PathBuf};

/// The end of the names of the map layout files that syncs of older versions left in the data
/// folder, which the service never serves.
pub const LAYOUT_SUFFIX: &str = ".layout.json";

/// The refusal of a request the database failed; what went wrong goes to the service's error
/// output only, without the database's address or password.
pub const DATABASE_FAILED: &str = "the database is not reachable";

/// The answer to a request the database failed: 500 [`DATABASE_FAILED`].
pub fn database_failed(error: &anyhow::Error) -> Answer {
    eprintln!(
        "database: {}",
        format!("{error:#}").replace(['\r', '\n'], " ")
    );
    Answer::error(500, DATABASE_FAILED)
}

/// Whether `path` is inside `data`: below it without any `..` or root on the way and, when it
/// exists, also once links are followed.
pub fn inside(data: &Path, path: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(data) else {
        return false;
    };
    if !rest.components().all(|c| matches!(c, Component::Normal(_))) {
        return false;
    }
    match (data.canonicalize(), path.canonicalize()) {
        (Ok(data), Ok(path)) => path.starts_with(data),
        (Err(_), Ok(_)) => false,
        // A file not written yet: the check above is all there is.
        (_, Err(_)) => true,
    }
}

/// The last sync result of the repository called `name` (an empty one before its first sync);
/// `Ok(None)` when there is no such repository, the answer to give when the database fails.
pub fn entry(db: &Db, name: &str) -> Result<Option<RepoEntry>, Answer> {
    db.conn()
        .and_then(|mut conn| state::settings::result(&mut *conn, name))
        .map_err(|e| database_failed(&e))
}

/// The folder of a repository, from its entry; refused (500) when it is not a plain name or not
/// inside the data folder.
pub fn repo_dir(data: &Path, entry: &RepoEntry) -> Result<PathBuf, Answer> {
    let dir = data.join(&entry.folder);
    if plain_name(&entry.folder) && inside(data, &dir) {
        Ok(dir)
    } else {
        Err(Answer::error(
            500,
            "the repository's folder is not inside the data folder",
        ))
    }
}

/// The file `name` in a repository's folder `dir`, when it is a plain name, not a layout file and
/// inside the data folder.
pub fn file_in(data: &Path, dir: &Path, name: &str) -> Option<PathBuf> {
    if !plain_name(name) || name.ends_with(LAYOUT_SUFFIX) {
        return None;
    }
    let path = dir.join(name);
    inside(data, &path).then_some(path)
}

/// A temporary folder for the tests of the service, emptied when it goes out of scope.
#[cfg(test)]
pub struct TestDir(pub PathBuf);

#[cfg(test)]
impl TestDir {
    /// A new empty folder named after `label`.
    pub fn new(label: &str) -> TestDir {
        let path = std::env::temp_dir().join(format!("shape-svc-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("creates the folder");
        TestDir(path)
    }

    /// Writes `content` to `relative`, making the folders on the way.
    pub fn write(&self, relative: &str, content: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("creates the folders");
        std::fs::write(path, content).expect("writes the file");
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_below_the_data_folder_is_inside() {
        let dir = TestDir::new("inside");
        dir.write("a/x.json", "{}");
        let data = dir.0.join("a");
        assert!(inside(&data, &data.join("x.json")));
        assert!(inside(&data, &data.join("not-yet.json")));
        assert!(!inside(&data, &data.join("..").join("a").join("x.json")));
        assert!(!inside(&data, &data.join("..")));
        assert!(!inside(&data, &dir.0.join("other.json")));
        assert!(!inside(&data, Path::new("elsewhere.json")));
    }

    #[test]
    fn a_file_name_must_be_plain_and_not_a_layout() {
        let dir = TestDir::new("file-in");
        let data = dir.0.clone();
        let repo = data.join("r");
        assert!(file_in(&data, &repo, "project.json").is_some());
        for bad in ["..", "../x.json", "x.layout.json", ".hidden", "a/b", ""] {
            assert!(file_in(&data, &repo, bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_folder_outside_the_data_folder_is_refused() {
        let dir = TestDir::new("repo-dir");
        let entry = |folder: &str| RepoEntry {
            name: "r".into(),
            folder: folder.into(),
            ..RepoEntry::default()
        };
        assert_eq!(repo_dir(&dir.0, &entry("r")).unwrap(), dir.0.join("r"));
        for bad in ["..", "../r", "a/b", ""] {
            assert_eq!(
                repo_dir(&dir.0, &entry(bad)).unwrap_err().status,
                500,
                "{bad}"
            );
        }
    }
}
