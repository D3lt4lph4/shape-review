//! Splits a Vue single-file component (`.vue`) into its blocks.
//!
//! A component holds up to two `<script>` blocks (one of them usually `<script setup>`), one
//! `<template>` and any number of `<style>` blocks, which are ignored. The blocks are found by
//! their top-level tags; the template may hold nested `<template>` tags (slots, `v-if` groups).
//!
//! The script code is read from a masked copy of the whole file in which everything outside the
//! script blocks is blanked (line breaks kept), so that byte offsets, and so line numbers, stay
//! those of the file.

/// One block: where its content starts and ends (between the tags), and the text of the
/// attributes of its opening tag.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Block {
    pub start: usize,
    pub end: usize,
    pub attrs: String,
}

impl Block {
    /// Whether the opening tag carries the attribute `name` (as `setup` in `<script setup>`).
    pub fn has_attr(&self, name: &str) -> bool {
        self.attrs
            .split(|c: char| c.is_whitespace() || c == '=')
            .any(|word| word == name)
    }
}

/// The blocks of a component.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sfc {
    pub scripts: Vec<Block>,
    pub template: Option<Block>,
    /// The first `<!-- -->` comment before any block: the component's doc, as a byte range of
    /// its text between the markers.
    pub comment: Option<(usize, usize)>,
}

/// Finds the blocks of the component `src`.
pub fn split(src: &str) -> Sfc {
    let bytes = src.as_bytes();
    let mut sfc = Sfc::default();
    let mut seen_block = false;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<!--") {
            let end = find(bytes, i + 4, b"-->").unwrap_or(bytes.len());
            if !seen_block && sfc.comment.is_none() {
                sfc.comment = Some((i + 4, end));
            }
            i = end + 3;
            continue;
        }
        if bytes[i] != b'<' || !bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        let name_end = (i + 1..bytes.len())
            .find(|&k| !(bytes[k].is_ascii_alphanumeric() || bytes[k] == b'-'))
            .unwrap_or(bytes.len());
        let name = src[i + 1..name_end].to_ascii_lowercase();
        let open_end = tag_end(bytes, name_end);
        let attrs = src[name_end..open_end.saturating_sub(1).max(name_end)]
            .trim()
            .trim_end_matches('/')
            .to_string();
        let start = open_end;
        let end = if name == "template" {
            matching_template_close(src, start)
        } else {
            find_close(src, start, &name)
        };
        seen_block = true;
        let block = Block { start, end, attrs };
        match name.as_str() {
            "script" => sfc.scripts.push(block),
            "template" if sfc.template.is_none() => sfc.template = Some(block),
            _ => {}
        }
        // Skip past the closing tag.
        i = src[end..].find('>').map_or(bytes.len(), |k| end + k + 1);
    }
    sfc
}

/// A copy of `src` in which every byte outside `blocks` is a space, line breaks kept.
pub fn mask(src: &str, blocks: &[&Block]) -> String {
    let mut out = Vec::with_capacity(src.len());
    for (at, &b) in src.as_bytes().iter().enumerate() {
        let inside = blocks
            .iter()
            .any(|block| at >= block.start && at < block.end);
        out.push(if inside || b == b'\n' { b } else { b' ' });
    }
    // Only whole characters are blanked or kept: block edges sit at ASCII `<` and `>`.
    String::from_utf8(out).unwrap_or_default()
}

/// The index after the `>` that ends an opening tag whose attributes start at `i`, with quoted
/// attribute values skipped.
fn tag_end(bytes: &[u8], mut i: usize) -> usize {
    let mut quote = None;
    while i < bytes.len() {
        match (quote, bytes[i]) {
            (None, b'"' | b'\'') => quote = Some(bytes[i]),
            (Some(q), b) if b == q => quote = None,
            (None, b'>') => return i + 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// The start of `</name` at or after `from` (ignoring case), or the end of the source.
fn find_close(src: &str, from: usize, name: &str) -> usize {
    let lower = src[from..].to_ascii_lowercase();
    lower
        .find(&format!("</{name}"))
        .map_or(src.len(), |k| from + k)
}

/// The start of the `</template>` that closes the template opened before `from`, counting the
/// nested `<template>` tags.
fn matching_template_close(src: &str, from: usize) -> usize {
    let bytes = src.as_bytes();
    let mut depth = 1usize;
    let mut i = from;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<!--") {
            i = find(bytes, i + 4, b"-->").map_or(bytes.len(), |k| k + 3);
            continue;
        }
        if bytes[i..].starts_with(b"</template") {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        } else if bytes[i..].starts_with(b"<template")
            && bytes
                .get(i + 9)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            let end = tag_end(bytes, i + 9);
            if !(end >= 2 && bytes[end - 2] == b'/') {
                depth += 1;
            }
            i = end;
            continue;
        }
        i += 1;
    }
    bytes.len()
}

fn find(bytes: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    (from..bytes.len()).find(|&k| bytes[k..].starts_with(what))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SFC: &str = "<!-- Shows one task. -->\n<template>\n  <div>\n    <template v-if=\"a\"><Foo @click=\"go\" /></template>\n  </div>\n</template>\n\n<script setup lang=\"ts\">\nconst a = 1 // </template>\n</script>\n<style scoped>\n.x { color: red }\n</style>\n";

    #[test]
    fn blocks_are_found_with_nested_templates() {
        let sfc = split(SFC);
        let template = sfc.template.clone().expect("a template");
        assert!(SFC[template.start..template.end].contains("<Foo @click=\"go\" />"));
        assert!(SFC[template.start..template.end]
            .trim_end()
            .ends_with("</div>"));
        assert_eq!(sfc.scripts.len(), 1);
        let script = &sfc.scripts[0];
        assert!(script.has_attr("setup"));
        assert_eq!(
            SFC[script.start..script.end].trim(),
            "const a = 1 // </template>"
        );
        let (from, to) = sfc.comment.expect("a comment");
        assert_eq!(SFC[from..to].trim(), "Shows one task.");
    }

    #[test]
    fn the_mask_keeps_offsets_and_lines() {
        let sfc = split(SFC);
        let masked = mask(SFC, &[&sfc.scripts[0]]);
        assert_eq!(masked.len(), SFC.len());
        assert_eq!(masked.lines().count(), SFC.lines().count());
        let at = masked.find("const").expect("script kept");
        assert_eq!(at, SFC.find("const").expect("in source"));
        assert!(!masked.contains("template") || masked.contains("// </template>"));
        assert!(!masked.contains("color"));
    }

    #[test]
    fn two_script_blocks() {
        let src = "<script lang=\"ts\">\nexport default { name: 'X' }\n</script>\n<script setup lang=\"ts\">\nconst b = 2\n</script>";
        let sfc = split(src);
        assert_eq!(sfc.scripts.len(), 2);
        assert!(!sfc.scripts[0].has_attr("setup"));
        assert!(sfc.scripts[1].has_attr("setup"));
        assert!(sfc.template.is_none());
    }
}
