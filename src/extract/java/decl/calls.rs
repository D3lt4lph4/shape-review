//! Finds which methods of other classes a class calls, without resolving types.
//!
//! Inside each body (method, constructor, initialiser, field initialiser) the scanner keeps a
//! small scope that maps names to declared type names: the class's fields, the parameters, and
//! the local variables whose type is written in the source. A call `name.method(` or
//! `name::method` is attributed to the declared type of `name`. A name that is not in scope is
//! taken to be a class name, so `Foo.method(` is a static call; the lookup of the class itself
//! happens later, together with the imports (see `extract::resolve_links`).
//!
//! What is deliberately missed (see `docs/graph-format.md`):
//! - calls on the result of another call: in `a.b().c()` only `a.b` is seen;
//! - calls on variables declared with `var`, on untyped lambda parameters, and on arrays;
//! - calls inside nested types (their own fields are not in the scope);
//! - calls through a field access chain such as `a.b.c()`.
//!
//! The same pass measures each body with [`complexity`](crate::extract::syntax::complexity), which also
//! says which tokens sit inside a loop body; a call made there is noted as made in a loop.

use super::{Parser, Token};
use crate::extract::contract::CallRef;
use crate::extract::syntax::complexity::{self, Keywords};
use crate::extract::syntax::cursor::TokenCursor;
use crate::model::{Complexity, Field};
use std::collections::{HashMap, HashSet};

/// A body to scan for calls: its parameters and its token range.
pub(super) struct BodyScan {
    /// The method (or, for a constructor, the class) whose body this is; `None` for an
    /// initialiser block or a field initialiser.
    pub owner: Option<String>,
    /// `MethodDecl::key` of the method this body belongs to (`None` for initialisers).
    pub key: Option<String>,
    /// Parameter names with their type name, `None` when it is not a plain class type.
    pub params: Vec<(String, Option<String>)>,
    pub from: usize,
    pub to: usize,
}

/// What a scan of all bodies of a type found.
pub(super) struct FoundCalls {
    /// Calls on other classes, in order of first appearance.
    pub calls: Vec<CallRef>,
    /// For each method (by `MethodDecl::key`): what its own body holds.
    pub bodies: HashMap<String, OwnCalls>,
}

/// What one method body holds, apart from its calls on other classes: the calls on its own
/// class, and how complex it is.
#[derive(Debug, Default)]
pub(super) struct OwnCalls {
    /// The other methods of the class it calls, each once, in source order.
    pub calls_self: Vec<String>,
    /// Those of `calls_self` called at least once inside a loop body.
    pub calls_self_in_loop: Vec<String>,
    pub complexity: Complexity,
}

/// Name to declared type name. `None` means "declared, but the type is unknown" (`var`, an
/// untyped lambda parameter, an array): the name hides outer names and gives no call.
type Vars = HashMap<String, Option<String>>;

/// Words that can never start a local variable declaration or be a receiver.
const KEYWORDS: &[&str] = &[
    "return",
    "throw",
    "new",
    "else",
    "case",
    "default",
    "yield",
    "assert",
    "break",
    "continue",
    "do",
    "if",
    "while",
    "for",
    "switch",
    "try",
    "catch",
    "finally",
    "synchronized",
    "instanceof",
    "this",
    "super",
    "void",
    "static",
    "class",
    "interface",
    "enum",
    "import",
    "package",
    "throws",
    "extends",
    "implements",
    "true",
    "false",
    "null",
];

/// The class name a type text stands for: `Foo<T>` and `a.b.Foo` give `Foo`. Arrays give `None`.
///
/// A generic container such as `List<Foo>` gives `List`, not `Foo`: calling `add` on it is a
/// call on `List`.
pub(super) fn type_head(type_text: &str) -> Option<String> {
    if type_text.ends_with(']') {
        return None;
    }
    let without_generics = type_text.split('<').next().unwrap_or("").trim();
    let last = without_generics.rsplit('.').next().unwrap_or("");
    (!last.is_empty()).then(|| last.to_string())
}

impl<'a> Parser<'a> {
    /// Scans all bodies of a type. `fields` are the type's fields, `superclass` the simple name
    /// of its `extends` type (the target of `super.method(`), `words` the language's table for
    /// the complexity counter.
    pub(super) fn find_calls(
        &mut self,
        scans: &[BodyScan],
        fields: &[Field],
        superclass: Option<&str>,
        method_names: &HashSet<&str>,
        words: &Keywords,
    ) -> FoundCalls {
        let field_scope: Vars = fields
            .iter()
            .map(|f| (f.name.clone(), type_head(&f.type_name)))
            .collect();
        let mut found = Vec::new();
        let mut seen = HashMap::new();
        let mut bodies = HashMap::new();
        for scan in scans {
            let own = self.scan_body(
                scan,
                &field_scope,
                superclass,
                method_names,
                words,
                &mut found,
                &mut seen,
            );
            if let Some(key) = &scan.key {
                bodies.entry(key.clone()).or_insert(own);
            }
        }
        FoundCalls {
            calls: found,
            bodies,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn scan_body(
        &mut self,
        scan: &BodyScan,
        field_scope: &Vars,
        superclass: Option<&str>,
        method_names: &HashSet<&str>,
        words: &Keywords,
        found: &mut Vec<CallRef>,
        seen: &mut HashMap<(String, String), usize>,
    ) -> OwnCalls {
        let end = scan.to.min(self.toks.len());
        let tokens: Vec<Token> = self.toks[scan.from.min(end)..end]
            .iter()
            .map(|t| t.token)
            .collect();
        let measured = complexity::measure(&tokens, words);
        let in_loop = |i: usize| {
            i.checked_sub(scan.from)
                .and_then(|at| measured.in_loop.get(at))
                .copied()
                .unwrap_or(false)
        };
        // Methods of the same class that this body calls: `name(...)` or `this.name(...)`.
        let mut own_calls: Vec<String> = Vec::new();
        let mut own_in_loop: Vec<String> = Vec::new();
        let mut note_own_call = |name: &str, looping: bool| {
            let is_other_method =
                method_names.contains(name) && scan.owner.as_deref() != Some(name);
            if !is_other_method {
                return;
            }
            if !own_calls.iter().any(|n| n == name) {
                own_calls.push(name.to_string());
            }
            if looping && !own_in_loop.iter().any(|n| n == name) {
                own_in_loop.push(name.to_string());
            }
        };
        // Layer 0: fields. Layer 1: parameters. Then one layer per open `{ }` block.
        let mut layers: Vec<Vars> = vec![
            field_scope.clone(),
            scan.params.iter().cloned().collect::<Vars>(),
        ];
        // Names declared in a header (`for (...)`, `catch (...)`, lambda parameters) belong to
        // the block that follows, but are already visible in the header's statement.
        let mut pending = Vars::new();
        let mut paren_depth = 0usize;
        let mut record = |receiver: String, method: &str, looping: bool| {
            let key = (receiver.clone(), method.to_string());
            let at = *seen.entry(key).or_insert_with(|| {
                found.push(CallRef {
                    type_name: receiver,
                    method: method.to_string(),
                    callers: Vec::new(),
                    in_loop: Vec::new(),
                });
                found.len() - 1
            });
            // Scans come in source order, so the callers are in source order too.
            if let Some(owner) = &scan.owner {
                let call = &mut found[at];
                if !call.callers.contains(owner) {
                    call.callers.push(owner.clone());
                }
                if looping && !call.in_loop.contains(owner) {
                    call.in_loop.push(owner.clone());
                }
            }
        };

        let mut i = scan.from;
        while i < scan.to.min(self.toks.len()) {
            match self.toks[i].token {
                Token::Symbol('{') => layers.push(std::mem::take(&mut pending)),
                Token::Symbol('}') => {
                    if layers.len() > 2 {
                        layers.pop();
                    }
                }
                Token::Symbol('(') => paren_depth += 1,
                Token::Symbol(')') => paren_depth = paren_depth.saturating_sub(1),
                Token::Symbol(';') if paren_depth == 0 => pending.clear(),
                Token::Symbol('-') if self.is_sym(i + 1, '>') => {
                    self.declare_untyped(i, &mut pending)
                }
                Token::Ident(word) => {
                    // `this.name.method(` looks the field up directly.
                    if word == "this" {
                        if self.is_sym(i + 1, '.') && self.is_sym(i + 3, '(') {
                            if let Some(name) = self.ident(i + 2) {
                                note_own_call(name, in_loop(i));
                            }
                        }
                        if let Some((field, method)) = self.this_member_call(i) {
                            if let Some(Some(ty)) = layers[0].get(field) {
                                record(ty.clone(), method, in_loop(i));
                            }
                        }
                    } else if word == "super" {
                        if let Some(method) = self.super_call(i) {
                            let qualifier = (i >= 2 && self.is_sym(i - 1, '.'))
                                .then(|| self.ident(i - 2))
                                .flatten();
                            if let Some(ty) = qualifier.or(superclass) {
                                record(ty.to_string(), method, in_loop(i));
                            }
                        }
                    } else if word == "instanceof" {
                        if let Some(span) = self.read_type(i + 1) {
                            if let Some(name) = self.ident(span.end) {
                                let ty = self.declared_type(span.start, span.end);
                                Self::declare(&mut layers, &mut pending, paren_depth, name, ty);
                            }
                        }
                    } else if !KEYWORDS.contains(&word) && !self.after_dot(i) {
                        if let Some((name_end, ty)) = self.local_declaration(i, paren_depth) {
                            let name = self.ident(name_end).unwrap_or("");
                            Self::declare(&mut layers, &mut pending, paren_depth, name, ty);
                            i = name_end + 1;
                            continue;
                        }
                        if self.is_sym(i + 1, '(') && !(i > 0 && self.is_word(i - 1, "new")) {
                            note_own_call(word, in_loop(i));
                        }
                        if let Some(method) = self.receiver_call(i) {
                            match lookup(&pending, &layers, word) {
                                Some(Some(ty)) => record(ty.clone(), method, in_loop(i)),
                                Some(None) => {}
                                // Not a variable: a class name, as in `Foo.method(`. Class names
                                // start with an upper-case letter; `list.forEach(` is no class.
                                None if word.starts_with(char::is_uppercase) => {
                                    self.consumed[i] = true;
                                    record(word.to_string(), method, in_loop(i));
                                }
                                None => {}
                            }
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        OwnCalls {
            calls_self: own_calls,
            calls_self_in_loop: own_in_loop,
            complexity: measured.measure,
        }
    }

    /// `name.method(` or `name::method` at `i`: returns the method name.
    fn receiver_call(&self, i: usize) -> Option<&'a str> {
        if self.is_sym(i + 1, '.') && self.is_sym(i + 3, '(') {
            return self.ident(i + 2);
        }
        if self.is_sym(i + 1, ':') && self.is_sym(i + 2, ':') {
            // `Foo::new` builds an object; it is not a call.
            return self.ident(i + 3).filter(|m| *m != "new");
        }
        None
    }

    /// `this.field.method(` at `i` (the `this`): returns the field and the method name.
    fn this_member_call(&self, i: usize) -> Option<(&'a str, &'a str)> {
        if self.is_sym(i + 1, '.') && self.is_sym(i + 3, '.') && self.is_sym(i + 5, '(') {
            Some((self.ident(i + 2)?, self.ident(i + 4)?))
        } else {
            None
        }
    }

    /// `super.method(` or `super::method` at `i`: returns the method name.
    fn super_call(&self, i: usize) -> Option<&'a str> {
        if self.is_sym(i + 1, '.') && self.is_sym(i + 3, '(') {
            return self.ident(i + 2);
        }
        if self.is_sym(i + 1, ':') && self.is_sym(i + 2, ':') {
            return self.ident(i + 3);
        }
        None
    }

    /// The declared type of a variable whose type spans tokens `start..end`.
    fn declared_type(&self, start: usize, end: usize) -> Option<String> {
        // `var` hides the name but tells nothing about its type.
        type_head(&self.text(start, end)).filter(|head| head != "var")
    }

    /// Recognises `Type name =`, `Type name;`, `Type name :` (and `,` or `)` inside parentheses,
    /// as in lambda and catch parameters) at `i`. Returns the index of the name and the type.
    fn local_declaration(&self, i: usize, paren_depth: usize) -> Option<(usize, Option<String>)> {
        let span = self.read_type(i)?;
        let name = self.ident(span.end)?;
        if KEYWORDS.contains(&name) {
            return None;
        }
        let next = self.toks.get(span.end + 1).map(|t| t.token);
        let ends_declaration = match next {
            Some(Token::Symbol('=' | ';' | ':')) => true,
            Some(Token::Symbol(',' | ')')) => paren_depth > 0,
            _ => false,
        };
        // `Type... name` (varargs) is an array.
        ends_declaration.then(|| (span.end, self.declared_type(span.start, span.end)))
    }

    /// At a lambda arrow `->`: the parameters written without a type are unknown names.
    fn declare_untyped(&self, arrow: usize, pending: &mut Vars) {
        if arrow == 0 {
            return;
        }
        let before = arrow - 1;
        if let Some(name) = self.ident(before) {
            pending.insert(name.to_string(), None);
        } else if self.is_sym(before, ')') {
            // `(a, b) ->`: walk back to the `(` and take the names between `(`/`,` and `,`/`)`.
            let mut j = before;
            while j > 0 && !self.is_sym(j, '(') {
                j -= 1;
            }
            let mut k = j + 1;
            while k < before {
                let starts = self.is_sym(k - 1, '(') || self.is_sym(k - 1, ',');
                let ends = self.is_sym(k + 1, ',') || self.is_sym(k + 1, ')');
                if let (true, true, Some(name)) = (starts, ends, self.ident(k)) {
                    pending.insert(name.to_string(), None);
                }
                k += 1;
            }
        }
    }

    /// Adds a declaration: into the pending header names when inside parentheses, otherwise
    /// into the innermost block.
    fn declare(
        layers: &mut [Vars],
        pending: &mut Vars,
        paren_depth: usize,
        name: &str,
        ty: Option<String>,
    ) {
        if name.is_empty() {
            return;
        }
        if paren_depth > 0 {
            pending.insert(name.to_string(), ty);
        } else if let Some(top) = layers.last_mut() {
            top.insert(name.to_string(), ty);
        }
    }
}

/// Finds a name: header names first, then blocks from the innermost out, then parameters, then
/// fields. The outer result is `None` when the name is not declared at all.
fn lookup<'s>(pending: &'s Vars, layers: &'s [Vars], name: &str) -> Option<&'s Option<String>> {
    pending
        .get(name)
        .or_else(|| layers.iter().rev().find_map(|layer| layer.get(name)))
}
