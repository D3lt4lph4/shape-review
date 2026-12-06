//! The review page the service shows at `/`, and the layout worker it starts at
//! `/layout-worker.js` to lay out its maps in the browser: the copies built into the program, so
//! that the program is the whole service, or the files in a folder, read again on every request
//! while the page is being worked on (the built-in worker when the folder has none). Both are
//! made by `mockups/build-review-app.py`.

use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The name of the page's file, in `mockups/` and in a folder given with `--page`.
pub const PAGE_FILE: &str = "review-app.html";

/// The name of the layout worker's file, beside the page's.
pub const WORKER_FILE: &str = "layout-worker.js";

/// The page as it was when the program was built.
const BUILT: &[u8] = include_bytes!("../../mockups/review-app.html");

/// The layout worker as it was when the program was built.
const BUILT_WORKER: &[u8] = include_bytes!("../../mockups/layout-worker.js");

/// Where the page comes from.
#[derive(Debug, Clone)]
pub enum Page {
    /// The copy built into the program.
    Built,
    /// `<folder>/review-app.html`, read on every request, and `<folder>/layout-worker.js` when
    /// the folder has one.
    Folder(PathBuf),
}

/// A file of the page with the tag of its content, for a browser to keep it until it changes.
#[derive(Debug)]
pub struct Tagged {
    /// The file's bytes.
    pub body: Cow<'static, [u8]>,
    /// Its entity tag: a hash of its bytes, in quotes, as the `ETag` header has it.
    pub etag: String,
}

impl Page {
    /// The page's HTML, or `None` when the folder has no page file.
    pub fn html(&self) -> Option<Cow<'static, [u8]>> {
        match self {
            Page::Built => Some(Cow::Borrowed(BUILT)),
            Page::Folder(folder) => std::fs::read(folder.join(PAGE_FILE)).ok().map(Cow::Owned),
        }
    }

    /// The layout worker's script with its tag: the folder's file when it has one, else the
    /// built-in copy, whose tag is worked out once.
    pub fn worker(&self) -> Tagged {
        if let Page::Folder(folder) = self {
            if let Ok(bytes) = std::fs::read(folder.join(WORKER_FILE)) {
                let etag = etag_of(&bytes);
                return Tagged {
                    body: Cow::Owned(bytes),
                    etag,
                };
            }
        }
        static TAG: OnceLock<String> = OnceLock::new();
        Tagged {
            body: Cow::Borrowed(BUILT_WORKER),
            etag: TAG.get_or_init(|| etag_of(BUILT_WORKER)).clone(),
        }
    }
}

/// The entity tag of `bytes`: the first 16 bytes of their SHA-256, in hex, in quotes.
pub fn etag_of(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let hex: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("\"{hex}\"")
}

/// Whether an `If-None-Match` header names `etag` (or `*`): the browser's copy is still the one.
/// Weak tags (`W/"..."`) count as their strong form.
pub fn still_fresh(if_none_match: &[&str], etag: &str) -> bool {
    if_none_match
        .iter()
        .flat_map(|value| value.split(','))
        .map(|tag| tag.trim())
        .any(|tag| tag == "*" || tag.strip_prefix("W/").unwrap_or(tag) == etag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tag_follows_the_content() {
        let tag = etag_of(b"one");
        assert_eq!(tag.len(), 34);
        assert!(tag.starts_with('"') && tag.ends_with('"'));
        assert_eq!(tag, etag_of(b"one"));
        assert_ne!(tag, etag_of(b"two"));
        assert!(still_fresh(&[&tag], &tag));
        assert!(still_fresh(&[&format!("\"x\", W/{tag}")], &tag));
        assert!(still_fresh(&["*"], &tag));
        assert!(!still_fresh(&[], &tag));
        assert!(!still_fresh(&["\"x\""], &tag));
    }

    #[test]
    fn the_built_worker_holds_the_layout_code_and_its_licence() {
        let worker = Page::Built.worker();
        let text = String::from_utf8_lossy(&worker.body);
        assert!(text.starts_with("/* The layout worker"), "{}", &text[..80]);
        assert!(text[..1000].contains("Eclipse Public License 2.0"));
        assert!(text.contains("async function placeGraph(g)"));
        assert_eq!(worker.etag, etag_of(&worker.body));
    }

    #[test]
    fn a_page_folder_without_a_worker_falls_back_on_the_built_in_one() {
        let dir = std::env::temp_dir().join(format!("shape-page-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(PAGE_FILE), "<p>page</p>").unwrap();
        let folder = Page::Folder(dir.clone());
        assert_eq!(&*folder.html().unwrap(), b"<p>page</p>");
        let built = folder.worker();
        assert_eq!(&*built.body, BUILT_WORKER);
        assert_eq!(built.etag, Page::Built.worker().etag);
        std::fs::write(dir.join(WORKER_FILE), "self.onmessage = null;").unwrap();
        let own = folder.worker();
        assert_eq!(&*own.body, b"self.onmessage = null;");
        assert_eq!(own.etag, etag_of(b"self.onmessage = null;"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
