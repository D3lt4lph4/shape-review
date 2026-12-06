//! The lexing rules of Rust, on the loop that every language shares
//! ([`lexer`](crate::extract::syntax::lexer)). It makes the same tokens as the others, so the
//! complexity counter and the token helpers work on them.
//!
//! What Rust does its own way:
//! - block comments nest (`/* a /* b */ c */`);
//! - `///` and `/** */` are outer doc comments, `//!` and `/*! */` inner ones (the doc of the
//!   module they sit in). Consecutive `///` lines are kept as one range;
//! - strings may span lines, and raw strings (`r"..."`, `r#"..."#`), byte strings (`b"..."`,
//!   `br"..."`), C strings (`c"..."`) and byte chars (`b'x'`) are literals;
//! - a `'` starts either a char literal (`'a'`, `'\n'`) or a lifetime or loop label (`'a`,
//!   `'outer`). Lifetimes and labels are dropped: they never matter for the shape of the code;
//! - a raw identifier `r#type` is the identifier `type`;
//! - a number takes a `.` only when a digit follows, so `0..n` and `pair.0.len()` stay apart.

use crate::extract::syntax::lexer::{self, LexRules, Step};
use crate::extract::syntax::token::{Lexed, Token};

/// What the Rust lexer gives: the tokens, the `///` runs and `/** */` comments (the doc of the
/// item that follows) in `docs`, and the `//!` runs and `/*! */` comments (the doc of the
/// enclosing module) in `inner_docs`.
pub type RustLexed<'a> = Lexed<'a>;

/// Which list a doc comment goes to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Doc {
    Outer,
    Inner,
}

/// Splits `src` into tokens. Never fails: unterminated comments and literals run to the end.
pub fn lex(src: &str) -> RustLexed<'_> {
    lexer::lex(&RustLex, src)
}

/// The lexing rules of Rust (see the top of this file for what differs from the others).
pub struct RustLex;

impl LexRules for RustLex {
    fn is_ident_start(&self, b: u8) -> bool {
        is_ident_start(b)
    }

    fn is_ident_byte(&self, b: u8) -> bool {
        is_ident_byte(b)
    }

    fn line_comment(&self, out: &mut Lexed<'_>, src: &str, start: usize, end: usize) {
        let bytes = src.as_bytes();
        let doc = match (bytes.get(start + 2), bytes.get(start + 3)) {
            (Some(b'/'), Some(b'/')) => None, // `////` is a plain comment
            (Some(b'/'), _) => Some(Doc::Outer),
            (Some(b'!'), _) => Some(Doc::Inner),
            _ => None,
        };
        if let Some(doc) = doc {
            push_doc(out, src, doc, start, end, true);
        }
    }

    fn block_comment(&self, out: &mut Lexed<'_>, src: &str, start: usize) -> usize {
        let bytes = src.as_bytes();
        let end = skip_block_comment(bytes, start);
        let doc = match (bytes.get(start + 2), bytes.get(start + 3)) {
            (Some(b'*'), Some(b'*' | b'/')) => None, // `/***` and `/**/`
            (Some(b'*'), _) => Some(Doc::Outer),
            (Some(b'!'), _) => Some(Doc::Inner),
            _ => None,
        };
        if let Some(doc) = doc {
            push_doc(out, src, doc, start, end, false);
        }
        end
    }

    /// A string may span lines.
    fn double_quote(&self, bytes: &[u8], i: usize) -> usize {
        skip_string(bytes, i + 1)
    }

    /// A char literal, or a lifetime or label, which is dropped, or a lone quote.
    fn single_quote<'a>(&self, src: &'a str, i: usize) -> Step<'a> {
        let bytes = src.as_bytes();
        match char_literal_end(src, i) {
            Some(end) => Step::Token(Token::Literal, end),
            None if bytes.get(i + 1).copied().is_some_and(is_ident_start) => {
                let mut end = i + 1;
                while end < bytes.len() && is_ident_byte(bytes[end]) {
                    end += 1;
                }
                Step::Skip(end)
            }
            None => Step::Token(Token::Symbol('\''), i + 1),
        }
    }

    fn number_end(&self, bytes: &[u8], i: usize) -> usize {
        number_end(bytes, i)
    }

    /// A literal written with a letter prefix (`r"..."`, `b'x'`), or a raw identifier:
    /// `r#type` is the identifier `type`.
    fn word<'a>(&self, src: &'a str, i: usize) -> Option<(Token<'a>, usize)> {
        let bytes = src.as_bytes();
        if let Some(end) = prefixed_literal_end(src, i) {
            return Some((Token::Literal, end));
        }
        let raw = bytes[i] == b'r'
            && bytes.get(i + 1) == Some(&b'#')
            && bytes.get(i + 2).is_some_and(|&c| is_ident_start(c));
        if !raw {
            return None;
        }
        let name_start = i + 2;
        let mut end = name_start;
        while end < bytes.len() && is_ident_byte(bytes[end]) {
            end += 1;
        }
        Some((Token::Ident(&src[name_start..end]), end))
    }
}

/// Adds a doc comment. A `///` (or `//!`) line that follows the previous one of the same kind
/// with only whitespace between is merged into it, so a doc block is one range.
fn push_doc(out: &mut Lexed<'_>, src: &str, doc: Doc, start: usize, end: usize, line: bool) {
    let list = match doc {
        Doc::Outer => &mut out.docs,
        Doc::Inner => &mut out.inner_docs,
    };
    if line {
        if let Some(last) = list.last_mut() {
            let between = &src[last.1..start];
            let last_is_line = src[last.0..].starts_with("//");
            let no_token_between = out.tokens.last().is_none_or(|t| t.end <= last.0);
            if last_is_line && no_token_between && between.trim().is_empty() {
                last.1 = end;
                return;
            }
        }
    }
    list.push((start, end));
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b >= 0x80
}

/// Bytes that can be part of an identifier; non-ASCII bytes count, as in the Java lexer.
fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// The index just after the `*/` that closes a block comment, counting nested comments.
fn skip_block_comment(bytes: &[u8], start: usize) -> usize {
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    bytes.len()
}

/// Skips the rest of a `"` string whose content starts at `from`. A backslash escapes the next
/// byte; line breaks are part of the string.
fn skip_string(bytes: &[u8], from: usize) -> usize {
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// Skips a raw string whose `#` signs start at `from` (just after `r`): `#"..."#`.
fn skip_raw_string(bytes: &[u8], from: usize) -> usize {
    let hashes = bytes[from..].iter().take_while(|&&b| b == b'#').count();
    let mut i = from + hashes + 1; // after the opening quote
    while i < bytes.len() {
        if bytes[i] == b'"'
            && bytes[i + 1..]
                .iter()
                .take(hashes)
                .filter(|&&b| b == b'#')
                .count()
                == hashes
        {
            return i + 1 + hashes;
        }
        i += 1;
    }
    bytes.len()
}

/// The end of a literal written with a letter prefix at `at`: `r"..."`, `r#"..."#`, `b"..."`,
/// `br"..."`, `c"..."`, `cr#"..."#` or `b'x'`. `None` when the letters are an identifier.
fn prefixed_literal_end(src: &str, at: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let rest = &bytes[at..];
    let raw_from = |skip: usize| -> Option<usize> {
        let after = &rest[skip..];
        let hashes = after.iter().take_while(|&&b| b == b'#').count();
        (after.get(hashes) == Some(&b'"')).then(|| skip_raw_string(bytes, at + skip))
    };
    match rest {
        [b'r', b'"' | b'#', ..] => raw_from(1),
        [b'b' | b'c', b'r', b'"' | b'#', ..] => raw_from(2),
        [b'b' | b'c', b'"', ..] => Some(skip_string(bytes, at + 2)),
        [b'b', b'\'', ..] => char_literal_end(src, at + 1),
        _ => None,
    }
}

/// The end of a char literal starting with the `'` at `at`, or `None` when the quote starts a
/// lifetime or a label instead: `'a'` and `'\n'` are chars, `'a` is a lifetime.
fn char_literal_end(src: &str, at: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    if bytes.get(at + 1) == Some(&b'\\') {
        // An escape: run to the closing quote on the same line.
        let mut i = at + 2;
        while i < bytes.len() && bytes[i] != b'\n' {
            if bytes[i] == b'\'' && i > at + 2 {
                return Some(i + 1);
            }
            i += 1;
        }
        return Some(i);
    }
    let c = src.get(at + 1..)?.chars().next()?;
    let after = at + 1 + c.len_utf8();
    (bytes.get(after) == Some(&b'\'') && c != '\'').then_some(after + 1)
}

/// The end of a number: digits, letters (hex digits, suffixes such as `u8`, exponents), `_`,
/// and a `.` only when a digit follows it.
fn number_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        let decimal_point = b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
        if is_ident_byte(b) || decimal_point {
            i += 1;
        } else {
            break;
        }
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(src: &str) -> Vec<Token<'_>> {
        lex(src).tokens.into_iter().map(|t| t.token).collect()
    }

    fn idents(src: &str) -> Vec<&str> {
        tokens(src)
            .into_iter()
            .filter_map(|t| match t {
                Token::Ident(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn comments_are_skipped_and_block_comments_nest() {
        assert_eq!(idents("a // fn b\nc"), ["a", "c"]);
        assert_eq!(idents("a /* x /* fn y */ still */ b"), ["a", "b"]);
        assert_eq!(idents("a /* unterminated"), ["a"]);
    }

    #[test]
    fn lifetimes_and_labels_are_dropped_but_chars_are_literals() {
        assert_eq!(tokens("&'a str"), [Token::Symbol('&'), Token::Ident("str")]);
        assert_eq!(idents("'outer: loop { break 'outer; }"), ["loop", "break"]);
        assert_eq!(
            tokens("x = 'a'; y = '\\n'; z = '\\''; w = '{';"),
            [
                Token::Ident("x"),
                Token::Symbol('='),
                Token::Literal,
                Token::Symbol(';'),
                Token::Ident("y"),
                Token::Symbol('='),
                Token::Literal,
                Token::Symbol(';'),
                Token::Ident("z"),
                Token::Symbol('='),
                Token::Literal,
                Token::Symbol(';'),
                Token::Ident("w"),
                Token::Symbol('='),
                Token::Literal,
                Token::Symbol(';'),
            ]
        );
        assert_eq!(
            idents("fn f<'a, 'b: 'a>(x: &'a T) -> &'b U"),
            ["fn", "f", "x", "T", "U"]
        );
        // A non-ASCII char literal.
        assert_eq!(idents("c == 'é' || d"), ["c", "d"]);
    }

    #[test]
    fn strings_raw_strings_and_byte_strings_hide_their_content() {
        assert_eq!(idents("a = \"fn x() { \\\" }\nstill\"; b"), ["a", "b"]);
        assert_eq!(idents("a = r\"fn \\ x\"; b"), ["a", "b"]);
        assert_eq!(idents("a = r#\"say \"fn\" here\"#; b"), ["a", "b"]);
        assert_eq!(idents("a = r##\"x \"# still\"##; b"), ["a", "b"]);
        assert_eq!(
            idents("a = b\"fn\"; c = br\"x\"; d = b'q'; e = c\"z\"; f"),
            ["a", "c", "d", "e", "f"]
        );
        // `r`, `b` and `br` alone are identifiers.
        assert_eq!(idents("r + b + br"), ["r", "b", "br"]);
    }

    #[test]
    fn raw_identifiers_lose_their_prefix() {
        assert_eq!(idents("let r#type = 1;"), ["let", "type"]);
    }

    #[test]
    fn numbers_keep_ranges_and_tuple_fields_apart() {
        assert_eq!(
            tokens("0..n"),
            [
                Token::Literal,
                Token::Symbol('.'),
                Token::Symbol('.'),
                Token::Ident("n")
            ]
        );
        assert_eq!(idents("pair.0.len()"), ["pair", "len"]);
        assert_eq!(tokens("1.5e3f64"), [Token::Literal]);
        assert_eq!(tokens("0xFF_u8"), [Token::Literal]);
    }

    #[test]
    fn doc_comments_are_kept_apart_and_line_runs_merge() {
        let src = "//! Module doc.\n//! More.\n\n/// Item doc.\n/// Second line.\n// plain\nfn a() {}\n/** Block doc. */ fn b() {}\n//// not a doc\n/**/ fn c() {}";
        let lexed = lex(src);
        assert_eq!(lexed.inner_docs.len(), 1);
        let inner = lexed.inner_docs[0];
        assert_eq!(&src[inner.0..inner.1], "//! Module doc.\n//! More.");
        let docs: Vec<&str> = lexed.docs.iter().map(|&(a, b)| &src[a..b]).collect();
        assert_eq!(
            docs,
            ["/// Item doc.\n/// Second line.", "/** Block doc. */"]
        );
    }

    #[test]
    fn doc_runs_split_at_code() {
        let src = "/// One.\nfn a() {}\n/// Two.\nfn b() {}";
        assert_eq!(lex(src).docs.len(), 2);
    }

    // ----- characterization: edge cases a shared lexer could change -----

    /// The source text of each token.
    fn words(src: &str) -> Vec<&str> {
        lex(src)
            .tokens
            .iter()
            .map(|t| &src[t.start..t.end])
            .collect()
    }

    fn doc_texts<'a>(src: &'a str, ranges: &[(usize, usize)]) -> Vec<&'a str> {
        ranges.iter().map(|&(a, b)| &src[a..b]).collect()
    }

    #[test]
    fn a_raw_identifier_is_the_bare_name_but_its_span_starts_at_the_r() {
        let lexed = lex("x r#type");
        assert_eq!(lexed.tokens[1].token, Token::Ident("type"));
        assert_eq!((lexed.tokens[1].start, lexed.tokens[1].end), (2, 8));
    }

    #[test]
    fn a_lifetime_is_dropped_and_a_char_is_a_literal() {
        assert!(tokens("'a").is_empty());
        assert_eq!(tokens("'a'"), [Token::Literal]);
        assert_eq!(tokens("'a 'a'"), [Token::Literal]);
        assert_eq!(words("'a' 'b"), ["'a'"]);
    }

    #[test]
    fn a_nested_block_comment_is_one_comment_and_one_doc() {
        let src = "/** outer /* inner */ still */ fn a";
        let lexed = lex(src);
        assert_eq!(
            doc_texts(src, &lexed.docs),
            ["/** outer /* inner */ still */"]
        );
        assert_eq!(words(src), ["fn", "a"]);
    }

    #[test]
    fn three_stars_and_an_empty_block_comment_are_not_docs() {
        // Unlike Java, `/***/` is no doc either.
        let src = "/*** x */ a /**/ b /***/ c";
        let lexed = lex(src);
        assert!(lexed.docs.is_empty());
        assert!(lexed.inner_docs.is_empty());
        assert_eq!(words(src), ["a", "b", "c"]);
    }

    #[test]
    fn line_docs_merge_across_whitespace_but_not_across_a_token_or_a_plain_comment() {
        // A blank line between two `///` lines still merges them.
        let src = "/// a\n\n/// b\nx\n/// c\n// plain\n/// d\n//// e\n/// f";
        let lexed = lex(src);
        assert_eq!(
            doc_texts(src, &lexed.docs),
            ["/// a\n\n/// b", "/// c", "/// d", "/// f"]
        );
    }

    #[test]
    fn inner_line_docs_go_to_their_own_list() {
        let src = "//! m\n//! n\n/// o\n/*! p */";
        let lexed = lex(src);
        assert_eq!(
            doc_texts(src, &lexed.inner_docs),
            ["//! m\n//! n", "/*! p */"]
        );
        assert_eq!(doc_texts(src, &lexed.docs), ["/// o"]);
    }

    #[test]
    fn raw_byte_and_byte_char_literals_are_single_literals() {
        assert_eq!(words("r#\"a\"b\"# x"), ["r#\"a\"b\"#", "x"]);
        assert_eq!(words("b'x' br\"x\" y"), ["b'x'", "br\"x\"", "y"]);
        assert_eq!(tokens("b'x' br\"x\""), [Token::Literal, Token::Literal]);
    }

    #[test]
    fn a_range_stays_three_tokens_and_a_decimal_one() {
        assert_eq!(words("0..n"), ["0", ".", ".", "n"]);
        assert_eq!(words("1.5"), ["1.5"]);
    }

    #[test]
    fn a_dollar_is_a_symbol() {
        assert_eq!(tokens("$x"), [Token::Symbol('$'), Token::Ident("x")]);
    }

    #[test]
    fn symbols_paths_and_question_marks() {
        assert_eq!(
            tokens("a::b()?"),
            [
                Token::Ident("a"),
                Token::Symbol(':'),
                Token::Symbol(':'),
                Token::Ident("b"),
                Token::Symbol('('),
                Token::Symbol(')'),
                Token::Symbol('?'),
            ]
        );
    }
}
