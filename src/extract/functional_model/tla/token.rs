//! The tokens of a TLA+ file, and of the `.cfg` files beside it, with their comments kept apart.
//!
//! The lexer that the programming languages share does not fit: in TLA+ `//` and `'` are operators,
//! comments start with `\*` or `(*`, and the column a token stands in has a meaning.

use crate::extract::syntax::cursor::LineIndex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenKind {
    /// A name or a word of the language, such as `DOMAIN`.
    Name,
    Number,
    Text,
    Operator,
    /// Four dashes or more: a line between two groups of definitions, or around a module's name.
    SeparatorLine,
    /// Four equal signs or more.
    ModuleEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Token<'a> {
    pub kind: TokenKind,
    pub written: &'a str,
    /// Where it starts, in bytes from the start of the file.
    pub offset: usize,
    /// Both count from 1.
    pub line: usize,
    pub column: usize,
}

impl<'a> Token<'a> {
    pub fn name(&self) -> Option<&'a str> {
        (self.kind == TokenKind::Name).then_some(self.written)
    }

    /// Whether it is this word or this operator.
    pub fn is(&self, written: &str) -> bool {
        matches!(self.kind, TokenKind::Name | TokenKind::Operator) && self.written == written
    }

    pub fn opens_bracket(&self) -> bool {
        self.kind == TokenKind::Operator && matches!(self.written, "(" | "[" | "{" | "<<")
    }

    pub fn closes_bracket(&self) -> bool {
        self.kind == TokenKind::Operator && matches!(self.written, ")" | "]" | "}" | ">>")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommentKind {
    /// `\*`, to the end of the line.
    Line,
    /// `(* ... *)`.
    Block,
}

/// One line of a comment, without what opens and closes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CommentLine<'a> {
    pub kind: CommentKind,
    pub text: &'a str,
    pub line: usize,
    /// Whether no token stands before it on its line.
    pub is_alone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct TokenizedFile<'a> {
    pub tokens: Vec<Token<'a>>,
    pub comment_lines: Vec<CommentLine<'a>>,
}

/// The operators of several signs, each before those it starts with.
const LONG_OPERATORS: [&str; 34] = [
    "-+->", "<=>", "|->", "::=", "...", "/\\", "\\/", "[]", "<>", "<<", ">>", "=>", "==", "=<",
    "<=", ">=", "<-", "->", "~>", "/=", "..", "::", ":=", ":>", "@@", "||", "|-", "|=", "//", "%%",
    "##", "&&", "++", "--",
];
const SMALLEST_LINE_OF_SIGNS: usize = 4;

/// Splits a file into tokens. It never fails: a comment or a text without its end runs to the end
/// of the file or of its line.
pub(super) fn tokenize(text: &str) -> TokenizedFile<'_> {
    let lines: LineIndex = LineIndex::new(text);
    let mut file: TokenizedFile = TokenizedFile::default();
    let mut offset: usize = 0;
    while let Some(sign) = text[offset..].chars().next() {
        let rest: &str = &text[offset..];
        if sign.is_whitespace() {
            offset += sign.len_utf8();
        } else if rest.starts_with("\\*") {
            let length: usize = rest.find('\n').unwrap_or(rest.len());
            add_comment(
                &mut file,
                CommentKind::Line,
                &rest[2..length],
                offset,
                &lines,
            );
            offset += length;
        } else if rest.starts_with("(*") {
            let length: usize = block_comment_length(rest);
            let inside: &str = rest[2..length]
                .strip_suffix("*)")
                .unwrap_or(&rest[2..length]);
            add_comment(&mut file, CommentKind::Block, inside, offset, &lines);
            offset += length;
        } else {
            let follows_subscripted: bool = file.tokens.last().is_some_and(|token: &Token| {
                matches!(token.written, "]" | ">>") && token.offset + token.written.len() == offset
            });
            let (kind, length): (TokenKind, usize) = token_at(rest, follows_subscripted);
            let line: usize = lines.line_of_offset(offset);
            let line_start: usize = text[..offset]
                .rfind('\n')
                .map_or(0, |line_break: usize| line_break + 1);
            file.tokens.push(Token {
                kind,
                written: &rest[..length],
                offset,
                line,
                column: text[line_start..offset].chars().count() + 1,
            });
            offset += length;
        }
    }
    file
}

/// The kind and the length of the token `rest` starts with. The `_` of `[Next]_vars` or `WF_vars` is
/// not a part of the name after it; `follows_subscripted` says that a closing bracket is just before.
fn token_at(rest: &str, follows_subscripted: bool) -> (TokenKind, usize) {
    for (sign, kind) in [('-', TokenKind::SeparatorLine), ('=', TokenKind::ModuleEnd)] {
        let length: usize = rest.len() - rest.trim_start_matches(sign).len();
        if length >= SMALLEST_LINE_OF_SIGNS {
            return (kind, length);
        }
    }
    if rest.starts_with('"') {
        return (TokenKind::Text, text_length(rest));
    }
    if rest.starts_with('_') && follows_subscripted {
        return (TokenKind::Operator, 1);
    }
    if rest.starts_with("WF_") || rest.starts_with("SF_") {
        return (TokenKind::Operator, 3);
    }
    let word_length: usize = rest
        .find(|sign: char| !sign.is_alphanumeric() && sign != '_')
        .unwrap_or(rest.len());
    if word_length > 0 {
        let word: &str = &rest[..word_length];
        // `1stPlace` is a name.
        let kind: TokenKind = if word.contains(char::is_alphabetic) {
            TokenKind::Name
        } else if word.contains(|sign: char| sign != '_') {
            TokenKind::Number
        } else {
            TokenKind::Operator
        };
        return (kind, word_length);
    }
    if let Some(operator) = LONG_OPERATORS
        .iter()
        .find(|operator: &&&str| rest.starts_with(**operator))
    {
        return (TokenKind::Operator, operator.len());
    }
    if let Some(after_backslash) = rest.strip_prefix('\\') {
        let letter_count: usize = after_backslash
            .find(|sign: char| !sign.is_ascii_alphabetic())
            .unwrap_or(after_backslash.len());
        return (TokenKind::Operator, 1 + letter_count);
    }
    let sign_length: usize = rest.chars().next().map_or(0, char::len_utf8);
    (TokenKind::Operator, sign_length)
}

/// The length of the text that `rest` starts with, its quotes included.
fn text_length(rest: &str) -> usize {
    let mut is_escaped: bool = false;
    for (offset, sign) in rest.char_indices().skip(1) {
        match sign {
            '\n' => return offset,
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' => return offset + 1,
            _ => {}
        }
    }
    rest.len()
}

/// The length of the block comment that `rest` starts with. Block comments nest.
fn block_comment_length(rest: &str) -> usize {
    let mut depth: usize = 0;
    let mut offset: usize = 0;
    while let Some(sign) = rest[offset..].chars().next() {
        if rest[offset..].starts_with("(*") {
            depth += 1;
            offset += 2;
        } else if rest[offset..].starts_with("*)") {
            depth -= 1;
            offset += 2;
            if depth == 0 {
                return offset;
            }
        } else {
            offset += sign.len_utf8();
        }
    }
    rest.len()
}

fn add_comment<'a>(
    file: &mut TokenizedFile<'a>,
    kind: CommentKind,
    inside: &'a str,
    offset: usize,
    lines: &LineIndex,
) {
    let first_line: usize = lines.line_of_offset(offset);
    let shares_first_line: bool = file
        .tokens
        .last()
        .is_some_and(|token: &Token| token.line == first_line);
    for (line_index, text) in inside.split('\n').enumerate() {
        file.comment_lines.push(CommentLine {
            kind,
            // A comment may be drawn as a box of stars.
            text: text.trim().trim_matches('*').trim(),
            line: first_line + line_index,
            is_alone: line_index > 0 || !shares_first_line,
        });
    }
}

/// The index of the token that closes the bracket opened at `opening_index`, or the last index.
pub(super) fn closing_index(tokens: &[Token], opening_index: usize) -> usize {
    let mut depth: usize = 0;
    for (index, token) in tokens.iter().enumerate().skip(opening_index) {
        if token.opens_bracket() {
            depth += 1;
        } else if token.closes_bracket() {
            depth -= 1;
            if depth == 0 {
                return index;
            }
        }
    }
    tokens.len() - 1
}

/// The stretches of `tokens` between the separators that stand in no bracket.
pub(super) fn split_outside_brackets<'t, 'a>(
    tokens: &'t [Token<'a>],
    separator: &str,
) -> Vec<&'t [Token<'a>]> {
    let mut stretches: Vec<&[Token]> = Vec::new();
    let mut start: usize = 0;
    let mut index: usize = 0;
    while index < tokens.len() {
        if tokens[index].opens_bracket() {
            index = closing_index(tokens, index);
        } else if tokens[index].is(separator) {
            stretches.push(&tokens[start..index]);
            start = index + 1;
        }
        index += 1;
    }
    stretches.push(&tokens[start..]);
    stretches
}

/// The tokens as they are written, without the comments between them, on one line.
pub(super) fn written_on_one_line(tokens: &[Token]) -> String {
    let mut line: String = String::new();
    let mut previous_end: Option<usize> = None;
    for token in tokens {
        if previous_end.is_some_and(|end: usize| end < token.offset) {
            line.push(' ');
        }
        line.push_str(token.written);
        previous_end = Some(token.offset + token.written.len());
    }
    line
}
