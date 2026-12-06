//! Measures how complex a body of code is, from its tokens alone, without a syntax tree.
//!
//! Three numbers come out (see `docs/graph-format.md` for the exact rules):
//! - `branches`: the decision points: `if`, `case` labels, `catch`, `&&`, `||`, `? :`, and each
//!   loop. A body without decisions has 0, not the 1 that cyclomatic complexity starts from, so
//!   that a trivial method reads as nothing at all;
//! - `nesting`: the deepest nesting of control structures (the bodies of `if`, `else`, loops,
//!   `switch`, `try`, `catch`, `finally`, `synchronized`, and lambdas);
//! - `loop_depth`: the deepest loop inside a loop. Besides the loop statements, the arguments of
//!   a call that runs them once per element count as a loop: `forEach(...)` on any receiver, and
//!   `map(...)`, `filter(...)` and the like on a chain that starts from a stream.
//!
//! It also says, for every token, whether it sits inside a loop body, so that the call finder can
//! tell which calls are made in a loop.
//!
//! Nothing here is specific to a language: the words and signs to look for come in a
//! [`Keywords`] table, one per language, kept by its reader.

use super::token::Token;
use crate::model::Complexity;

/// The words and signs of one language that the counter looks for.
#[derive(Debug, Clone, Copy)]
pub struct Keywords {
    /// Words that each add one decision and open a nested structure: `if`, `catch`.
    pub decisions: &'static [&'static str],
    /// Loop words: each adds one decision and opens a loop body: `for`, `while`, `do`.
    pub loops: &'static [&'static str],
    /// Words that open a nested structure but decide nothing: `else`, `switch`, `try`.
    pub blocks: &'static [&'static str],
    /// Words that start a label and add one decision, without opening a structure: `case`.
    pub labels: &'static [&'static str],
    /// Words that start a label and add nothing: `default`.
    pub plain_labels: &'static [&'static str],
    /// The word that continues an `if` (`else`). `else if` opens no level of its own, so an
    /// `else if` chain stays as shallow as a single `if`.
    pub else_word: &'static str,
    /// Words that continue the structure just closed, such as `catch` after `try`. A body
    /// written without braces does not end before them.
    pub continuations: &'static [&'static str],
    /// A loop whose condition comes after its body, as `(do, while)` in Java. The closing word
    /// is then not a second loop.
    pub do_while: Option<(&'static str, &'static str)>,
    /// True when a header is written in parentheses and a body may be a single statement without
    /// braces (Java). False when a header runs to the first `{`, which is always the body (Rust).
    pub parenthesised_headers: bool,
    /// Whether `? :` is a decision. A `?` right after `<` or before `>`, `,`, `extends` or
    /// `super` is a generic wildcard and never counts.
    pub ternary: bool,
    /// Whether `->` opens a lambda body (Java). An arrow that ends a `case` label does not.
    pub lambda_arrow: bool,
    /// Whether each `=>` is a decision, as a `match` arm (Rust). An arm whose pattern is a lone
    /// `_` does not count, like `default`. A guard (`A if ok =>`) adds its own decision, like an
    /// `&&` in the arm's condition, but opens no level: the arm's `=>` ends it.
    pub arm_arrow: bool,
    /// Whether `&&` and `||` can also be unary (Rust: a double reference `&&x`, an empty closure
    /// `|| x`). They are then decisions only right after an operand.
    pub unary_operators: bool,
    /// Whether `|params|` and `||` where an operand is expected open a closure body, which is a
    /// level of its own like a lambda body (Rust).
    pub closure_bars: bool,
    /// Words after which a loop word in the same statement is no loop: `impl Trait for Type`
    /// (Rust). Without parenthesised headers, a loop word followed by `<` (`for<'a>`) is no
    /// loop either.
    pub not_loops_after: &'static [&'static str],
    /// Methods whose arguments run once per element on any receiver: `forEach`.
    pub loop_methods: &'static [&'static str],
    /// Methods whose arguments run once per element when the call chain before them holds one
    /// of `stream_sources`: `map`, `filter`...
    pub stream_methods: &'static [&'static str],
    /// Names that start a stream in a call chain: `stream`, `Stream`, `IntStream`...
    pub stream_sources: &'static [&'static str],
    /// Words after which an expression starts, so that a `|` or `&&` that follows them is unary:
    /// `return`, `let`, `match`... Only read where operators can be unary or bars open a closure.
    pub expression_starters: &'static [&'static str],
    /// Words that follow the `?` of a generic wildcard, which is then no conditional: `extends`,
    /// `super`. Only read where `? :` is a decision.
    pub wildcard_words: &'static [&'static str],
    /// The pattern of a `match` arm that catches everything and so decides nothing: `_`. Only
    /// read where each `=>` is a decision.
    pub catch_all_arm: Option<&'static str>,
}

/// What a body is made of: its numbers, and for every token whether it is inside a loop body.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Measured {
    pub measure: Complexity,
    /// `in_loop[i]` is true when token `i` is inside the body of at least one loop.
    pub in_loop: Vec<bool>,
}

/// What an open structure is, for counting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A block that is not a control structure: a method body, a plain block, an array or an
    /// anonymous class body. It does not count.
    Plain,
    /// The body of a control structure that is not a loop, including a lambda body.
    Control,
    /// The body of a loop statement.
    Loop,
    /// The arguments of a call that runs them once per element. A loop for `loop_depth`, but not
    /// a level of nesting: the lambda inside already is one.
    Pipeline,
}

/// How an open structure ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Close {
    /// At the matching `}`.
    Brace,
    /// A body without braces: at the `;` that ends its statement, or when the parentheses or
    /// braces it was opened in close. A lambda body also ends at a `,`.
    Statement,
    /// At the `)` that matches the `(` it was opened at.
    Paren,
}

/// One open structure.
#[derive(Debug, Clone, Copy)]
struct Frame {
    shape: Shape,
    close: Close,
    /// The brace and parenthesis depths when it was opened.
    braces: usize,
    parens: usize,
    /// Opened by the `do` of a `do ... while`.
    do_loop: bool,
    /// A lambda body: it ends at a `,` and ends no statement around it.
    lambda: bool,
}

/// A structure whose keyword has been read but whose body has not started yet.
#[derive(Debug, Clone, Copy)]
struct Pending {
    shape: Shape,
    do_loop: bool,
    lambda: bool,
    /// The depths at the keyword. A header in parentheses ends when the depth comes back to
    /// `parens`; a header without parentheses ends at a `{` at these depths.
    braces: usize,
    parens: usize,
}

/// The counter's state while it walks the tokens.
struct Counter<'k, 't> {
    words: &'k Keywords,
    toks: &'t [Token<'t>],
    frames: Vec<Frame>,
    /// Headers being read, innermost last.
    headers: Vec<Pending>,
    /// A body that starts at the next token (after a header in parentheses, `else`, `do`, `->`).
    body_next: Option<Pending>,
    braces: usize,
    parens: usize,
    /// The parenthesis depth of a `case` or `default` label being read.
    label: Option<usize>,
    /// The next tail word of a `do ... while` is not a loop.
    skip_tail: bool,
    measure: Complexity,
}

/// Measures the body made of `toks` with the words of one language.
pub fn measure(toks: &[Token<'_>], words: &Keywords) -> Measured {
    let mut walk = Counter {
        words,
        toks,
        frames: Vec::new(),
        headers: Vec::new(),
        body_next: None,
        braces: 0,
        parens: 0,
        label: None,
        skip_tail: false,
        measure: Complexity::default(),
    };
    let mut in_loop = vec![false; toks.len()];
    let mut i = 0;
    while i < toks.len() {
        let next = walk.step(i);
        let looping = walk.loops_open() > 0;
        for flag in &mut in_loop[i..next.min(toks.len())] {
            *flag = looping;
        }
        i = next;
    }
    Measured {
        measure: walk.measure,
        in_loop,
    }
}

impl<'k, 't> Counter<'k, 't> {
    fn sym(&self, i: usize, c: char) -> bool {
        self.toks.get(i) == Some(&Token::Symbol(c))
    }

    fn word(&self, i: usize) -> Option<&'t str> {
        match self.toks.get(i) {
            Some(Token::Ident(w)) => Some(w),
            _ => None,
        }
    }

    fn loops_open(&self) -> usize {
        self.frames
            .iter()
            .filter(|f| matches!(f.shape, Shape::Loop | Shape::Pipeline))
            .count()
    }

    fn levels_open(&self) -> usize {
        self.frames
            .iter()
            .filter(|f| matches!(f.shape, Shape::Control | Shape::Loop))
            .count()
    }

    /// Opens a structure and records the new depths.
    fn push(&mut self, pending: Pending, close: Close) {
        self.frames.push(Frame {
            shape: pending.shape,
            close,
            braces: self.braces,
            parens: self.parens,
            do_loop: pending.do_loop,
            lambda: pending.lambda,
        });
        self.measure.nesting = self.measure.nesting.max(self.levels_open());
        self.measure.loop_depth = self.measure.loop_depth.max(self.loops_open());
    }

    /// Reads the token at `i` and returns the index of the next one to read.
    fn step(&mut self, i: usize) -> usize {
        // A body without braces starts here: open it before reading its first token.
        if let Some(body) = self.body_next.take() {
            if self.sym(i, '{') {
                self.push(body, Close::Brace);
                self.braces += 1;
                return i + 1;
            }
            self.push(body, Close::Statement);
        }
        match self.toks[i] {
            Token::Symbol('{') => self.open_brace(),
            Token::Symbol('}') => self.close_brace(i),
            Token::Symbol('(') => self.open_paren(i),
            Token::Symbol(')') => self.close_paren(),
            Token::Symbol(';') => self.end_statement(i),
            Token::Symbol(',') => self.end_lambdas(),
            Token::Symbol(':') if self.label == Some(self.parens) => self.label = None,
            Token::Symbol('|')
                if self.words.closure_bars
                    && !after_operand(self.toks, i, self.words.expression_starters) =>
            {
                return self.open_closure(i);
            }
            Token::Symbol('&') if self.sym(i + 1, '&') => {
                if !self.words.unary_operators
                    || after_operand(self.toks, i, self.words.expression_starters)
                {
                    self.measure.branches += 1;
                }
                return i + 2;
            }
            Token::Symbol('|') if self.sym(i + 1, '|') => {
                if !self.words.unary_operators
                    || after_operand(self.toks, i, self.words.expression_starters)
                {
                    self.measure.branches += 1;
                }
                return i + 2;
            }
            Token::Symbol('?') if self.words.ternary && !self.is_wildcard(i) => {
                self.measure.branches += 1;
            }
            Token::Symbol('-') if self.sym(i + 1, '>') => {
                if self.label == Some(self.parens) {
                    self.label = None;
                } else if self.words.lambda_arrow {
                    self.body_next = Some(self.pending(Shape::Control, false, true));
                }
                return i + 2;
            }
            Token::Symbol('=') if self.words.arm_arrow && self.sym(i + 1, '>') => {
                let catch_all = self.words.catch_all_arm;
                if catch_all.is_none() || self.word(i.wrapping_sub(1)) != catch_all {
                    self.measure.branches += 1;
                }
                // A guard's `if` waits for a body; the arrow ends it instead.
                if self
                    .headers
                    .last()
                    .is_some_and(|h| h.braces == self.braces && h.parens == self.parens)
                {
                    self.headers.pop();
                }
                return i + 2;
            }
            Token::Ident(word) if !(i > 0 && self.sym(i - 1, '.')) => self.keyword(i, word),
            _ => {}
        }
        i + 1
    }

    fn pending(&self, shape: Shape, do_loop: bool, lambda: bool) -> Pending {
        Pending {
            shape,
            do_loop,
            lambda,
            braces: self.braces,
            parens: self.parens,
        }
    }

    /// `<?>`, `<? extends T>`, `<?, ?>`: a generic wildcard, not a conditional.
    fn is_wildcard(&self, i: usize) -> bool {
        let after = self
            .word(i + 1)
            .is_some_and(|w| self.words.wildcard_words.contains(&w))
            || self.sym(i + 1, '>')
            || self.sym(i + 1, ',');
        after || (i > 0 && self.sym(i - 1, '<'))
    }

    /// A closure starting with the `|` at `i`: skips its parameters and opens its body at the
    /// next token. Returns the index after the parameters.
    fn open_closure(&mut self, i: usize) -> usize {
        let close = if self.sym(i + 1, '|') {
            i + 1
        } else {
            (i + 1..self.toks.len())
                .find(|&j| self.sym(j, '|'))
                .unwrap_or(self.toks.len())
        };
        self.body_next = Some(self.pending(Shape::Control, false, true));
        close + 1
    }

    /// Whether the loop word at `i` is not a loop: `for<'a>`, or `impl Trait for Type`.
    fn is_false_loop(&self, i: usize) -> bool {
        if !self.words.parenthesised_headers && self.sym(i + 1, '<') {
            return true;
        }
        if self.words.not_loops_after.is_empty() {
            return false;
        }
        let mut j = i;
        while let Some(k) = j.checked_sub(1) {
            match self.toks[k] {
                Token::Symbol(';' | '{' | '}') => return false,
                Token::Ident(w) if self.words.not_loops_after.contains(&w) => return true,
                _ => j = k,
            }
        }
        false
    }

    /// A word: a decision, a loop, a structure, a label, or nothing.
    fn keyword(&mut self, i: usize, word: &str) {
        let w = self.words;
        if self.skip_tail && w.do_while.is_some_and(|(_, tail)| tail == word) {
            self.skip_tail = false;
            return;
        }
        if w.loops.contains(&word) && self.is_false_loop(i) {
            return;
        }
        if w.labels.contains(&word) || w.plain_labels.contains(&word) {
            if w.labels.contains(&word) {
                self.measure.branches += 1;
            }
            self.label = Some(self.parens);
            return;
        }
        let shape = if w.loops.contains(&word) {
            Shape::Loop
        } else if w.decisions.contains(&word) || w.blocks.contains(&word) {
            Shape::Control
        } else {
            return;
        };
        if w.loops.contains(&word) || w.decisions.contains(&word) {
            self.measure.branches += 1;
        }
        // `else if`: the `if` opens the level, so a chain stays as deep as one `if`.
        if word == w.else_word && self.word(i + 1).is_some_and(|n| w.decisions.contains(&n)) {
            return;
        }
        let do_loop = w.do_while.is_some_and(|(head, _)| head == word);
        let pending = self.pending(shape, do_loop, false);
        if !w.parenthesised_headers || self.sym(i + 1, '(') {
            self.headers.push(pending);
        } else {
            self.body_next = Some(pending);
        }
    }

    fn open_brace(&mut self) {
        // Without parenthesised headers, the first `{` at the keyword's depth is its body.
        let ends_header = !self.words.parenthesised_headers
            && self
                .headers
                .last()
                .is_some_and(|h| h.braces == self.braces && h.parens == self.parens);
        let pending = if ends_header {
            self.headers.pop()
        } else {
            None
        };
        self.push(
            pending.unwrap_or_else(|| self.pending(Shape::Plain, false, false)),
            Close::Brace,
        );
        self.braces += 1;
    }

    fn close_brace(&mut self, i: usize) {
        self.braces = self.braces.saturating_sub(1);
        // Bodies without braces inside this block end with it.
        while self
            .frames
            .last()
            .is_some_and(|f| f.close != Close::Brace && f.braces > self.braces)
        {
            self.frames.pop();
        }
        if self
            .frames
            .last()
            .is_some_and(|f| f.close == Close::Brace && f.braces == self.braces)
        {
            let closed = self.frames.pop();
            if let Some(frame) = closed {
                self.after_structure(i, frame, false);
            }
        }
        self.headers.retain(|h| h.braces <= self.braces);
    }

    fn open_paren(&mut self, i: usize) {
        if self.runs_per_element(i) {
            let pending = self.pending(Shape::Pipeline, false, false);
            self.push(pending, Close::Paren);
        }
        self.parens += 1;
    }

    fn close_paren(&mut self) {
        self.parens = self.parens.saturating_sub(1);
        while let Some(f) = self.frames.last() {
            let inside = f.close == Close::Statement && f.parens > self.parens;
            let matched = f.close == Close::Paren && f.parens == self.parens;
            if !(inside || matched) {
                break;
            }
            self.frames.pop();
        }
        // The header of `if (...)` ends here: its body starts at the next token.
        if self.words.parenthesised_headers
            && self
                .headers
                .last()
                .is_some_and(|h| h.parens == self.parens && h.braces == self.braces)
        {
            self.body_next = self.headers.pop();
        }
    }

    /// A `;` ends the bodies without braces that were opened at this depth. Before a word that
    /// continues a structure (`else`, `catch`), only the innermost one ends.
    fn end_statement(&mut self, i: usize) {
        while let Some(&f) = self.frames.last() {
            if f.close != Close::Statement || f.braces != self.braces || f.parens != self.parens {
                break;
            }
            self.frames.pop();
            if self.after_structure(i, f, true) {
                break;
            }
        }
    }

    /// After a structure closed at token `i`: whether the statement goes on (`else`, `catch`, the
    /// tail of a `do`). When it does not and `cascading` is false, the bodies without braces
    /// around it end too, because that structure was their whole statement.
    fn after_structure(&mut self, i: usize, closed: Frame, cascading: bool) -> bool {
        let w = self.words;
        let next = self.word(i + 1);
        if closed.do_loop && w.do_while.is_some_and(|(_, tail)| Some(tail) == next) {
            self.skip_tail = true;
            return true;
        }
        let continues = next.is_some_and(|n| n == w.else_word || w.continuations.contains(&n));
        if continues || closed.lambda || matches!(closed.shape, Shape::Plain | Shape::Pipeline) {
            return continues;
        }
        if !cascading {
            self.end_statement_after_block(i);
        }
        false
    }

    /// A structure closed by `}` was the whole body of the braceless structures around it.
    fn end_statement_after_block(&mut self, i: usize) {
        while let Some(&f) = self.frames.last() {
            if f.close != Close::Statement
                || f.lambda
                || f.braces != self.braces
                || f.parens != self.parens
            {
                break;
            }
            self.frames.pop();
            if self.after_structure(i, f, true) {
                break;
            }
        }
    }

    /// A `,` ends a lambda body written without braces.
    fn end_lambdas(&mut self) {
        while self.frames.last().is_some_and(|f| {
            f.close == Close::Statement
                && f.lambda
                && f.braces == self.braces
                && f.parens == self.parens
        }) {
            self.frames.pop();
        }
    }

    /// Whether the `(` at `i` opens the arguments of a call that runs them once per element:
    /// `.forEach(`, or `.map(` on a chain that holds a stream source.
    fn runs_per_element(&self, i: usize) -> bool {
        let Some(name) = self.word(i.wrapping_sub(1)) else {
            return false;
        };
        if i < 2 || !self.sym(i - 2, '.') {
            return false;
        }
        self.words.loop_methods.contains(&name)
            || (self.words.stream_methods.contains(&name) && self.chain_has_stream(i - 2))
    }

    /// Walks a call chain back from the `.` at `dot`, over `name(...)` and `name`, and says
    /// whether one of the names starts a stream.
    fn chain_has_stream(&self, mut dot: usize) -> bool {
        loop {
            let Some(mut j) = dot.checked_sub(1) else {
                return false;
            };
            if self.sym(j, ')') {
                match self.matching_open(j).and_then(|open| open.checked_sub(1)) {
                    Some(before) => j = before,
                    None => return false,
                }
            }
            let Some(name) = self.word(j) else {
                return false;
            };
            if self.words.stream_sources.contains(&name) {
                return true;
            }
            if j == 0 || !self.sym(j - 1, '.') {
                return false;
            }
            dot = j - 1;
        }
    }

    /// The index of the `(` that matches the `)` at `close`.
    fn matching_open(&self, close: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut j = close;
        loop {
            if self.sym(j, ')') {
                depth += 1;
            } else if self.sym(j, '(') {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            j = j.checked_sub(1)?;
        }
    }
}

/// Whether the token before `i` ends an operand (a name, a literal, `)`, `]` or `?`), so that an
/// operator at `i` is binary. Used for languages where `|`, `&&` and `||` can also be unary;
/// `starters` are the words after which an expression starts (see
/// [`Keywords::expression_starters`]).
pub fn after_operand(toks: &[Token<'_>], i: usize, starters: &[&str]) -> bool {
    let Some(previous) = i.checked_sub(1).and_then(|k| toks.get(k)) else {
        return false;
    };
    match previous {
        Token::Ident(word) => !starters.contains(word),
        Token::Literal => true,
        Token::Symbol(c) => matches!(c, ')' | ']' | '?'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::syntax::lexer::{self, LexRules};

    /// The table of a language written like C or Java, for testing the counter on its own. The
    /// readers keep the real tables.
    const C_LIKE: Keywords = Keywords {
        decisions: &["if", "catch"],
        loops: &["for", "while", "do"],
        blocks: &["else", "switch", "try", "finally", "synchronized"],
        labels: &["case"],
        plain_labels: &["default"],
        else_word: "else",
        continuations: &["catch", "finally"],
        do_while: Some(("do", "while")),
        parenthesised_headers: true,
        ternary: true,
        lambda_arrow: true,
        arm_arrow: false,
        unary_operators: false,
        closure_bars: false,
        not_loops_after: &[],
        loop_methods: &["forEach", "forEachOrdered", "removeIf"],
        stream_methods: &[
            "map",
            "filter",
            "flatMap",
            "mapToInt",
            "mapToLong",
            "mapToDouble",
            "mapToObj",
            "peek",
            "anyMatch",
            "allMatch",
            "noneMatch",
            "reduce",
            "takeWhile",
            "dropWhile",
        ],
        stream_sources: &[
            "stream",
            "parallelStream",
            "Stream",
            "IntStream",
            "LongStream",
            "DoubleStream",
        ],
        expression_starters: &[],
        wildcard_words: &["extends", "super"],
        catch_all_arm: None,
    };

    /// Plain lexing rules: letters, digits, `_` and `$` make identifiers.
    struct Plain;

    impl LexRules for Plain {
        fn is_ident_start(&self, b: u8) -> bool {
            self.is_ident_byte(b)
        }
        fn is_ident_byte(&self, b: u8) -> bool {
            b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80
        }
    }

    fn tokenize(body: &str) -> Vec<Token<'_>> {
        let lexed = lexer::lex(&Plain, body);
        lexed.tokens.into_iter().map(|t| t.token).collect()
    }

    fn java(body: &str) -> Complexity {
        measure(&tokenize(body), &C_LIKE).measure
    }

    fn m(branches: usize, nesting: usize, loop_depth: usize) -> Complexity {
        Complexity {
            branches,
            nesting,
            loop_depth,
        }
    }

    /// Whether the first token `name` of `body` is inside a loop.
    fn in_loop(body: &str, name: &str) -> bool {
        let toks = tokenize(body);
        let at = toks
            .iter()
            .position(|t| *t == Token::Ident(name))
            .unwrap_or_else(|| panic!("no {name}"));
        measure(&toks, &C_LIKE).in_loop[at]
    }

    #[test]
    fn a_body_without_decisions_is_all_zero() {
        assert_eq!(java("{ int a = b + c; return a; }"), m(0, 0, 0));
        assert_eq!(java(""), m(0, 0, 0));
    }

    #[test]
    fn nesting_counts_structures_inside_structures() {
        assert_eq!(
            java("{ if (a) { while (b) { if (c) { x(); } } } y(); }"),
            m(3, 3, 1)
        );
        // Siblings do not add up.
        assert_eq!(java("{ if (a) { x(); } if (b) { y(); } }"), m(2, 1, 0));
    }

    #[test]
    fn a_loop_in_a_loop_has_depth_two() {
        let body = "{ for (int i = 0; i < n; i++) { for (Item x : items) { use(x); } } }";
        assert_eq!(java(body), m(2, 2, 2));
        // Two loops one after the other stay at depth one.
        assert_eq!(
            java("{ for (A a : as) { f(a); } while (more()) { g(); } }"),
            m(2, 1, 1)
        );
    }

    #[test]
    fn bodies_without_braces_nest_too() {
        assert_eq!(
            java("{ for (A a : as) for (B b : a.bs()) if (b.ok()) use(b); done(); }"),
            m(3, 3, 2)
        );
        assert!(!in_loop(
            "{ for (A a : as) for (B b : a.bs()) use(b); done(); }",
            "done"
        ));
    }

    #[test]
    fn an_else_if_chain_is_as_deep_as_one_if() {
        let braced = "{ if (a) { x(); } else if (b) { y(); } else if (c) { z(); } else { w(); } }";
        assert_eq!(java(braced), m(3, 1, 0));
        let bare = "{ if (a) x(); else if (b) y(); else z(); }";
        assert_eq!(java(bare), m(2, 1, 0));
        // An `if` inside an `else` block is nested.
        assert_eq!(java("{ if (a) { } else { if (b) { } } }"), m(2, 2, 0));
    }

    #[test]
    fn switch_counts_each_case_label_but_not_default() {
        let classic =
            "{ switch (k) { case 1: a(); break; case 2: case 3: b(); break; default: c(); } }";
        assert_eq!(java(classic), m(3, 1, 0));
        // Arrows after a label are not lambdas.
        let rules = "{ return switch (k) { case A -> a(); case B -> { if (x) yield b(); yield c(); } default -> d(); }; }";
        assert_eq!(java(rules), m(3, 2, 0));
    }

    #[test]
    fn ternaries_and_boolean_operators_are_decisions_but_wildcards_are_not() {
        assert_eq!(java("{ return a ? b : c; }"), m(1, 0, 0));
        assert_eq!(java("{ if (a && b || c) { } }"), m(3, 1, 0));
        assert_eq!(
            java("{ List<? extends A> l = f(); Map<?, ?> m = g(); Class<?> c = h(); }"),
            m(0, 0, 0)
        );
        // A single `&` or `|` is no decision.
        assert_eq!(java("{ int x = a & b | c; }"), m(0, 0, 0));
    }

    #[test]
    fn lambda_bodies_are_one_level_and_for_each_is_a_loop() {
        assert_eq!(
            java("{ items.forEach(x -> { if (x.ok()) use(x); }); }"),
            m(1, 2, 1)
        );
        assert!(in_loop(
            "{ items.forEach(x -> repo.save(x)); after(); }",
            "repo"
        ));
        assert!(!in_loop(
            "{ items.forEach(x -> repo.save(x)); after(); }",
            "after"
        ));
        // A method reference passed to forEach runs per element too.
        assert!(in_loop("{ items.forEach(repo::save); }", "repo"));
        // Optional.map is no loop: only stream chains are.
        assert_eq!(
            java("{ return found.map(x -> x.name()).orElse(null); }"),
            m(0, 1, 0)
        );
        assert_eq!(
            java("{ return items.stream().filter(i -> i.ok()).map(i -> i.name()).toList(); }"),
            m(0, 1, 1)
        );
        // A stream inside a stream.
        assert_eq!(
            java("{ return a.stream().flatMap(x -> x.bs().stream().map(b -> b.c())).toList(); }"),
            m(0, 2, 2)
        );
        // Lambda bodies without braces end at `,` and `)`.
        assert_eq!(
            java("{ f(x -> x, y -> { if (y) g(); }); h(); }"),
            m(1, 2, 0)
        );
    }

    #[test]
    fn try_catch_finally() {
        let body = "{ try { a(); } catch (IOException e) { b(); } catch (RuntimeException e) { if (x) c(); } finally { d(); } }";
        assert_eq!(java(body), m(3, 2, 0));
        assert_eq!(
            java("{ try (InputStream in = open()) { read(in); } catch (IOException e) { } }"),
            m(1, 1, 0)
        );
        // A try without braces around it is the whole body of the loop.
        let in_for = "{ for (A a : as) try { use(a); } catch (E e) { log(e); } after(); }";
        assert_eq!(java(in_for), m(2, 2, 1));
        assert!(in_loop(in_for, "log"));
        assert!(!in_loop(in_for, "after"));
    }

    #[test]
    fn do_while_is_one_loop() {
        assert_eq!(java("{ do { step(); } while (more()); }"), m(1, 1, 1));
        assert_eq!(java("{ do step(); while (more()); done(); }"), m(1, 1, 1));
        assert!(in_loop("{ do step(); while (more()); done(); }", "step"));
        assert!(!in_loop("{ do step(); while (more()); done(); }", "done"));
    }

    #[test]
    fn calls_in_loop_bodies_are_marked_but_not_in_the_header() {
        let body = "{ for (Item x : repo.findAll()) save(x); flush(); while (it.hasNext()) { next(it); } }";
        assert!(in_loop(body, "save"));
        assert!(in_loop(body, "next"));
        assert!(!in_loop(body, "flush"));
        assert!(!in_loop(body, "repo"));
        assert!(!in_loop(body, "it"));
    }

    #[test]
    fn keywords_in_strings_and_comments_are_ignored() {
        let body = "{ String s = \"if (a) for while\"; // case catch while\n /* if (b) { for (;;) } */ char c = '?'; }";
        assert_eq!(java(body), m(0, 0, 0));
    }

    #[test]
    fn anonymous_classes_and_plain_blocks_add_no_level() {
        assert_eq!(
            java("{ { int a = 1; } run(new Runnable() { public void run() { go(); } }); }"),
            m(0, 0, 0)
        );
    }
}
