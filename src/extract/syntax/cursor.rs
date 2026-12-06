//! Looking at the tokens of one file: the small questions every reader asks ("is token `i` this
//! word?", "where does this bracket close?", "which line is this?"), written once.
//!
//! A reader holds its source, its tokens and a [`LineIndex`], says so by implementing the three
//! first methods of [`TokenCursor`], and gets the rest. What differs from one language to another
//! (how generics close, what counts as a member access, where a statement ends) stays in each
//! reader, under its own name.

use super::token::{Spanned, Token};

/// Where every line of a source starts, for turning byte offsets into line numbers.
#[derive(Debug, Clone)]
pub struct LineIndex(Vec<usize>);

impl LineIndex {
    pub fn new(src: &str) -> Self {
        LineIndex(
            std::iter::once(0)
                .chain(src.match_indices('\n').map(|(at, _)| at + 1))
                .collect(),
        )
    }

    /// The 1-based line of a byte offset.
    pub fn line_of_offset(&self, offset: usize) -> usize {
        self.0.partition_point(|&start| start <= offset)
    }
}

/// The token helpers of a reader. `'a` is the life of the source text, which the tokens borrow.
pub trait TokenCursor<'a> {
    /// The source text.
    fn src(&self) -> &'a str;
    /// Its tokens.
    fn toks(&self) -> &'a [Spanned<'a>];
    /// Where its lines start.
    fn lines(&self) -> &LineIndex;

    /// The identifier or keyword at `i`, if token `i` is one.
    fn ident(&self, i: usize) -> Option<&'a str> {
        match self.toks().get(i)?.token {
            Token::Ident(s) => Some(s),
            _ => None,
        }
    }

    /// Whether token `i` is the symbol `c`.
    fn is_sym(&self, i: usize, c: char) -> bool {
        matches!(self.toks().get(i), Some(t) if t.token == Token::Symbol(c))
    }

    /// Whether token `i` is the word `w`.
    fn is_word(&self, i: usize, w: &str) -> bool {
        self.ident(i) == Some(w)
    }

    /// Whether token `i` is a literal (a string, a number...).
    fn is_literal(&self, i: usize) -> bool {
        matches!(self.toks().get(i), Some(t) if t.token == Token::Literal)
    }

    /// The source of token `i` as written; empty past the end.
    fn raw(&self, i: usize) -> &'a str {
        let src = self.src();
        self.toks().get(i).map_or("", |t| &src[t.start..t.end])
    }

    /// The 1-based line of the start of token `i`; past the last token, the line of the end of
    /// the source.
    fn line_of(&self, i: usize) -> usize {
        let offset = self.toks().get(i).map_or(self.src().len(), |t| t.start);
        self.line_of_offset(offset)
    }

    /// The 1-based line of a byte offset.
    fn line_of_offset(&self, offset: usize) -> usize {
        self.lines().line_of_offset(offset)
    }

    /// The source text of tokens `from..to`, with runs of whitespace turned into one space.
    fn text(&self, from: usize, to: usize) -> String {
        let toks = self.toks();
        let to = to.min(toks.len());
        if from >= to {
            return String::new();
        }
        let raw = &self.src()[toks[from].start..toks[to - 1].end];
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Given token `i` is `open`, the index after the matching `close`.
    fn skip_balanced(&self, i: usize, open: char, close: char) -> usize {
        let len = self.toks().len();
        let mut depth = 0usize;
        let mut j = i;
        while j < len {
            if self.is_sym(j, open) {
                depth += 1;
            } else if self.is_sym(j, close) {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return j + 1;
                }
            }
            j += 1;
        }
        len
    }
}
