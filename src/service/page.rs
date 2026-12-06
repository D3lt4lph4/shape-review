//! The review page the service shows at `/`: the copy built into the program, so that the
//! program is the whole service, or the file in a folder, read again on every request while the
//! page is being worked on.

use std::borrow::Cow;
use std::path::PathBuf;

/// The name of the page's file, in `mockups/` and in a folder given with `--page`.
pub const PAGE_FILE: &str = "review-app.html";

/// The page as it was when the program was built.
const BUILT: &[u8] = include_bytes!("../../mockups/review-app.html");

/// Where the page comes from.
#[derive(Debug, Clone)]
pub enum Page {
    /// The copy built into the program.
    Built,
    /// `<folder>/review-app.html`, read on every request.
    Folder(PathBuf),
}

impl Page {
    /// The page's HTML, or `None` when the folder has no page file.
    pub fn html(&self) -> Option<Cow<'static, [u8]>> {
        match self {
            Page::Built => Some(Cow::Borrowed(BUILT)),
            Page::Folder(folder) => std::fs::read(folder.join(PAGE_FILE)).ok().map(Cow::Owned),
        }
    }
}
