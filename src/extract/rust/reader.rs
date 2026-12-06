//! Token helpers and the item scanner of the Rust reader.
//!
//! [`RustReader::items`] walks the tokens of a module (a whole file, or the body of an inline
//! `mod x { }`) and cuts it into items: `use`, `mod`, `struct`, `enum`, `union`, `trait`,
//! `impl`, `fn`, `const`, `static`, `type`, macros. For each it records its attributes, its
//! visibility, its name and where its parts start and end. Bodies are skipped by matching
//! braces; what is inside them is read later.

use crate::extract::syntax::cursor::{LineIndex, TokenCursor};
use crate::extract::syntax::token::{Spanned, Token};
use crate::model::Visibility;

/// One outer attribute, `#[name(args)]` or `#[name = value]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Attr {
    /// The path of the attribute, such as `derive`, `cfg`, `serde` or `tokio::main`.
    pub name: String,
    /// The tokens inside its parentheses (or after `=`), as a range.
    pub args: (usize, usize),
}

/// What an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ItemKind {
    Use,
    Mod,
    Struct,
    Enum,
    Union,
    Trait,
    Impl,
    Fn,
    Const,
    Static,
    /// A `type` alias, a macro, an `extern` block or anything unreadable: skipped.
    Other,
}

/// One item of a module or of an `impl` or `trait` body.
#[derive(Debug, Clone)]
pub(super) struct Item {
    pub kind: ItemKind,
    /// Empty for `use`, `impl` and skipped items.
    pub name: String,
    pub visibility: Visibility,
    pub attrs: Vec<Attr>,
    /// The first token of the item, attributes included.
    pub start: usize,
    /// The token of its keyword (`fn`, `struct`, ...).
    pub keyword: usize,
    /// The token after the item.
    pub end: usize,
    /// The inside of its braces (`{` and `}` excluded), when it has a body.
    pub body: Option<(usize, usize)>,
    /// For a tuple struct, the inside of its parentheses.
    pub tuple: Option<(usize, usize)>,
}

impl Item {
    /// Whether the item only exists in tests: `#[test]` or `#[cfg(test)]` (but not
    /// `#[cfg(not(test))]`).
    pub fn is_test(&self, reader: &RustReader<'_>) -> bool {
        self.attrs.iter().any(|attr| {
            attr.name == "test"
                || attr.name.ends_with("::test")
                || (attr.name == "cfg"
                    && reader.has_word(attr.args, "test")
                    && !reader.has_word(attr.args, "not"))
        })
    }

    /// The names inside `#[derive(...)]`, in source order.
    pub fn derives(&self, reader: &RustReader<'_>) -> Vec<String> {
        self.attrs
            .iter()
            .filter(|attr| attr.name == "derive")
            .flat_map(|attr| (attr.args.0..attr.args.1).filter_map(|k| reader.ident(k)))
            .filter(|word| word.starts_with(char::is_uppercase))
            .map(str::to_string)
            .collect()
    }
}

/// Attributes that say nothing about what an item is for; they are not listed as annotations.
const QUIET_ATTRIBUTES: &[&str] = &[
    "doc",
    "derive",
    "allow",
    "warn",
    "deny",
    "forbid",
    "expect",
    "inline",
    "must_use",
    "cfg",
    "cfg_attr",
    "rustfmt",
    "clippy",
    "non_exhaustive",
    "automatically_derived",
    "track_caller",
    "cold",
];

/// Reads tokens of one Rust file.
pub(super) struct RustReader<'a> {
    pub src: &'a str,
    pub toks: &'a [Spanned<'a>],
    lines: LineIndex,
}

impl<'a> TokenCursor<'a> for RustReader<'a> {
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

impl<'a> RustReader<'a> {
    pub fn new(src: &'a str, toks: &'a [Spanned<'a>]) -> Self {
        RustReader {
            src,
            toks,
            lines: LineIndex::new(src),
        }
    }

    /// Whether `::` starts at `i`.
    pub fn is_path_sep(&self, i: usize) -> bool {
        self.is_sym(i, ':') && self.is_sym(i + 1, ':')
    }

    /// Whether the token before `i` closes a `::`, so the name at `i` is not the start of a path.
    pub fn after_path_sep(&self, i: usize) -> bool {
        i >= 2 && self.is_path_sep(i - 2)
    }

    /// Whether the token before `i` is a `.`: the name at `i` is a field or a method.
    pub fn after_dot(&self, i: usize) -> bool {
        i > 0 && self.is_sym(i - 1, '.') && !(i > 1 && self.is_sym(i - 2, '.'))
    }

    /// Whether `word` appears among the tokens of `range`.
    pub fn has_word(&self, range: (usize, usize), word: &str) -> bool {
        (range.0..range.1).any(|k| self.is_word(k, word))
    }

    /// Given `toks[i]` is `<`, returns the index after the matching `>`. The `>` of `->` does
    /// not count. Stops (returning that index) at `;`, `{` or `}`, which cannot be in generics.
    pub fn skip_angle(&self, i: usize) -> usize {
        let mut depth = 0usize;
        let mut j = i;
        while j < self.toks.len() {
            match self.toks[j].token {
                Token::Symbol('<') => depth += 1,
                Token::Symbol('>') if !(j > 0 && self.is_sym(j - 1, '-')) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return j + 1;
                    }
                }
                Token::Symbol(';' | '{' | '}') => return j,
                Token::Symbol('(') => j = self.skip_balanced(j, '(', ')') - 1,
                Token::Symbol('[') => j = self.skip_balanced(j, '[', ']') - 1,
                _ => {}
            }
            j += 1;
        }
        j
    }

    /// From `i`, the index of the first `{` or `;` outside parentheses, brackets and generics,
    /// before `limit`. Returns `limit` when there is none.
    pub fn find_body_or_end(&self, mut i: usize, limit: usize) -> usize {
        while i < limit {
            match self.toks[i].token {
                Token::Symbol('{' | ';') => return i,
                Token::Symbol('(') => i = self.skip_balanced(i, '(', ')'),
                Token::Symbol('[') => i = self.skip_balanced(i, '[', ']'),
                Token::Symbol('<') => i = self.skip_angle(i).max(i + 1),
                _ => i += 1,
            }
        }
        limit
    }

    /// From `i`, the index after the `;` that ends a statement, with brackets of all kinds
    /// balanced. Never goes past `limit` or a `}` that closes the enclosing block.
    pub fn statement_end(&self, mut i: usize, limit: usize) -> usize {
        while i < limit {
            match self.toks[i].token {
                Token::Symbol(';') => return i + 1,
                Token::Symbol('}') => return i,
                Token::Symbol('(') => i = self.skip_balanced(i, '(', ')'),
                Token::Symbol('[') => i = self.skip_balanced(i, '[', ']'),
                Token::Symbol('{') => i = self.skip_balanced(i, '{', '}'),
                _ => i += 1,
            }
        }
        limit
    }

    // ----- items -----

    /// Cuts the tokens `from..to` into items.
    pub fn items(&self, from: usize, to: usize) -> Vec<Item> {
        let mut items = Vec::new();
        let mut i = from;
        while i < to {
            if self.is_sym(i, ';') || self.is_sym(i, '}') {
                i += 1;
                continue;
            }
            let item = self.item(i, to);
            i = item.end.max(i + 1);
            items.push(item);
        }
        items
    }

    /// Reads the item that starts at `start`.
    fn item(&self, start: usize, limit: usize) -> Item {
        let mut i = start;
        let mut attrs = Vec::new();
        // Attributes: `#[...]` is kept, an inner `#![...]` is skipped.
        while self.is_sym(i, '#') {
            let inner = self.is_sym(i + 1, '!');
            let open = if inner { i + 2 } else { i + 1 };
            if !self.is_sym(open, '[') {
                break;
            }
            let close = self.skip_balanced(open, '[', ']');
            if !inner {
                attrs.push(self.attribute(open + 1, close.saturating_sub(1)));
            }
            i = close;
        }
        let (visibility, after_vis) = self.visibility(i);
        i = after_vis;
        // Qualifiers before the keyword.
        loop {
            match self.ident(i) {
                Some("async" | "unsafe" | "default" | "auto") => i += 1,
                Some("const")
                    if matches!(
                        self.ident(i + 1),
                        Some("fn" | "unsafe" | "async" | "extern")
                    ) =>
                {
                    i += 1
                }
                Some("extern") if !self.is_word(i + 1, "crate") => {
                    i += 1;
                    if matches!(self.toks.get(i).map(|t| t.token), Some(Token::Literal)) {
                        i += 1;
                    }
                }
                _ => break,
            }
        }
        let mut item = Item {
            kind: ItemKind::Other,
            name: String::new(),
            visibility,
            attrs,
            start,
            keyword: i,
            end: i + 1,
            body: None,
            tuple: None,
        };
        let name_at = |k: usize| self.ident(k).unwrap_or("").to_string();
        match self.ident(i) {
            Some("use") => {
                item.kind = ItemKind::Use;
                item.end = self.statement_end(i, limit);
            }
            Some("mod") => {
                item.kind = ItemKind::Mod;
                item.name = name_at(i + 1);
                self.finish_braced(&mut item, i + 2, limit);
            }
            Some(kw @ ("struct" | "union")) if self.ident(i + 1).is_some() => {
                item.kind = if kw == "struct" {
                    ItemKind::Struct
                } else {
                    ItemKind::Union
                };
                item.name = name_at(i + 1);
                self.finish_struct(&mut item, i + 2, limit);
            }
            Some(kw @ ("enum" | "trait")) => {
                item.kind = if kw == "enum" {
                    ItemKind::Enum
                } else {
                    ItemKind::Trait
                };
                item.name = name_at(i + 1);
                self.finish_braced(&mut item, i + 2, limit);
            }
            Some("impl") => {
                item.kind = ItemKind::Impl;
                self.finish_braced(&mut item, i + 1, limit);
            }
            Some("fn") => {
                item.kind = ItemKind::Fn;
                item.name = name_at(i + 1);
                self.finish_braced(&mut item, i + 2, limit);
            }
            Some(kw @ ("const" | "static")) => {
                item.kind = if kw == "const" {
                    ItemKind::Const
                } else {
                    ItemKind::Static
                };
                let name = if self.is_word(i + 1, "mut") {
                    i + 2
                } else {
                    i + 1
                };
                item.name = name_at(name);
                item.end = self.statement_end(i, limit);
            }
            Some(_) if self.is_sym(i + 1, '!') => {
                // A macro: `macro_rules! name { }` or an invocation such as `thread_local! { }`.
                let mut j = i + 2;
                if self.ident(j).is_some() {
                    j += 1;
                }
                item.end = match self.toks.get(j).map(|t| t.token) {
                    Some(Token::Symbol('{')) => self.skip_balanced(j, '{', '}'),
                    Some(Token::Symbol('(')) => self.statement_end(j, limit),
                    Some(Token::Symbol('[')) => self.statement_end(j, limit),
                    _ => self.statement_end(i, limit),
                };
            }
            _ => {
                // `type`, `extern crate`, `extern { }` or something unreadable. A type alias keeps
                // its name, so that paths through it count as paths into the project.
                if self.is_word(i, "type") {
                    item.name = name_at(i + 1);
                }
                let at = self.find_body_or_end(i, limit);
                item.end = if self.is_sym(at, '{') {
                    self.skip_balanced(at, '{', '}')
                } else {
                    (at + 1).min(limit)
                };
            }
        }
        item.end = item.end.min(limit).max(start + 1);
        item
    }

    /// Ends an item that has either a `{ body }` or a `;`, after its header from `from`.
    fn finish_braced(&self, item: &mut Item, from: usize, limit: usize) {
        let at = self.find_body_or_end(from, limit);
        if self.is_sym(at, '{') {
            let close = self.skip_balanced(at, '{', '}');
            item.body = Some((at + 1, close.saturating_sub(1).max(at + 1)));
            item.end = close;
        } else {
            item.end = (at + 1).min(limit);
        }
    }

    /// Ends a struct: `{ fields }`, `( fields ) where ... ;` or `;`.
    fn finish_struct(&self, item: &mut Item, mut j: usize, limit: usize) {
        if self.is_sym(j, '<') {
            j = self.skip_angle(j);
        }
        if self.is_sym(j, '(') {
            let close = self.skip_balanced(j, '(', ')');
            item.tuple = Some((j + 1, close.saturating_sub(1).max(j + 1)));
            j = close;
        }
        self.finish_braced(item, j, limit);
    }

    /// Reads `pub`, `pub(crate)`, `pub(super)`, `pub(in path)` at `i`. Returns the visibility and
    /// the index after it. `pub` is public; a restricted `pub(...)` is visible inside the crate,
    /// which is closest to Java's package visibility; no `pub` is private.
    pub fn visibility(&self, i: usize) -> (Visibility, usize) {
        if !self.is_word(i, "pub") {
            return (Visibility::Private, i);
        }
        if self.is_sym(i + 1, '(') {
            let close = self.skip_balanced(i + 1, '(', ')');
            let only_self = self.is_word(i + 2, "self") && close == i + 4;
            let visibility = if only_self {
                Visibility::Private
            } else {
                Visibility::Package
            };
            return (visibility, close);
        }
        (Visibility::Public, i + 1)
    }

    /// Reads the attributes `#[...]` that start at `i`. Returns them and the index after them.
    pub fn attributes(&self, mut i: usize) -> (Vec<Attr>, usize) {
        let mut attrs = Vec::new();
        while self.is_sym(i, '#') && self.is_sym(i + 1, '[') {
            let close = self.skip_balanced(i + 1, '[', ']');
            attrs.push(self.attribute(i + 2, close.saturating_sub(1)));
            i = close;
        }
        (attrs, i)
    }

    /// Reads the inside of `#[...]` (tokens `from..to`).
    fn attribute(&self, from: usize, to: usize) -> Attr {
        let mut name = String::new();
        let mut j = from;
        while let Some(part) = self.ident(j).filter(|_| j < to) {
            name.push_str(part);
            j += 1;
            if self.is_path_sep(j) {
                name.push_str("::");
                j += 2;
            } else {
                break;
            }
        }
        let args = if self.is_sym(j, '(') {
            let close = self.skip_balanced(j, '(', ')').min(to + 1);
            (j + 1, close.saturating_sub(1))
        } else {
            (j, to)
        };
        Attr { name, args }
    }

    /// The attribute names worth listing as annotations, in source order.
    pub fn annotations(&self, attrs: &[Attr]) -> Vec<String> {
        attrs
            .iter()
            .map(|attr| attr.name.clone())
            .filter(|name| !name.is_empty() && !QUIET_ATTRIBUTES.contains(&name.as_str()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::java::lexer::lex;

    fn kinds_and_names(src: &str) -> Vec<(ItemKind, String, Visibility)> {
        let lexed = lex(src);
        let reader = RustReader::new(src, &lexed.tokens);
        reader
            .items(0, lexed.tokens.len())
            .into_iter()
            .map(|item| (item.kind, item.name, item.visibility))
            .collect()
    }

    #[test]
    fn items_are_cut_at_their_ends() {
        let src = r#"
#![allow(dead_code)]
use std::collections::{HashMap, HashSet};
pub mod a;
mod b { fn inner() {} }
pub(crate) struct S<T: Into<String>> where T: Clone { x: T }
struct Tuple(pub u8, String);
struct Unit;
pub enum E { A, B(u8) }
pub trait Tr: Clone { fn f(&self) -> u8; }
impl<T> Tr for S<T> { fn f(&self) -> u8 { 1 } }
pub(super) fn g<F: Fn() -> u8>(f: F) -> Result<(), String> { Ok(()) }
pub const fn h() -> u8 { 0 }
const LIMIT: [u8; 2] = [1, 2];
static mut COUNT: usize = 0;
type Alias = HashMap<String, u8>;
macro_rules! m { ($x:expr) => { $x }; }
unsafe impl Send for Unit {}
extern crate core;
"#;
        let found = kinds_and_names(src);
        let expected = [
            (ItemKind::Use, "", Visibility::Private),
            (ItemKind::Mod, "a", Visibility::Public),
            (ItemKind::Mod, "b", Visibility::Private),
            (ItemKind::Struct, "S", Visibility::Package),
            (ItemKind::Struct, "Tuple", Visibility::Private),
            (ItemKind::Struct, "Unit", Visibility::Private),
            (ItemKind::Enum, "E", Visibility::Public),
            (ItemKind::Trait, "Tr", Visibility::Public),
            (ItemKind::Impl, "", Visibility::Private),
            (ItemKind::Fn, "g", Visibility::Package),
            (ItemKind::Fn, "h", Visibility::Public),
            (ItemKind::Const, "LIMIT", Visibility::Private),
            (ItemKind::Static, "COUNT", Visibility::Private),
            (ItemKind::Other, "Alias", Visibility::Private),
            (ItemKind::Other, "", Visibility::Private),
            (ItemKind::Impl, "", Visibility::Private),
            (ItemKind::Other, "", Visibility::Private),
        ];
        let expected: Vec<_> = expected
            .iter()
            .map(|(k, n, v)| (*k, n.to_string(), *v))
            .collect();
        assert_eq!(found, expected);
    }

    #[test]
    fn attributes_tests_and_derives() {
        let src = "#[derive(Debug, Clone, serde::Serialize)]\n#[serde(rename_all = \"lowercase\")]\nstruct A;\n#[cfg(test)]\nmod tests {}\n#[cfg(not(test))]\nfn real() {}\n#[test]\nfn t() {}\n#[tokio::test]\nasync fn t2() {}";
        let lexed = lex(src);
        let reader = RustReader::new(src, &lexed.tokens);
        let items = reader.items(0, lexed.tokens.len());
        assert_eq!(items[0].derives(&reader), ["Debug", "Clone", "Serialize"]);
        assert_eq!(reader.annotations(&items[0].attrs), ["serde"]);
        let tests: Vec<bool> = items.iter().map(|i| i.is_test(&reader)).collect();
        assert_eq!(tests, [false, true, false, true, true]);
    }

    #[test]
    fn bodies_and_tuple_fields_are_found() {
        let src = "fn f(a: u8) -> u8 { a + 1 }\nstruct P(u8, u16);\ntrait T;";
        let lexed = lex(src);
        let reader = RustReader::new(src, &lexed.tokens);
        let items = reader.items(0, lexed.tokens.len());
        let body = items[0].body.expect("fn body");
        assert_eq!(reader.text(body.0, body.1), "a + 1");
        let tuple = items[1].tuple.expect("tuple fields");
        assert_eq!(reader.text(tuple.0, tuple.1), "u8, u16");
        assert!(items[2].body.is_none());
    }

    // ----- characterization: token helpers -----

    /// Runs `check` on a reader over `src`.
    fn with_reader(src: &str, check: impl FnOnce(&RustReader<'_>)) {
        let lexed = lex(src);
        let reader = RustReader::new(src, &lexed.tokens);
        check(&reader);
    }

    #[test]
    fn skip_angle_returns_the_index_after_the_matching_angle() {
        // `<` 0, `A` 1, `,` 2, `B` 3, `<` 4, `C` 5, `>` 6, `>` 7, `x` 8.
        with_reader("<A, B<C>> x", |r| assert_eq!(r.skip_angle(0), 8));
    }

    #[test]
    fn skip_angle_ignores_the_arrow_and_skips_parentheses_and_brackets() {
        // `<` 0 `F` 1 `:` 2 `Fn` 3 `(` 4 `A` 5 `)` 6 `-` 7 `>` 8 `B` 9 `>` 10 `x` 11.
        with_reader("<F: Fn(A) -> B> x", |r| assert_eq!(r.skip_angle(0), 11));
        // The `;` inside `[u8; N]` and the `>` inside `(a > b)` are skipped with their brackets.
        with_reader("<[u8; N], (A, B)> x", |r| assert_eq!(r.skip_angle(0), 13));
        with_reader("<(A > B)> x", |r| assert_eq!(r.skip_angle(0), 7));
    }

    #[test]
    fn skip_angle_stops_at_a_semicolon_or_a_brace() {
        for stop in [";", "{", "}"] {
            let src = format!("<A {stop} B> x");
            // Returns the index of the stop character itself.
            with_reader(&src, |r| assert_eq!(r.skip_angle(0), 2, "{src}"));
        }
        // Other characters do not stop it.
        with_reader("<A = B> x", |r| assert_eq!(r.skip_angle(0), 5));
        // Running off the end gives the number of tokens.
        with_reader("<A, B", |r| assert_eq!(r.skip_angle(0), 4));
        // So does an unclosed parenthesis inside.
        with_reader("<A (B", |r| assert_eq!(r.skip_angle(0), 4));
    }

    #[test]
    fn after_dot_is_false_after_two_dots() {
        with_reader("a.b", |r| {
            assert!(r.after_dot(2));
            assert!(!r.after_dot(0));
        });
        with_reader("a..b", |r| assert!(!r.after_dot(3)));
        with_reader("0..n", |r| assert!(!r.after_dot(3)));
        // After three dots the token before the name is a `.` after a `.`: false as well.
        with_reader("a...b", |r| assert!(!r.after_dot(4)));
    }

    #[test]
    fn line_of_past_the_last_token_is_the_line_of_the_end_of_the_source() {
        // With a trailing newline the end of the source is on a line of its own.
        with_reader("a\nb\n", |r| {
            assert_eq!(r.line_of(0), 1);
            assert_eq!(r.line_of(1), 2);
            assert_eq!(r.line_of(2), 3, "one past the end");
            assert_eq!(r.line_of_offset(4), 3);
            assert_eq!(r.line_of_offset(99), 3);
        });
        with_reader("a\nb", |r| {
            assert_eq!(r.line_of(0), 1);
            assert_eq!(r.line_of(1), 2);
            assert_eq!(r.line_of(2), 2, "one past the end");
            assert_eq!(r.line_of_offset(3), 2);
            assert_eq!(r.line_of_offset(99), 2);
        });
        // No tokens at all.
        with_reader("", |r| assert_eq!(r.line_of(0), 1));
        // The offset of a line break is on the line it ends.
        with_reader("a\nb", |r| assert_eq!(r.line_of_offset(1), 1));
    }

    #[test]
    fn text_clamps_the_end_to_the_last_token() {
        with_reader("a  +\n\t b", |r| {
            assert_eq!(r.text(0, 3), "a + b");
            assert_eq!(r.text(1, 99), "+ b");
            assert_eq!(r.text(3, 99), "");
            assert_eq!(r.text(2, 1), "");
        });
    }

    #[test]
    fn lines_are_counted_from_one() {
        let src = "a\nb\n\nc";
        let lexed = lex(src);
        let reader = RustReader::new(src, &lexed.tokens);
        let lines: Vec<usize> = (0..3).map(|i| reader.line_of(i)).collect();
        assert_eq!(lines, [1, 2, 4]);
    }
}
