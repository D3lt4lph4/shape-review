//! The lexing rules of TypeScript, on the loop that every language shares
//! ([`lexer`](crate::extract::syntax::lexer)). It makes the same tokens as the others, so the
//! complexity counter can read them.
//!
//! What TypeScript adds:
//! - a template literal (`` `a ${b} c` ``) is one literal, however its `${}` parts nest, also
//!   when they hold strings, braces or other template literals. Its text stays in the source and
//!   can be read back from the token's span;
//! - a `/` starts a regular expression literal where an operand is expected (at the start, after
//!   an operator, `(`, `,`, or a word such as `return`), and is a division after an operand;
//! - `?.`, `??` and `=>` stay single symbols in a row (`?` `.`), as everywhere else in the
//!   project; the readers look at neighbours to tell them apart.

use crate::extract::syntax::lexer::{self, LexRules};
use crate::extract::syntax::scan::{skip_block_comment, skip_line_comment, skip_quoted};
use crate::extract::syntax::token::{Lexed, Spanned, Token};

/// Words after which a `/` starts a regular expression rather than a division.
const REGEX_AFTER: &[&str] = &[
    "return",
    "typeof",
    "instanceof",
    "in",
    "of",
    "new",
    "delete",
    "void",
    "throw",
    "case",
    "do",
    "else",
    "yield",
    "await",
];

/// Splits TypeScript `src` into tokens. Never fails: an unterminated comment, string or template
/// runs to the end of the line (strings) or of the source.
pub fn lex(src: &str) -> Lexed<'_> {
    lexer::lex(&TsLex, src)
}

/// The lexing rules of TypeScript: a `$` is part of an identifier, a backtick opens a template
/// literal, and a `/` opens a regular expression where an operand is expected.
pub struct TsLex;

impl LexRules for TsLex {
    fn is_ident_start(&self, b: u8) -> bool {
        is_ident_byte(b)
    }

    fn is_ident_byte(&self, b: u8) -> bool {
        is_ident_byte(b)
    }

    fn slash(&self, out: &Lexed<'_>, bytes: &[u8], i: usize) -> Option<usize> {
        regex_allowed(&out.tokens).then(|| skip_regex(bytes, i))
    }

    fn backtick(&self, bytes: &[u8], i: usize) -> Option<usize> {
        Some(skip_template(bytes, i))
    }
}

/// Bytes that can be part of an identifier (`$` and `_` included; non-ASCII too).
fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80
}

/// Whether a `/` after these tokens starts a regular expression: when no operand comes right
/// before it.
fn regex_allowed(tokens: &[Spanned<'_>]) -> bool {
    match tokens.last().map(|t| t.token) {
        None => true,
        Some(Token::Literal) => false,
        Some(Token::Ident(word)) => REGEX_AFTER.contains(&word),
        Some(Token::Symbol(c)) => !matches!(c, ')' | ']' | '}'),
    }
}

/// Skips a regular expression literal and its flags. A `/` inside a `[...]` class does not end
/// it; a line break ends an unterminated one.
fn skip_regex(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    let mut in_class = false;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'\n' => return i,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'/' if !in_class => {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                return i;
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// Skips a template literal that starts at the backtick `start`, with its `${ }` parts.
pub(super) fn skip_template(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'`' => return i + 1,
            b'$' if bytes.get(i + 1) == Some(&b'{') => i = skip_substitution(bytes, i + 2),
            _ => i += 1,
        }
    }
    bytes.len()
}

/// Skips the code of a `${ }` part, starting after its `{`; returns the index after its `}`.
fn skip_substitution(bytes: &[u8], mut i: usize) -> usize {
    let mut depth = 1usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b'\'' | b'"' => {
                i = skip_quoted(bytes, i, bytes[i]);
                continue;
            }
            b'`' => {
                i = skip_template(bytes, i);
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i = skip_line_comment(bytes, i);
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = skip_block_comment(bytes, i);
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(src: &str) -> Vec<String> {
        lex(src)
            .tokens
            .iter()
            .map(|t| match t.token {
                Token::Ident(w) => w.to_string(),
                Token::Symbol(c) => c.to_string(),
                Token::Literal => format!("<{}>", &src[t.start..t.end]),
            })
            .collect()
    }

    #[test]
    fn template_literals_with_nested_parts_are_one_literal() {
        let src = "a = `x ${b ? `y ${c({d: '}'})}` : '`'} z` + e";
        assert_eq!(
            words(src),
            [
                "a",
                "=",
                "<`x ${b ? `y ${c({d: '}'})}` : '`'} z`>",
                "+",
                "e"
            ]
        );
    }

    #[test]
    fn regex_and_division_are_told_apart() {
        assert_eq!(words("x = a / b / c"), ["x", "=", "a", "/", "b", "/", "c"]);
        assert_eq!(words("x = /a[/]b/gi.test(s)")[2], "</a[/]b/gi>");
        assert_eq!(words("return /x/"), ["return", "</x/>"]);
        assert_eq!(words("f(a) / 2"), ["f", "(", "a", ")", "/", "<2>"]);
        assert_eq!(words("s.replace(/\\//g, '')")[4], "</\\//g>");
    }

    #[test]
    fn comments_strings_and_docs() {
        let src = "/** Doc. */ a // b\n /* c */ 'd // e' \"f\" g";
        let lexed = lex(src);
        assert_eq!(lexed.docs, [(0, 11)]);
        assert_eq!(words(src), ["a", "<'d // e'>", "<\"f\">", "g"]);
    }

    #[test]
    fn optional_chaining_and_arrows_are_plain_symbols() {
        assert_eq!(
            words("a?.b ?? c => d"),
            ["a", "?", ".", "b", "?", "?", "c", "=", ">", "d"]
        );
        assert_eq!(words("$x _y #z"), ["$x", "_y", "#", "z"]);
    }

    #[test]
    fn unterminated_template_runs_to_the_end() {
        assert_eq!(words("a `b ${c"), ["a", "<`b ${c>"]);
    }

    // ----- characterization: edge cases a shared lexer could change -----

    #[test]
    fn a_template_nested_in_a_substitution_is_part_of_the_outer_one() {
        assert_eq!(words("`a ${ `${x}` } b` c"), ["<`a ${ `${x}` } b`>", "c"]);
    }

    #[test]
    fn slashes_and_quotes_in_a_template_are_text() {
        assert_eq!(words("`a // ' \" b` c"), ["<`a // ' \" b`>", "c"]);
        assert!(lex("`/** x */` c").docs.is_empty());
        // In a substitution, `//` starts a comment that runs to the line break.
        assert_eq!(words("`${ y // } \n } z` c"), ["<`${ y // } \n } z`>", "c"]);
    }

    #[test]
    fn a_slash_starts_a_regex_where_an_operand_is_expected() {
        assert_eq!(words("x = /a/g"), ["x", "=", "</a/g>"]);
        assert_eq!(words("f(/a/, /b/)"), ["f", "(", "</a/>", ",", "</b/>", ")"]);
        assert_eq!(words("return /a/"), ["return", "</a/>"]);
        assert_eq!(words("/[/]/"), ["</[/]/>"]);
    }

    #[test]
    fn a_slash_after_an_operand_is_a_division() {
        assert_eq!(words("a / b"), ["a", "/", "b"]);
        assert_eq!(
            words("(a) / 2 / 1"),
            ["(", "a", ")", "/", "<2>", "/", "<1>"]
        );
        assert_eq!(words("x[0] / y"), ["x", "[", "<0>", "]", "/", "y"]);
        // After a `}` too, even one that closes a block.
        assert_eq!(words("} /a/"), ["}", "/", "a", "/"]);
    }

    #[test]
    fn a_doc_needs_more_than_four_bytes() {
        let src = "/***/ a /**/ b";
        assert_eq!(lex(src).docs, [(0, 5)]);
        assert_eq!(words(src), ["a", "b"]);
    }
}
