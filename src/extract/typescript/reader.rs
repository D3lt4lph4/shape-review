//! Small helpers for reading the tokens of a TypeScript script: names, symbols, bracket matching,
//! statements (with or without semicolons), comma-separated lists and the values of literals.

use crate::extract::syntax::cursor::{LineIndex, TokenCursor};
use crate::extract::syntax::token::{Spanned, Token};

/// Symbols after which a line break does not end a statement: the expression goes on.
const OPEN_ENDS: &[char] = &[
    '=', ',', '(', '[', '{', '.', '+', '-', '*', '/', '%', '&', '|', '^', '!', '~', '?', ':', '<',
    '>',
];

/// Symbols that, at the start of a line, continue the statement of the line before.
const CONTINUING_SYMBOLS: &[char] = &[
    '.', '?', ')', ']', '}', ',', ':', '=', '+', '-', '*', '/', '%', '&', '|', '^', '<', '>', '(',
    '[',
];

/// Words that, at the start of a line, continue the statement of the line before.
const CONTINUING_WORDS: &[&str] = &[
    "as",
    "satisfies",
    "instanceof",
    "in",
    "of",
    "extends",
    "implements",
    "else",
    "catch",
    "finally",
];

/// Reads the tokens of one TypeScript source (a `.ts` file, or the masked script of a `.vue`).
pub struct TsReader<'a> {
    pub src: &'a str,
    pub toks: &'a [Spanned<'a>],
    lines: LineIndex,
}

impl<'a> TokenCursor<'a> for TsReader<'a> {
    fn src(&self) -> &'a str {
        self.src
    }
    fn toks(&self) -> &'a [Spanned<'a>] {
        self.toks
    }
    fn lines(&self) -> &LineIndex {
        &self.lines
    }
}

impl<'a> TsReader<'a> {
    pub fn new(src: &'a str, toks: &'a [Spanned<'a>]) -> Self {
        TsReader {
            src,
            toks,
            lines: LineIndex::new(src),
        }
    }

    pub fn len(&self) -> usize {
        self.toks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.toks.is_empty()
    }

    /// Whether `=>` starts at `i`.
    pub fn is_arrow(&self, i: usize) -> bool {
        self.is_sym(i, '=') && self.is_sym(i + 1, '>') && self.adjacent(i)
    }

    /// Whether the tokens `i` and `i + 1` touch (no space between them), as in `?.` or `=>`.
    pub fn adjacent(&self, i: usize) -> bool {
        match (self.toks.get(i), self.toks.get(i + 1)) {
            (Some(a), Some(b)) => a.end == b.start,
            _ => false,
        }
    }

    /// Whether the name at `i` follows a `.` (or `?.`): it is a member, not a variable.
    pub fn after_dot(&self, i: usize) -> bool {
        i > 0 && self.is_sym(i - 1, '.')
    }

    /// Whether a line break separates token `i` from the one before.
    pub fn newline_before(&self, i: usize) -> bool {
        match (
            i.checked_sub(1).and_then(|k| self.toks.get(k)),
            self.toks.get(i),
        ) {
            (Some(a), Some(b)) => self.src[a.end..b.start].contains('\n'),
            _ => false,
        }
    }

    /// The value of a `'...'` or `"..."` string literal at `i` (escapes kept as written), or the
    /// raw text inside a template literal without `${}` parts.
    pub fn string_value(&self, i: usize) -> Option<String> {
        if !self.is_literal(i) {
            return None;
        }
        let raw = self.raw(i);
        let quote = raw.chars().next()?;
        if !matches!(quote, '\'' | '"' | '`') || raw.len() < 2 {
            return None;
        }
        let inner = &raw[1..raw.len() - 1];
        if quote == '`' && inner.contains("${") {
            return None;
        }
        Some(inner.to_string())
    }

    /// The text inside a template literal at `i` (between the backticks), `${}` parts included.
    pub fn template_text(&self, i: usize) -> Option<&'a str> {
        let raw = self.raw(i);
        (self.is_literal(i) && raw.starts_with('`') && raw.len() >= 2)
            .then(|| &raw[1..raw.len() - 1])
    }

    /// Skips any bracket that opens at `i` (`(`, `[`, `{`); otherwise steps one token.
    pub fn skip_any(&self, i: usize) -> usize {
        match self.toks.get(i).map(|t| t.token) {
            Some(Token::Symbol('(')) => self.skip_balanced(i, '(', ')'),
            Some(Token::Symbol('[')) => self.skip_balanced(i, '[', ']'),
            Some(Token::Symbol('{')) => self.skip_balanced(i, '{', '}'),
            _ => i + 1,
        }
    }

    /// Given `toks[i]` is `<`, the index after the matching `>` of a list of type arguments. The
    /// `>` of `=>` does not count. Stops at `;` or `}` at the outer level, which cannot be in
    /// generics; braces of object types inside are skipped whole.
    pub fn skip_angle(&self, i: usize) -> usize {
        let mut depth = 0usize;
        let mut j = i;
        while j < self.toks.len() {
            match self.toks[j].token {
                Token::Symbol('<') => depth += 1,
                Token::Symbol('>')
                    if !(j > 0 && self.is_sym(j - 1, '=') && self.adjacent(j - 1)) =>
                {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return j + 1;
                    }
                }
                Token::Symbol(';' | '}') => return j,
                Token::Symbol('(' | '[' | '{') => j = self.skip_any(j) - 1,
                _ => {}
            }
            j += 1;
        }
        j
    }

    /// Whether the `<` at `i` opens type arguments rather than comparing: right after a name,
    /// with a matching `>` followed by `(`, `)`, `,`, `;`, `>`, `]`, `.`, `=` or the end.
    pub fn is_type_args(&self, i: usize) -> bool {
        if !self.is_sym(i, '<') || i == 0 {
            return false;
        }
        // The type parameters of an arrow function: `= <T,>(x: T) => x`, `async <T>(x) => x`.
        let opens_arrow = self.is_sym(i - 1, '=') || self.is_word(i - 1, "async");
        if opens_arrow {
            let end = self.skip_angle(i);
            return self.is_sym(end, '(') && self.is_sym(end - 1, '>');
        }
        if self.ident(i - 1).is_none() || !self.adjacent(i - 1) {
            return false;
        }
        let end = self.skip_angle(i);
        if end > self.toks.len() || !self.is_sym(end - 1, '>') {
            return false;
        }
        end == self.toks.len()
            || matches!(
                self.toks[end].token,
                Token::Symbol(
                    '(' | ')' | ',' | ';' | '>' | ']' | '.' | '=' | '|' | '&' | '{' | '}'
                )
            )
            || self.newline_before(end)
    }

    /// Splits `from..to` into top-level statements, ended by `;` or by a line break that cannot
    /// continue the statement (TypeScript lets semicolons out). Empty statements are dropped.
    pub fn statements(&self, from: usize, to: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut start = from;
        let mut i = from;
        while i < to {
            if i > start && self.newline_before(i) && self.ends_line(i) {
                out.push((start, i));
                start = i;
            }
            match self.toks[i].token {
                Token::Symbol(';') => {
                    if i > start {
                        out.push((start, i));
                    }
                    start = i + 1;
                    i += 1;
                }
                Token::Symbol('(' | '[' | '{') => i = self.skip_any(i).min(to),
                _ => i += 1,
            }
        }
        if start < to {
            out.push((start, to));
        }
        out
    }

    /// Whether a line break before token `i` ends the statement before it.
    pub fn ends_line(&self, i: usize) -> bool {
        let before_open = match self.toks[i - 1].token {
            Token::Symbol(c) => OPEN_ENDS.contains(&c),
            Token::Ident(w) => matches!(w, "as" | "satisfies" | "extends" | "implements"),
            Token::Literal => false,
        };
        let continues = match self.toks[i].token {
            Token::Symbol(c) => CONTINUING_SYMBOLS.contains(&c),
            Token::Ident(w) => CONTINUING_WORDS.contains(&w),
            Token::Literal => self.raw(i).starts_with('`'),
        };
        // `}` closing a block ends the statement whatever comes next on the line after.
        let closed_block = self.is_sym(i - 1, '}') && !continues;
        // `a: Set<number>` then `b?: string` on the next line: the `>` closes type arguments.
        let next_member = self.is_sym(i - 1, '>')
            && self.ident(i).is_some()
            && (self.is_sym(i + 1, ':') || (self.is_sym(i + 1, '?') && self.is_sym(i + 2, ':')));
        if next_member {
            return true;
        }
        closed_block || !(before_open || continues)
    }

    /// Splits `from..to` at the commas that are outside brackets (and outside `<...>` when
    /// `angles` is true, for parameter and type lists).
    pub fn split_commas(&self, from: usize, to: usize, angles: bool) -> Vec<(usize, usize)> {
        let mut parts = Vec::new();
        let mut start = from;
        let mut i = from;
        while i < to {
            match self.toks[i].token {
                Token::Symbol(',') => {
                    if i > start {
                        parts.push((start, i));
                    }
                    start = i + 1;
                    i += 1;
                }
                Token::Symbol('(' | '[' | '{') => i = self.skip_any(i).min(to),
                Token::Symbol('<') if angles || self.is_type_args(i) => {
                    i = self.skip_angle(i).max(i + 1).min(to)
                }
                _ => i += 1,
            }
        }
        if start < to {
            parts.push((start, to));
        }
        parts
    }

    /// The first index in `from..to` at bracket depth zero where `found` holds.
    pub fn find_top(&self, from: usize, to: usize, found: impl Fn(usize) -> bool) -> Option<usize> {
        let mut i = from;
        while i < to {
            if found(i) {
                return Some(i);
            }
            i = match self.toks[i].token {
                Token::Symbol('(' | '[' | '{') => self.skip_any(i),
                Token::Symbol('<') if self.is_type_args(i) => self.skip_angle(i).max(i + 1),
                _ => i + 1,
            };
        }
        None
    }

    /// The `=` of an assignment or initialiser at depth zero in `from..to` (not `==`, `=>`,
    /// `<=`, `>=`, `!=`).
    pub fn find_assign(&self, from: usize, to: usize) -> Option<usize> {
        self.find_top(from, to, |k| {
            let joined_after =
                self.adjacent(k) && (self.is_sym(k + 1, '=') || self.is_sym(k + 1, '>'));
            let joined_before = k > 0
                && self.adjacent(k - 1)
                && ['=', '!', '<', '>'].iter().any(|&c| self.is_sym(k - 1, c));
            self.is_sym(k, '=') && !joined_after && !joined_before
        })
    }

    /// The range of the doc comment right before token `i`, from the lexer's list of doc
    /// comments: after the token before, and not cut off from token `i` by a blank line.
    pub fn doc_before(&self, i: usize, docs: &[(usize, usize)]) -> Option<(usize, usize)> {
        let start = self.toks.get(i)?.start;
        let previous_end = i.checked_sub(1).map_or(0, |k| self.toks[k].end);
        let (from, to) = docs
            .iter()
            .rev()
            .find(|&&(from, to)| from >= previous_end && to <= start)
            .copied()?;
        let gap = &self.src[to..start];
        let lines: Vec<&str> = gap.split('\n').collect();
        let blank_line = lines.len() > 2
            && lines[1..lines.len() - 1]
                .iter()
                .any(|l| l.trim().is_empty());
        (!blank_line).then_some((from, to))
    }
}
