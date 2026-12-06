//! The tokens every lexer makes, whatever the language.

/// One token of source code.
///
/// `Ident` borrows its text from the source (`&'a str`): no copy is made, and the compiler
/// guarantees the tokens cannot outlive the source string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token<'a> {
    /// A name or keyword, such as `class` or `Foo`.
    Ident(&'a str),
    /// A single punctuation character, such as `{` or `.`.
    Symbol(char),
    /// A string, text block, char or number literal. Its content is dropped.
    Literal,
}

/// A token with its position in the source (byte offsets, `start..end`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spanned<'a> {
    pub token: Token<'a>,
    pub start: usize,
    pub end: usize,
}

/// The result of lexing: the tokens, plus the byte ranges of the doc comments.
///
/// Doc comments are kept apart from the tokens, so words inside them are never read as code, but
/// a reader can still find the one that sits before a declaration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lexed<'a> {
    pub tokens: Vec<Spanned<'a>>,
    /// The doc comments of what follows them: `/** */`, and in Rust runs of `///` lines.
    pub docs: Vec<(usize, usize)>,
    /// The doc comments of what encloses them (Rust's `//!` and `/*! */`); empty elsewhere.
    pub inner_docs: Vec<(usize, usize)>,
}
