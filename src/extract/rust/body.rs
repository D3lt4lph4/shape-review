//! Reads one Rust function body: the calls it makes, the types it builds or mentions, and how
//! complex it is.
//!
//! Like the Java call finder it reads syntax only. A small scope maps variable names to the type
//! they were declared with (parameters, `let x: T`, `let x = T::new(..)`, closure parameters
//! written with a type). Calls are found in these forms:
//! - `self.method(..)` and `Self::function(..)`: the type's own methods;
//! - `self.field.method(..)`: on the declared type of the field;
//! - `variable.method(..)`: on the declared type of the variable;
//! - `Type::function(..)`, `module::function(..)` and `function(..)` for a function of the module
//!   or one brought in by `use`; also such a path passed as a value, as in `.map(Self::name)`.
//!
//! What is missed (see `docs/graph-format.md`): calls on the result of another call
//! (`a.b().c()`), on variables whose type is not written (`let x = f()`), on bindings of
//! patterns (`if let Some(x) = ..`, `match` arms, `for` loops), on `self.a.b.c()` chains, and
//! calls hidden in macros that are not ordinary call syntax. Calls inside macro arguments, such
//! as `format!("{}", self.name())`, are seen, because macro arguments are read as code.

use super::paths::{self, functions_class_of, is_type_name, join_segments, read_path, ModuleScope};
use super::reader::RustReader;
use super::RUST_KEYWORDS;
use crate::extract::contract::BodyFacts;
use crate::extract::syntax::complexity::{self, after_operand};
use crate::extract::syntax::cursor::TokenCursor;
use crate::extract::syntax::token::Token;
use std::collections::{HashMap, HashSet};

/// What the scanner needs to know about the function whose body it reads.
pub(super) struct BodyCtx<'s> {
    pub scope: &'s ModuleScope,
    /// The name `Self` stands for (a resolved path), inside an `impl` or `trait`.
    pub self_type: Option<&'s str>,
    /// The name of the class the function belongs to (a type, or the module's class).
    pub owner: &'s str,
    /// The names of the owner's methods known in this file.
    pub owner_methods: &'s HashSet<String>,
    /// The owner's fields, to the name of their type (for `self.field.method()`).
    pub fields: &'s HashMap<String, Option<String>>,
    /// The function's own name.
    pub method: &'s str,
    /// Parameter names, to the name of their type.
    pub params: &'s [(String, Option<String>)],
}

/// Variable names to the name of their type; `None` for a variable whose type is unknown, which
/// hides an outer variable of the same name.
type Vars = HashMap<String, Option<String>>;

/// Words that never start a path or name a variable in a body.
const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "dyn", "else", "enum", "extern", "false",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "static", "struct", "trait", "true", "type", "unsafe", "use", "where", "while",
    "yield",
];

/// Words before which `Name {` is a declaration, not a struct literal.
const NOT_LITERAL_AFTER: &[&str] = &[
    "struct", "enum", "union", "trait", "impl", "for", "mod", "fn", "type", "where", "dyn",
];

/// The scanner's state while it walks one body.
struct RustBodyScan<'r, 's> {
    reader: &'r RustReader<'r>,
    ctx: &'s BodyCtx<'s>,
    /// The body's tokens without positions, for the complexity counter and `after_operand`.
    toks: Vec<Token<'r>>,
    from: usize,
    in_loop: Vec<bool>,
    layers: Vec<Vars>,
    /// Names bound in a header (`if let`, `for`, closure parameters), visible in the next block.
    pending: Vars,
    /// `let` bindings waiting for the end of their statement (or the start of the block of an
    /// `if let`): a binding is not in scope in its own value. Each with the token it waits for.
    later: Vec<(usize, String, Option<String>, bool)>,
    facts: BodyFacts,
}

/// Reads the body made of the tokens `from..to` (braces included).
pub(super) fn scan(
    reader: &RustReader<'_>,
    ctx: &BodyCtx<'_>,
    from: usize,
    to: usize,
) -> BodyFacts {
    let to = to.min(reader.toks.len());
    let from = from.min(to);
    let toks: Vec<Token> = reader.toks[from..to].iter().map(|t| t.token).collect();
    let measured = complexity::measure(&toks, &RUST_KEYWORDS);
    let mut walk = RustBodyScan {
        reader,
        ctx,
        toks,
        from,
        in_loop: measured.in_loop,
        layers: vec![ctx.params.iter().cloned().collect()],
        pending: Vars::new(),
        later: Vec::new(),
        facts: BodyFacts {
            complexity: measured.measure,
            ..BodyFacts::default()
        },
    };
    walk.run(to);
    walk.facts
}

impl<'r, 's> RustBodyScan<'r, 's> {
    fn looping(&self, i: usize) -> bool {
        i.checked_sub(self.from)
            .and_then(|at| self.in_loop.get(at))
            .copied()
            .unwrap_or(false)
    }

    fn run(&mut self, to: usize) {
        let mut parens = 0usize;
        let mut i = self.from;
        while i < to {
            self.bind_ready(i);
            let next = match self.reader.toks[i].token {
                Token::Symbol('{') => {
                    let block = std::mem::take(&mut self.pending);
                    self.layers.push(block);
                    i + 1
                }
                Token::Symbol('}') => {
                    if self.layers.len() > 1 {
                        self.layers.pop();
                    }
                    i + 1
                }
                Token::Symbol('(' | '[') => {
                    parens += 1;
                    i + 1
                }
                Token::Symbol(')' | ']') => {
                    parens = parens.saturating_sub(1);
                    i + 1
                }
                Token::Symbol(';') if parens == 0 => {
                    self.pending.clear();
                    i + 1
                }
                Token::Symbol('|')
                    if !after_operand(
                        &self.toks,
                        i - self.from,
                        RUST_KEYWORDS.expression_starters,
                    ) =>
                {
                    self.closure_params(i, to)
                }
                Token::Ident(word) => self.word(i, word, to),
                _ => i + 1,
            };
            i = next.max(i + 1);
        }
    }

    /// Finds a name: header names first, then blocks from the innermost out (the parameters are
    /// the outermost block). The outer `None` means "no such variable".
    fn lookup(&self, name: &str) -> Option<&Option<String>> {
        self.pending
            .get(name)
            .or_else(|| self.layers.iter().rev().find_map(|layer| layer.get(name)))
    }

    /// Declares the waiting `let` bindings whose statement has ended before token `i`.
    fn bind_ready(&mut self, i: usize) {
        if self.later.iter().all(|(at, ..)| *at > i) {
            return;
        }
        let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.later)
            .into_iter()
            .partition(|(at, ..)| *at <= i);
        self.later = waiting;
        for (_, name, ty, in_header) in ready {
            self.declare(&name, ty, in_header);
        }
    }

    /// Declares a `let` binding once the statement that starts at `from` has ended.
    fn declare_later(
        &mut self,
        from: usize,
        to: usize,
        name: &str,
        ty: Option<String>,
        in_header: bool,
    ) {
        let at = if in_header {
            self.reader.find_body_or_end(from, to)
        } else {
            self.reader.statement_end(from, to)
        };
        self.later.push((at, name.to_string(), ty, in_header));
    }

    fn declare(&mut self, name: &str, ty: Option<String>, in_header: bool) {
        if name.is_empty() || name == "_" {
            return;
        }
        if in_header {
            self.pending.insert(name.to_string(), ty);
        } else if let Some(top) = self.layers.last_mut() {
            top.insert(name.to_string(), ty);
        }
    }

    /// Notes a call of `method` on the class `target`.
    fn call(&mut self, target: String, method: &str, i: usize) {
        let looping = self.looping(i);
        if target == self.ctx.owner {
            if method == self.ctx.method {
                return; // recursion is no step of its own
            }
            if self.ctx.owner_methods.contains(method) {
                self.facts.own.push((method.to_string(), looping));
                return;
            }
        }
        self.facts.calls.push((target, method.to_string(), looping));
    }

    /// Reads the word at `i`. Returns the index of the next token to read.
    fn word(&mut self, i: usize, word: &str, to: usize) -> usize {
        let reader = self.reader;
        if reader.after_dot(i) || reader.after_path_sep(i) {
            return i + 1;
        }
        match word {
            "let" => return self.let_binding(i, to),
            "for" if !reader.is_sym(i + 1, '<') => return self.for_binding(i, to),
            "self" => {
                self.self_call(i);
                return i + 1;
            }
            _ if KEYWORDS.contains(&word) => return i + 1,
            _ => {}
        }
        let Some(path) = read_path(reader, i, to) else {
            return i + 1;
        };
        let end = path.end;
        if reader.is_sym(end, '!') {
            return end + 1; // a macro: its arguments are read as code
        }
        if path.segments.len() == 1 {
            self.name(i, word, end);
        } else {
            self.path(i, &path.segments, end);
        }
        end
    }

    /// `self.method(..)` and `self.field.method(..)` at `i`.
    fn self_call(&mut self, i: usize) {
        let reader = self.reader;
        if !reader.is_sym(i + 1, '.') {
            return;
        }
        let Some(name) = reader.ident(i + 2) else {
            return;
        };
        if self.calls_at(i + 3) {
            self.call(self.ctx.owner.to_string(), name, i);
        } else if reader.is_sym(i + 3, '.') {
            if let (Some(method), true) = (reader.ident(i + 4), self.calls_at(i + 5)) {
                if let Some(Some(ty)) = self.ctx.fields.get(name) {
                    self.call(ty.clone(), method, i);
                }
            }
        }
    }

    /// Whether a call's argument list starts at `k`: `(`, or a turbofish `::<..>(`.
    fn calls_at(&self, k: usize) -> bool {
        let reader = self.reader;
        if reader.is_sym(k, '(') {
            return true;
        }
        reader.is_path_sep(k) && reader.is_sym(k + 2, '<') && {
            let after = reader.skip_angle(k + 2);
            reader.is_sym(after, '(')
        }
    }

    /// Whether the path ending before `end` and starting at `start` is passed as a value: it sits
    /// alone between `(` or `,` and `)` or `,`, as in `.map(Self::name)`.
    fn passed_as_value(&self, start: usize, end: usize) -> bool {
        let reader = self.reader;
        let before = start > 0 && (reader.is_sym(start - 1, '(') || reader.is_sym(start - 1, ','));
        before && (reader.is_sym(end, ')') || reader.is_sym(end, ','))
    }

    /// A single name at `i`, followed by the token at `end`.
    fn name(&mut self, i: usize, name: &str, end: usize) {
        let reader = self.reader;
        if let Some(ty) = self.lookup(name).cloned() {
            // A variable: maybe `variable.method(..)`.
            if let (Some(ty), true, Some(method)) =
                (ty, reader.is_sym(end, '.'), reader.ident(end + 1))
            {
                if self.calls_at(end + 2) {
                    self.call(ty, method, i);
                }
            }
            return;
        }
        let scope = self.ctx.scope;
        if is_type_name(name) {
            let Some(ty) = paths::type_name_of(scope, &[name], self.ctx.self_type) else {
                return;
            };
            let literal = reader.is_sym(end, '{')
                && !(i > 0
                    && reader
                        .ident(i - 1)
                        .is_some_and(|w| NOT_LITERAL_AFTER.contains(&w)));
            if reader.is_sym(end, '(') || literal {
                self.facts.creates.push(ty);
            } else {
                self.facts.loose.push(ty);
            }
            return;
        }
        let called = reader.is_sym(end, '(') || self.passed_as_value(i, end);
        if !called {
            return;
        }
        if scope.functions.contains(name) {
            self.call(join_segments(&scope.functions_class()), name, i);
        } else if let Some(Some(path)) = scope.uses.get(name) {
            if path.len() >= 2 {
                let module = &path[..path.len() - 1];
                self.call(join_segments(&functions_class_of(module)), name, i);
            }
        }
    }

    /// A path of two or more segments at `i`, followed by the token at `end`.
    fn path(&mut self, i: usize, segments: &[&str], end: usize) {
        let reader = self.reader;
        let scope = self.ctx.scope;
        let self_type = self.ctx.self_type;
        let last = segments[segments.len() - 1];
        if is_type_name(last) {
            // `Type::Variant`, `Type::CONST`, `module::Type`: the first type segment is the type.
            let Some(u) = segments.iter().position(|s| is_type_name(s)) else {
                return;
            };
            let ty = paths::type_name_of(scope, &segments[..=u], self_type);
            if let Some(ty) = ty {
                if reader.is_sym(end, '{') || reader.is_sym(end, '(') {
                    self.facts.creates.push(ty);
                } else {
                    self.facts.loose.push(ty);
                }
            }
            return;
        }
        let called = self.calls_at(end) || self.passed_as_value(i, end);
        let prefix = &segments[..segments.len() - 1];
        let prefix_last = prefix[prefix.len() - 1];
        let target = if prefix == ["Self"] {
            self_type.map(str::to_string)
        } else if is_type_name(prefix_last) {
            paths::type_name_of(scope, prefix, self_type)
        } else {
            scope
                .resolve(prefix)
                .map(|module| join_segments(&functions_class_of(&module)))
        };
        match target {
            Some(target) if called => self.call(target, last, i),
            Some(target) if is_type_name(prefix_last) => self.facts.loose.push(target),
            _ => {}
        }
    }

    /// `let pattern [: Type] [= value]` at `i`. Declares the names of the pattern and returns the
    /// index after them, so the type and the value are read as code.
    fn let_binding(&mut self, i: usize, to: usize) -> usize {
        let reader = self.reader;
        let in_header = i > 0 && (reader.is_word(i - 1, "if") || reader.is_word(i - 1, "while"));
        let mut j = i + 1;
        while matches!(reader.ident(j), Some("mut" | "ref")) {
            j += 1;
        }
        if let Some(name) = reader.ident(j) {
            let colon = reader.is_sym(j + 1, ':') && !reader.is_sym(j + 2, ':');
            let simple = colon
                || (reader.is_sym(j + 1, '=') && !reader.is_sym(j + 2, '='))
                || reader.is_sym(j + 1, ';')
                || reader.is_word(j + 1, "else");
            if simple && !is_type_name(name) {
                let ty = if colon {
                    let type_end = self.type_end(j + 2, to);
                    paths::type_head(reader, self.ctx.scope, j + 2, type_end, self.ctx.self_type)
                } else if reader.is_sym(j + 1, '=') {
                    self.value_type(j + 2, to)
                } else {
                    None
                };
                self.declare_later(j, to, name, ty, in_header);
                return j + 1;
            }
        }
        // A pattern: every lower-case name that is not a path, a call or a field is a binding.
        let end = self.pattern_end(j, to);
        for k in j..end {
            if let Some(word) = reader.ident(k) {
                let binding = !is_type_name(word)
                    && !KEYWORDS.contains(&word)
                    && !reader.after_path_sep(k)
                    && !reader.is_path_sep(k + 1)
                    && !reader.is_sym(k + 1, '(')
                    && !(reader.is_sym(k + 1, ':') && !reader.is_path_sep(k + 1));
                if binding {
                    self.declare_later(j, to, word, None, in_header);
                }
            }
        }
        j
    }

    /// `for pattern in` at `i`: the names of the pattern are bound in the loop body.
    fn for_binding(&mut self, i: usize, to: usize) -> usize {
        let reader = self.reader;
        let mut k = i + 1;
        while k < to && !reader.is_word(k, "in") && !reader.is_sym(k, '{') {
            if let Some(word) = reader.ident(k) {
                if !is_type_name(word) && !KEYWORDS.contains(&word) {
                    self.declare(word, None, true);
                }
            }
            k += 1;
        }
        k
    }

    /// The parameters of the closure whose `|` is at `i`: bound in its body, with their type
    /// when it is written. Returns the index after the closing `|`.
    fn closure_params(&mut self, i: usize, to: usize) -> usize {
        let reader = self.reader;
        if reader.is_sym(i + 1, '|') {
            return i + 2;
        }
        let Some(close) = (i + 1..to).find(|&k| reader.is_sym(k, '|')) else {
            return i + 1;
        };
        for (from, end) in split_top(reader, i + 1, close) {
            let colon = (from..end).find(|&k| {
                reader.is_sym(k, ':') && !reader.is_path_sep(k) && !reader.after_path_sep(k + 1)
            });
            let names_end = colon.unwrap_or(end);
            let ty = colon.and_then(|c| {
                paths::type_head(reader, self.ctx.scope, c + 1, end, self.ctx.self_type)
            });
            let names: Vec<&str> = (from..names_end)
                .filter_map(|k| reader.ident(k))
                .filter(|w| !KEYWORDS.contains(w) && !is_type_name(w))
                .collect();
            let single = names.len() == 1;
            for name in names {
                self.declare(name, if single { ty.clone() } else { None }, true);
            }
        }
        close + 1
    }

    /// The end of a `let` type: the `=` or `;` at depth 0.
    fn type_end(&self, from: usize, to: usize) -> usize {
        let reader = self.reader;
        let mut k = from;
        while k < to {
            if reader.is_sym(k, '=') || reader.is_sym(k, ';') {
                return k;
            }
            k = if reader.is_sym(k, '<') {
                reader.skip_angle(k).max(k + 1)
            } else if reader.is_sym(k, '(') {
                reader.skip_balanced(k, '(', ')')
            } else if reader.is_sym(k, '[') {
                reader.skip_balanced(k, '[', ']')
            } else {
                k + 1
            };
        }
        to
    }

    /// The end of a `let` pattern: the `=`, `:` or `;` at depth 0.
    fn pattern_end(&self, from: usize, to: usize) -> usize {
        let reader = self.reader;
        let mut k = from;
        while k < to {
            let colon =
                reader.is_sym(k, ':') && !reader.is_path_sep(k) && !reader.after_path_sep(k + 1);
            let equals =
                reader.is_sym(k, '=') && !reader.is_sym(k + 1, '=') && !reader.is_sym(k + 1, '>');
            if colon || equals || reader.is_sym(k, ';') {
                return k;
            }
            k = if reader.is_sym(k, '(') {
                reader.skip_balanced(k, '(', ')')
            } else if reader.is_sym(k, '[') {
                reader.skip_balanced(k, '[', ']')
            } else if reader.is_sym(k, '{') {
                reader.skip_balanced(k, '{', '}')
            } else {
                k + 1
            };
        }
        to
    }

    /// The type of a `let` value that starts at `k`, when the value says it: `Type::new(..)`,
    /// `Type::from(..)`, `Type { .. }` or `Type(..)`.
    fn value_type(&self, mut k: usize, to: usize) -> Option<String> {
        let reader = self.reader;
        while reader.is_sym(k, '&') || reader.is_word(k, "mut") {
            k += 1;
        }
        let path = read_path(reader, k, to)?;
        let segments = &path.segments;
        let last = *segments.last()?;
        let scope = self.ctx.scope;
        let self_type = self.ctx.self_type;
        if segments.len() >= 2 && !is_type_name(last) && self.calls_at(path.end) {
            let ty = &segments[..segments.len() - 1];
            if is_type_name(ty[ty.len() - 1]) {
                return paths::type_name_of(scope, ty, self_type);
            }
        }
        if is_type_name(last) && (reader.is_sym(path.end, '{') || reader.is_sym(path.end, '(')) {
            return paths::type_name_of(scope, segments, self_type);
        }
        None
    }
}

/// Splits the tokens `from..to` at the commas that are not inside brackets of any kind
/// (`<>` included, but not the `>` of `->`). Empty parts are left out.
pub(super) fn split_top(reader: &RustReader<'_>, from: usize, to: usize) -> Vec<(usize, usize)> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = from;
    for k in from..to {
        match reader.toks[k].token {
            Token::Symbol('(' | '[' | '{' | '<') => depth += 1,
            Token::Symbol('>') if k > 0 && reader.is_sym(k - 1, '-') => {}
            Token::Symbol(')' | ']' | '}' | '>') => depth = depth.saturating_sub(1),
            Token::Symbol(',') if depth == 0 => {
                if k > start {
                    parts.push((start, k));
                }
                start = k + 1;
            }
            _ => {}
        }
    }
    if to > start {
        parts.push((start, to));
    }
    parts
}
