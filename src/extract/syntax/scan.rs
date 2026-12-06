//! The scanning steps that the lexers of several languages share: where a comment or a quoted
//! string that starts at a byte ends.

/// The index of the line break that ends a `//` comment (or the end of the source).
pub fn skip_line_comment(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |offset| start + offset)
}

/// The index just after the `*/` that closes the block comment opened at `start` (or the end of
/// the source). Comments do not nest: the first `*/` after the opening `/*` closes it.
pub fn skip_block_comment(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 2;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"*/") {
            return i + 2;
        }
        i += 1;
    }
    bytes.len()
}

/// Skips a string or char literal that starts with `quote` at `start`. A backslash escapes the
/// next byte. A line break ends an unterminated literal.
pub fn skip_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'\n' => return i,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}
