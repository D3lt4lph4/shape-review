//! The lexing rules of Java, on the loop that every language shares
//! ([`lexer`](crate::extract::syntax::lexer)): what Java does as most languages do comes from
//! there. Its own: a `$` is part of an identifier, and `"""` opens a text block that may hold
//! quotes and line breaks.

use crate::extract::syntax::lexer::{self, LexRules};
use crate::extract::syntax::scan;
use crate::extract::syntax::token::{Lexed, Token};

/// Splits `src` into tokens, dropping their positions. See [`lex`].
pub fn tokenize(src: &str) -> Vec<Token<'_>> {
    lex(src).tokens.into_iter().map(|t| t.token).collect()
}

/// Splits `src` into tokens. Never fails: unterminated comments and literals simply run to the
/// end of the line (or of the file for block comments and text blocks).
pub fn lex(src: &str) -> Lexed<'_> {
    lexer::lex(&JavaLex, src)
}

/// The lexing rules of Java: a `$` is part of an identifier, and `"""` opens a text block.
pub struct JavaLex;

impl LexRules for JavaLex {
    fn is_ident_start(&self, b: u8) -> bool {
        is_ident_byte(b)
    }

    fn is_ident_byte(&self, b: u8) -> bool {
        is_ident_byte(b)
    }

    fn double_quote(&self, bytes: &[u8], i: usize) -> usize {
        if bytes[i..].starts_with(b"\"\"\"") {
            skip_text_block(bytes, i)
        } else {
            scan::skip_quoted(bytes, i, b'"')
        }
    }
}

/// Bytes that can be part of an identifier. Bytes of non-ASCII characters count as identifier
/// bytes, so identifiers such as `Größe` stay in one piece.
fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80
}

/// Skips a `"""` text block that starts at `start`, including line breaks inside it.
fn skip_text_block(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 3;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
        } else if bytes[i..].starts_with(b"\"\"\"") {
            return i + 3;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idents(src: &str) -> Vec<&str> {
        tokenize(src)
            .into_iter()
            .filter_map(|t| match t {
                Token::Ident(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn line_comment_is_skipped_up_to_the_line_break() {
        assert_eq!(idents("a // import b\nc"), ["a", "c"]);
    }

    #[test]
    fn block_comment_is_skipped_across_lines() {
        assert_eq!(idents("a /* class\n import */ b"), ["a", "b"]);
    }

    #[test]
    fn unterminated_block_comment_runs_to_the_end() {
        assert_eq!(idents("a /* class b"), ["a"]);
    }

    #[test]
    fn string_with_keyword_and_escaped_quote() {
        let src = r#"x = "class \" import"; y"#;
        assert_eq!(idents(src), ["x", "y"]);
        assert!(tokenize(src).contains(&Token::Literal));
    }

    #[test]
    fn text_block_hides_its_content_and_quotes() {
        let src = "a = \"\"\"\n  class Foo { \"quoted\" \\\"\"\" import x;\n  \"\"\"; b";
        assert_eq!(idents(src), ["a", "b"]);
    }

    #[test]
    fn char_literals_with_quotes_and_slashes() {
        assert_eq!(
            idents(r"a = '\''; b = '/'; c = '\\'; d"),
            ["a", "b", "c", "d"]
        );
    }

    #[test]
    fn comment_markers_inside_strings_are_not_comments() {
        assert_eq!(idents(r#"a = "// not a comment"; b"#), ["a", "b"]);
    }

    #[test]
    fn numbers_are_literals() {
        assert_eq!(idents("x = 0x1FL + 1.5e3f; y"), ["x", "y"]);
    }

    #[test]
    fn symbols_and_non_ascii_identifiers() {
        let tokens = tokenize("Größe{}");
        assert_eq!(
            tokens,
            [
                Token::Ident("Größe"),
                Token::Symbol('{'),
                Token::Symbol('}')
            ]
        );
    }

    #[test]
    fn doc_comments_are_kept_apart_from_tokens() {
        let src = "/** Docs: class X */ a /* plain */ b /**/ c";
        let lexed = lex(src);
        assert_eq!(lexed.docs, [(0, 20)]);
        let words: Vec<_> = lexed.tokens.iter().map(|t| &src[t.start..t.end]).collect();
        assert_eq!(words, ["a", "b", "c"]);
    }

    #[test]
    fn unterminated_string_ends_at_the_line_break() {
        assert_eq!(idents("a = \"oops\nb"), ["a", "b"]);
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

    #[test]
    fn a_doc_needs_more_than_four_bytes_so_slash_star_star_star_slash_counts() {
        // `/***/` is five bytes: a doc. `/**/` is four: a plain comment.
        let src = "/***/ a /**/ b";
        assert_eq!(lex(src).docs, [(0, 5)]);
        assert_eq!(words(src), ["a", "b"]);
    }

    #[test]
    fn a_block_comment_opened_by_slash_star_slash_closes_at_the_next_star_slash() {
        // The `*/` inside `/*/` overlaps the opening and does not close it.
        let src = "a /*/ x */ b";
        assert_eq!(words(src), ["a", "b"]);
        assert!(lex(src).docs.is_empty());
    }

    #[test]
    fn a_dollar_is_part_of_an_identifier() {
        assert_eq!(idents("a$b $c d$"), ["a$b", "$c", "d$"]);
    }

    #[test]
    fn an_unterminated_string_stops_before_the_line_break() {
        let src = "a = \"x\nb";
        let lexed = lex(src);
        assert_eq!(lexed.tokens[2].token, Token::Literal);
        // The literal ends at the line break, which is not part of it.
        assert_eq!((lexed.tokens[2].start, lexed.tokens[2].end), (4, 6));
        assert_eq!(words(src), ["a", "=", "\"x", "b"]);
    }

    #[test]
    fn a_text_block_with_quotes_inside_is_one_literal() {
        let src = "a = \"\"\"\n say \"hi\" \"\" end\n\"\"\"; b";
        assert_eq!(words(src), ["a", "=", &src[4..28], ";", "b"]);
        assert_eq!(tokenize(src)[2], Token::Literal);
    }

    #[test]
    fn numbers_take_every_dot_and_letter() {
        // `1.5f` is one literal. Dots and letters after a digit all belong to the number, so
        // `0..n` is one literal too, and `0.. n` a literal `0..` and a name.
        assert_eq!(words("1.5f"), ["1.5f"]);
        assert_eq!(tokenize("0..n"), [Token::Literal]);
        assert_eq!(words("0.. n"), ["0..", "n"]);
    }

    #[test]
    fn a_backslash_as_the_last_byte_does_not_panic() {
        // A bare backslash is a symbol.
        assert_eq!(tokenize("a \\"), [Token::Ident("a"), Token::Symbol('\\')]);
        // In an unterminated string, char or text block it runs the literal to the end.
        for src in ["\"ab\\", "'\\", "\"\"\"x\\"] {
            let lexed = lex(src);
            assert_eq!(lexed.tokens.len(), 1, "{src}");
            assert_eq!(lexed.tokens[0].token, Token::Literal);
            assert_eq!(lexed.tokens[0].end, src.len(), "{src}");
        }
    }
}
