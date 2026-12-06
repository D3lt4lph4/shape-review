//! The one lexing loop, for every language.
//!
//! It does not understand any language. It splits text into identifiers, single-character symbols
//! and literals, and skips what is not code: comments, and the inside of strings. That way a word
//! in a comment or a string is never read as code, which is what a regular expression over the
//! raw text gets wrong.
//!
//! What differs from one language to another is asked of its [`LexRules`]: what an identifier
//! is, which comments are doc comments, and the literals only it has. The default methods are
//! what most languages do; a language overrides the ones where it differs.

use super::scan;
use super::token::{Lexed, Spanned, Token};

/// What a rule found at a byte: a token that ends at an index, or text to skip up to an index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step<'a> {
    Token(Token<'a>, usize),
    Skip(usize),
}

/// The lexing rules of one language. Every index is a byte offset in the source; a method that
/// returns an end gives the offset just after what it read, never past the end of the source.
pub trait LexRules {
    /// Whether `b` can start an identifier.
    fn is_ident_start(&self, b: u8) -> bool;

    /// Whether `b` can be part of an identifier.
    fn is_ident_byte(&self, b: u8) -> bool;

    /// A `//` comment was read at `start..end`: record it if it is a doc comment. `out` holds
    /// every token before it. No line comment is a doc comment by default.
    fn line_comment(&self, _out: &mut Lexed<'_>, _src: &str, _start: usize, _end: usize) {}

    /// Reads the block comment opened at `start`, records it if it is a doc comment, and returns
    /// its end. By default comments do not nest, and `/** ... */` is a doc comment (`/**/`, an
    /// empty ordinary comment, is not).
    fn block_comment(&self, out: &mut Lexed<'_>, src: &str, start: usize) -> usize {
        let bytes = src.as_bytes();
        let end = scan::skip_block_comment(bytes, start);
        if bytes[start..].starts_with(b"/**") && end - start > 4 {
            out.docs.push((start, end));
        }
        end
    }

    /// A `/` at `i` that opens no comment: the end of the literal it starts, if it starts one
    /// (a regular expression). `out` holds every token before it.
    fn slash(&self, _out: &Lexed<'_>, _bytes: &[u8], _i: usize) -> Option<usize> {
        None
    }

    /// The end of the string that the `"` at `i` opens. By default a line break ends an
    /// unterminated string.
    fn double_quote(&self, bytes: &[u8], i: usize) -> usize {
        scan::skip_quoted(bytes, i, b'"')
    }

    /// What the `'` at `i` opens: by default a literal, read like a string.
    fn single_quote<'a>(&self, src: &'a str, i: usize) -> Step<'a> {
        Step::Token(Token::Literal, scan::skip_quoted(src.as_bytes(), i, b'\''))
    }

    /// The end of the literal that the backtick at `i` opens, if a backtick opens one.
    fn backtick(&self, _bytes: &[u8], _i: usize) -> Option<usize> {
        None
    }

    /// The end of the number that starts at `i`. By default digits, letters (hex digits and
    /// suffixes such as `10L`) and every `.` belong to it.
    fn number_end(&self, bytes: &[u8], i: usize) -> usize {
        let mut i = i;
        while i < bytes.len() && (self.is_ident_byte(bytes[i]) || bytes[i] == b'.') {
            i += 1;
        }
        i
    }

    /// A word starts at `i` (its first byte can start an identifier): the token it is and where
    /// it ends, when it is something else than a plain identifier.
    fn word<'a>(&self, _src: &'a str, _i: usize) -> Option<(Token<'a>, usize)> {
        None
    }
}

/// Splits `src` into tokens by the rules of a language. Never fails: an unterminated comment or
/// literal runs to the end of its line or of the source, as its rule says.
pub fn lex<'a, R: LexRules>(rules: &R, src: &'a str) -> Lexed<'a> {
    // Working on bytes is safe: every byte that is special to a lexer is ASCII, and in UTF-8 an
    // ASCII byte never occurs inside a multi-byte character.
    let bytes = src.as_bytes();
    let mut out = Lexed::default();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        let start = i;
        let token = match b {
            _ if b.is_ascii_whitespace() => {
                i += 1;
                None
            }
            b'/' if next == Some(b'/') => {
                i = scan::skip_line_comment(bytes, i);
                rules.line_comment(&mut out, src, start, i);
                None
            }
            b'/' if next == Some(b'*') => {
                i = rules.block_comment(&mut out, src, start);
                None
            }
            b'/' => match rules.slash(&out, bytes, i) {
                Some(end) => {
                    i = end;
                    Some(Token::Literal)
                }
                None => {
                    i += 1;
                    Some(Token::Symbol('/'))
                }
            },
            b'"' => {
                i = rules.double_quote(bytes, i);
                Some(Token::Literal)
            }
            b'\'' => match rules.single_quote(src, i) {
                Step::Token(token, end) => {
                    i = end;
                    Some(token)
                }
                Step::Skip(end) => {
                    i = end;
                    None
                }
            },
            b'`' => match rules.backtick(bytes, i) {
                Some(end) => {
                    i = end;
                    Some(Token::Literal)
                }
                None => {
                    i += 1;
                    Some(Token::Symbol('`'))
                }
            },
            b'0'..=b'9' => {
                i = rules.number_end(bytes, i);
                Some(Token::Literal)
            }
            _ if rules.is_ident_start(b) => match rules.word(src, i) {
                Some((token, end)) => {
                    i = end;
                    Some(token)
                }
                None => {
                    while i < bytes.len() && rules.is_ident_byte(bytes[i]) {
                        i += 1;
                    }
                    // `start..i` only ever cuts between whole characters, so slicing cannot panic.
                    Some(Token::Ident(&src[start..i]))
                }
            },
            _ => {
                i += 1;
                Some(Token::Symbol(char::from(b)))
            }
        };
        if let Some(token) = token {
            out.tokens.push(Spanned {
                token,
                start,
                end: i,
            });
        }
    }
    out
}
