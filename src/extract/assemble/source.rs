//! The source text of each method, as written: the lines it spans, cut from its file.
//!
//! The readers only note where a method starts and how many lines it has (or, for code gathered
//! from several places such as a Vue component's `setup`, the line spans it is made of); the
//! text itself is cut here, once the file is parsed, so that every language gets it the same way.

use crate::extract::contract::{MethodDecl, ParsedFile};

/// Fills `source` on every method of the file from the file's text.
pub fn fill(parsed: &mut ParsedFile, text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    for decl in &mut parsed.types {
        for method in &mut decl.methods {
            method.source = method_source(method, &lines);
        }
    }
}

/// The lines of one method: its spans when it has some, else `lines` lines from `line`.
fn method_source(method: &MethodDecl, lines: &[&str]) -> String {
    let spans = if method.spans.is_empty() {
        vec![(method.line, method.lines)]
    } else {
        merged(&method.spans)
    };
    spans
        .iter()
        .flat_map(|&(first, count)| cut(lines, first, count))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The lines `first..first + count` (1-based), as far as the file goes.
fn cut<'a>(lines: &[&'a str], first: usize, count: usize) -> Vec<&'a str> {
    let from = first.saturating_sub(1).min(lines.len());
    let to = (from + count).min(lines.len());
    lines[from..to].to_vec()
}

/// The spans sorted by their first line, with spans that overlap or touch joined, so that no
/// line is given twice.
fn merged(spans: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut sorted: Vec<(usize, usize)> = spans.iter().copied().filter(|s| s.1 > 0).collect();
    sorted.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (first, count) in sorted {
        match out.last_mut() {
            Some((at, len)) if first <= *at + *len => {
                *len = (*len).max(first + count - *at);
            }
            _ => out.push((first, count)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::contract::TypeDecl;

    fn file_with(methods: Vec<MethodDecl>) -> ParsedFile {
        ParsedFile {
            types: vec![TypeDecl {
                name: "A".into(),
                methods,
                ..TypeDecl::default()
            }],
            ..ParsedFile::default()
        }
    }

    #[test]
    fn a_method_gets_its_lines_as_written() {
        let text = "class A {\r\n  void run() {\r\n      go( 1 );\r\n  }\r\n}\r\n";
        let mut parsed = file_with(vec![MethodDecl {
            line: 2,
            lines: 3,
            ..MethodDecl::default()
        }]);
        fill(&mut parsed, text);
        assert_eq!(
            parsed.types[0].methods[0].source,
            "  void run() {\n      go( 1 );\n  }"
        );
    }

    #[test]
    fn spans_are_joined_in_order_without_repeating_a_line() {
        let text = "a\nb\nc\nd\ne\nf\n";
        let mut parsed = file_with(vec![MethodDecl {
            line: 1,
            lines: 6,
            spans: vec![(5, 1), (1, 2), (2, 1)],
            ..MethodDecl::default()
        }]);
        fill(&mut parsed, text);
        assert_eq!(parsed.types[0].methods[0].source, "a\nb\ne");
    }

    #[test]
    fn a_span_past_the_end_of_the_file_is_cut_short() {
        assert_eq!(cut(&["x", "y"], 2, 5), ["y"]);
        assert!(cut(&["x"], 4, 2).is_empty());
    }
}
