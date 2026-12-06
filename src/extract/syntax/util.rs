//! Small steps that more than one reader takes.

/// A short, stable digest of a text (64-bit FNV-1a, in hexadecimal): the content id of a
/// declaration that is only a part of its file.
pub fn digest(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// Appends `name` to `list` unless it is there already.
pub fn add_once(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|n| n == name) {
        list.push(name.to_string());
    }
}

/// Splits a path at its first `src/` folder: the folder before it (empty, or ending in `/`) and
/// the path inside it. `None` when the path has no `src` folder.
pub fn src_split(path: &str) -> Option<(&str, &str)> {
    if let Some(rest) = path.strip_prefix("src/") {
        return Some(("", rest));
    }
    path.find("/src/")
        .map(|at| (&path[..at + 1], &path[at + 5..]))
}
