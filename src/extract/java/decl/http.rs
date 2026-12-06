//! Reads the HTTP verb and path from Spring mapping annotations (`@GetMapping("/x")`,
//! `@RequestMapping(value = "/x", method = RequestMethod.POST)`...).
//!
//! The annotation arguments are read from the tokens. A path that is a plain string literal is
//! used without its quotes; anything else (a constant, a concatenation) is copied as it is
//! written in the source.

use super::{Parser, Token};
use crate::extract::syntax::cursor::TokenCursor;
use crate::model::Http;

/// One annotation seen on a declaration: its simple name and the token range of its arguments
/// (between the parentheses), if it has any.
pub(super) type AnnotationUse = (String, Option<(usize, usize)>);

/// A path piece and whether it is a plain string literal.
pub(super) type PathPart = (String, bool);

const HTTP_METHODS: &[&str] = &[
    "GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE",
];

/// The verb for a mapping annotation, if the name is one. `RequestMapping` is `ANY` until its
/// `method` argument says otherwise.
fn verb_of(annotation: &str) -> Option<&'static str> {
    Some(match annotation {
        "GetMapping" => "GET",
        "PostMapping" => "POST",
        "PutMapping" => "PUT",
        "DeleteMapping" => "DELETE",
        "PatchMapping" => "PATCH",
        "RequestMapping" => "ANY",
        _ => return None,
    })
}

impl Parser<'_> {
    /// The path piece of the first mapping annotation among `uses`, or `None` when there is no
    /// mapping annotation. An annotation without a path gives an empty piece.
    pub(super) fn mapping_path(&self, uses: &[AnnotationUse]) -> Option<PathPart> {
        let (_, args) = uses.iter().find(|(name, _)| verb_of(name).is_some())?;
        Some(
            args.and_then(|(from, to)| self.path_argument(from, to))
                .unwrap_or_default(),
        )
    }

    /// The HTTP endpoint of a method with these annotations, given the class-level path prefix.
    pub(super) fn http_of(&self, uses: &[AnnotationUse], prefix: &[PathPart]) -> Option<Http> {
        let (name, args) = uses.iter().find(|(name, _)| verb_of(name).is_some())?;
        let mut verb = verb_of(name)?.to_string();
        if name == "RequestMapping" {
            if let Some(found) = args.and_then(|(from, to)| self.method_argument(from, to)) {
                verb = found;
            }
        }
        let own = args
            .and_then(|(from, to)| self.path_argument(from, to))
            .unwrap_or_default();
        let mut parts: Vec<PathPart> = prefix.to_vec();
        parts.push(own);
        Some(Http {
            verb,
            path: join_url_parts(&parts),
        })
    }

    /// The text of `@Operation(summary = "...")` among `uses`: a string literal, or literals
    /// joined with `+`, trimmed. Empty when there is no such annotation or the value is anything
    /// else.
    pub(super) fn operation_summary(&self, uses: &[AnnotationUse]) -> String {
        let Some((_, Some((from, to)))) = uses.iter().find(|(name, _)| name == "Operation") else {
            return String::new();
        };
        for (index, (a, b)) in self.split_arguments(*from, *to).into_iter().enumerate() {
            let (name, start, end) = self.argument_parts(index, a, b);
            if name == "summary" {
                return self.joined_literals(start, end).unwrap_or_default();
            }
        }
        String::new()
    }

    /// `"a" + "b"` as one string; `None` if the tokens are anything but literals and `+`.
    fn joined_literals(&self, from: usize, to: usize) -> Option<String> {
        let mut text = String::new();
        for (n, i) in (from..to).enumerate() {
            let token = &self.toks[i];
            if n % 2 == 1 {
                (token.token == Token::Symbol('+')).then_some(())?;
            } else {
                let raw = &self.src[token.start..token.end];
                let is_literal = token.token == Token::Literal
                    && raw.starts_with('"')
                    && !raw.starts_with("\"\"\"");
                is_literal.then_some(())?;
                text.push_str(&raw[1..raw.len().saturating_sub(1)].replace("\\\"", "\""));
            }
        }
        // An expression must end after a literal, not after a `+`.
        ((to - from) % 2 == 1).then(|| text.trim().to_string())
    }

    /// Splits the argument tokens `from..to` at commas outside brackets.
    fn split_arguments(&self, from: usize, to: usize) -> Vec<(usize, usize)> {
        let mut parts = Vec::new();
        let (mut depth, mut start) = (0usize, from);
        for (i, spanned) in self.toks.iter().enumerate().take(to).skip(from) {
            match spanned.token {
                Token::Symbol('(' | '{' | '[') => depth += 1,
                Token::Symbol(')' | '}' | ']') => depth = depth.saturating_sub(1),
                Token::Symbol(',') if depth == 0 => {
                    parts.push((start, i));
                    start = i + 1;
                }
                _ => {}
            }
        }
        if start < to {
            parts.push((start, to));
        }
        parts
    }

    /// The `(name, value range)` of one argument: `name = value` or a bare first value.
    fn argument_parts(&self, index: usize, from: usize, to: usize) -> (String, usize, usize) {
        match (self.ident(from), self.is_sym(from + 1, '=')) {
            (Some(name), true) => (name.to_string(), from + 2, to),
            _ => (if index == 0 { "value" } else { "" }.to_string(), from, to),
        }
    }

    /// The path given as `value`, `path` or the first bare argument. For an array
    /// (`{"/a", "/b"}`) the first element.
    fn path_argument(&self, from: usize, to: usize) -> Option<PathPart> {
        for (index, (a, b)) in self.split_arguments(from, to).into_iter().enumerate() {
            let (name, start, end) = self.argument_parts(index, a, b);
            if name == "value" || name == "path" {
                return Some(self.first_expression(start, end));
            }
        }
        None
    }

    /// The first element of an array initialiser, or the whole expression otherwise, as a path
    /// piece.
    fn first_expression(&self, from: usize, to: usize) -> PathPart {
        let (mut start, mut end) = (from, to);
        if self.is_sym(start, '{') {
            start += 1;
            end = self
                .split_arguments(start, to.saturating_sub(1).max(start))
                .first()
                .map_or(start, |&(_, e)| e);
        }
        if end == start + 1 {
            let token = &self.toks[start];
            let text = &self.src[token.start..token.end];
            if token.token == Token::Literal && text.starts_with('"') {
                return (text.trim_matches('"').to_string(), true);
            }
        }
        (self.text(start, end), false)
    }

    /// The verb named by `method = RequestMethod.POST` (or `method = POST`, or an array).
    fn method_argument(&self, from: usize, to: usize) -> Option<String> {
        for (index, (a, b)) in self.split_arguments(from, to).into_iter().enumerate() {
            let (name, start, end) = self.argument_parts(index, a, b);
            if name == "method" {
                return (start..end)
                    .filter_map(|i| self.ident(i))
                    .find(|word| HTTP_METHODS.contains(word))
                    .map(str::to_string);
            }
        }
        None
    }
}

/// Joins path pieces with single slashes. A literal piece gets a leading slash; a piece that is
/// not a literal is left as it is written.
pub(super) fn join_url_parts(parts: &[PathPart]) -> String {
    let mut path = String::new();
    for (piece, literal) in parts.iter().filter(|(piece, _)| !piece.is_empty()) {
        if path.is_empty() {
            path = if *literal && !piece.starts_with('/') {
                format!("/{piece}")
            } else {
                piece.clone()
            };
        } else {
            path = format!(
                "{}/{}",
                path.trim_end_matches('/'),
                piece.trim_start_matches('/')
            );
        }
    }
    if path.is_empty() {
        "/".to_string()
    } else {
        path
    }
}
