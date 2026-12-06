//! Cuts a TypeScript script into its top-level statements and says what each one declares:
//! imports and re-exports, functions, variables, classes, interfaces, type aliases, enums, and
//! the other statements (expressions such as `onMounted(...)`).
//!
//! Nothing is resolved here; [`build`](super::build) gives the declarations their meaning. A few
//! readers of expressions are shared: [`callable`] (a function or arrow function),
//! [`call_parts`] (`name.name<T>(args)`) and [`object_entries`] (the entries of `{ ... }`).

use super::reader::TsReader;
use crate::extract::syntax::cursor::TokenCursor;
use crate::extract::syntax::token::Token;
use crate::model::Visibility;

/// A range of token indices, `from..to`.
pub type Range = (usize, usize);

/// What an import binding takes from its module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Imported {
    Default,
    /// `* as name`: the whole module.
    Namespace,
    Named(String),
}

/// One name brought in by an `import`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub local: String,
    /// The module specifier, as written (`@/api`, `./Foo.vue`, `vue`).
    pub source: String,
    pub imported: Imported,
    pub type_only: bool,
}

/// `export * from '...'` (no names) or `export { a, b as c } from '...'`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReExport {
    pub source: String,
    /// `(exported, imported)` pairs; `None` for `export *`.
    pub names: Option<Vec<(String, String)>>,
}

/// A function or an arrow function: where its parameters, return type and body are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Callable {
    pub is_async: bool,
    /// The tokens inside the parentheses (a lone parameter `x => ...` is its own range).
    pub params: Range,
    pub ret: Option<Range>,
    /// The body with its braces, or the expression of an arrow function.
    pub body: Range,
    /// The body is a block in braces.
    pub block: bool,
}

/// A name bound by a declaration; `prop` is the property it is taken from when destructured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub local: String,
    pub prop: Option<String>,
}

/// What a member of a class, an interface or an object type is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemberKind {
    Property {
        ty: Option<Range>,
        init: Option<Range>,
    },
    /// A method, a getter or setter (`accessor`), or a call signature `(e: 'x'): void` (with an
    /// empty name). `body` is `None` when it has no body.
    Method {
        func: Callable,
        has_body: bool,
        accessor: bool,
    },
    Constructor(Callable),
}

/// A member of a class, an interface or an object type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub kind: MemberKind,
    /// The visibility written on it (`private`, `#name`...), if any.
    pub visibility: Option<Visibility>,
    pub is_static: bool,
    pub readonly: bool,
    pub optional: bool,
    pub is_override: bool,
    pub decorators: Vec<String>,
    pub start: usize,
    pub end: usize,
}

/// What a top-level statement declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decl {
    Import(Vec<Binding>),
    ReExport(ReExport),
    /// `export { a, b as c }`: `(local, exported)` pairs.
    ExportNames(Vec<(String, String)>),
    Function {
        name: String,
        func: Callable,
    },
    Var {
        constant: bool,
        names: Vec<Name>,
        ty: Option<Range>,
        init: Option<Range>,
    },
    Class {
        name: String,
        is_abstract: bool,
        extends: Option<Range>,
        implements: Option<Range>,
        members: Vec<Member>,
        decorators: Vec<String>,
    },
    Interface {
        name: String,
        extends: Option<Range>,
        members: Vec<Member>,
    },
    TypeAlias {
        name: String,
        value: Range,
    },
    Enum {
        name: String,
    },
    /// `export default <expression>`.
    DefaultExpr(Range),
    /// Any other statement.
    Expr(Range),
}

/// One top-level statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt {
    pub decl: Decl,
    pub exported: bool,
    /// `export default function ...` or `export default class ...`.
    pub default: bool,
    pub start: usize,
    pub end: usize,
    /// The doc comment before the statement, as a byte range of the source.
    pub doc: Option<(usize, usize)>,
}

/// One entry of an object literal `{ key: value, key, key() { } }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    /// The value after `:`; `None` for a shorthand `{ key }` or a method.
    pub value: Option<Range>,
    /// A method written `key() { }` (or `async key()`, `get key()`).
    pub method: Option<Callable>,
    pub start: usize,
    pub end: usize,
}

/// Reads the top-level statements of tokens `from..to`.
pub fn read(reader: &TsReader<'_>, docs: &[(usize, usize)], from: usize, to: usize) -> Vec<Stmt> {
    let mut out = Vec::new();
    for (start, end) in reader.statements(from, to) {
        let doc = reader.doc_before(start, docs);
        for (decl, exported, default) in statement(reader, start, end) {
            out.push(Stmt {
                decl,
                exported,
                default,
                start,
                end,
                doc,
            });
        }
    }
    out
}

/// What the statement `start..end` declares (several for `const a = 1, b = 2`), each with
/// whether it is exported and whether it is the default export.
fn statement(r: &TsReader<'_>, start: usize, end: usize) -> Vec<(Decl, bool, bool)> {
    let mut k = start;
    let mut decorators = Vec::new();
    while r.is_sym(k, '@') {
        decorators.extend(r.ident(k + 1).map(str::to_string));
        k = skip_decorator(r, k, end);
    }
    let exported = r.is_word(k, "export");
    if exported {
        k += 1;
        if r.is_word(k, "default") {
            let inner = k + 1;
            let named = r.is_word(inner, "function")
                || r.is_word(inner, "class")
                || r.is_word(inner, "abstract")
                || (r.is_word(inner, "async") && r.is_word(inner + 1, "function"));
            if !named {
                return vec![(Decl::DefaultExpr((inner, end)), true, true)];
            }
            return declaration(r, inner, end, decorators)
                .into_iter()
                .map(|d| (d, true, true))
                .collect();
        }
        if r.is_sym(k, '*') || r.is_sym(k, '{') || (r.is_word(k, "type") && r.is_sym(k + 1, '{')) {
            return vec![(export_clause(r, k, end), true, false)];
        }
    }
    if r.is_word(k, "import") && !r.is_sym(k + 1, '(') && !r.is_sym(k + 1, '.') {
        return vec![(Decl::Import(import_clause(r, k + 1, end)), false, false)];
    }
    declaration(r, k, end, decorators)
        .into_iter()
        .map(|d| (d, exported, false))
        .collect()
}

/// Skips a decorator `@name`, `@a.b` or `@name(...)` at `k`.
fn skip_decorator(r: &TsReader<'_>, mut k: usize, end: usize) -> usize {
    k += 1;
    while k < end && (r.ident(k).is_some() || r.is_sym(k, '.')) {
        k += 1;
    }
    if r.is_sym(k, '(') {
        k = r.skip_balanced(k, '(', ')');
    }
    k
}

/// A declaration (or a plain expression statement) at `k`.
fn declaration(r: &TsReader<'_>, mut k: usize, end: usize, decorators: Vec<String>) -> Vec<Decl> {
    if r.is_word(k, "declare") {
        k += 1;
    }
    let word = r.ident(k).unwrap_or("");
    match word {
        "async" if r.is_word(k + 1, "function") => {
            function(r, k + 1, end, true).into_iter().collect()
        }
        "function" => function(r, k, end, false).into_iter().collect(),
        "const" if r.is_word(k + 1, "enum") => enum_decl(r, k + 2),
        "const" | "let" | "var" => variables(r, k + 1, end, word == "const"),
        "abstract" if r.is_word(k + 1, "class") => class(r, k + 1, end, true, decorators),
        "class" => class(r, k, end, false, decorators),
        "interface" => interface(r, k, end),
        "enum" => enum_decl(r, k + 1),
        "type" if r.ident(k + 1).is_some() && (r.is_sym(k + 2, '=') || r.is_sym(k + 2, '<')) => {
            let name = r.ident(k + 1).unwrap_or_default().to_string();
            let mut v = k + 2;
            if r.is_sym(v, '<') {
                v = r.skip_angle(v);
            }
            vec![Decl::TypeAlias {
                name,
                value: (v + 1, end),
            }]
        }
        _ => vec![Decl::Expr((k, end))],
    }
}

/// `function name<T>(params): Ret { body }` with `function` at `k`.
fn function(r: &TsReader<'_>, k: usize, end: usize, is_async: bool) -> Option<Decl> {
    let mut n = k + 1;
    if r.is_sym(n, '*') {
        n += 1;
    }
    let name = r
        .ident(n)
        .map_or_else(|| "default".to_string(), str::to_string);
    let func = callable(r, k, end)?;
    Some(Decl::Function {
        name,
        func: Callable { is_async, ..func },
    })
}

/// A function expression or arrow function in `from..to`: `async? function name?<T>(..): R
/// { }`, `async? <T>(..): R => ...` or `async? x => ...`. `None` when the range is something
/// else.
pub fn callable(r: &TsReader<'_>, from: usize, to: usize) -> Option<Callable> {
    let mut k = from;
    let is_async = r.is_word(k, "async") && !r.is_sym(k + 1, '=');
    if is_async {
        k += 1;
    }
    if r.is_word(k, "function") {
        k += 1;
        if r.is_sym(k, '*') {
            k += 1;
        }
        if r.ident(k).is_some() {
            k += 1;
        }
    } else if r.ident(k).is_some() && r.is_arrow(k + 1) {
        return arrow_body(r, k + 3, to).map(|(body, block)| Callable {
            is_async,
            params: (k, k + 1),
            ret: None,
            body,
            block,
        });
    }
    if r.is_sym(k, '<') {
        k = r.skip_angle(k);
    }
    if !r.is_sym(k, '(') {
        return None;
    }
    let close = r.skip_balanced(k, '(', ')');
    let params = (k + 1, close.saturating_sub(1).max(k + 1));
    let mut ret = None;
    let mut b = close;
    if r.is_sym(b, ':') {
        let ret_end = r
            .find_top(b + 1, to, |j| {
                r.is_arrow(j) || (r.is_sym(j, '{') && !type_brace(r, j, b + 1))
            })
            .unwrap_or(to);
        ret = Some((b + 1, ret_end));
        b = ret_end;
    }
    if r.is_arrow(b) {
        return arrow_body(r, b + 2, to).map(|(body, block)| Callable {
            is_async,
            params,
            ret,
            body,
            block,
        });
    }
    if r.is_sym(b, '{') {
        let body_end = r.skip_balanced(b, '{', '}').min(to.max(b + 1));
        return Some(Callable {
            is_async,
            params,
            ret,
            body: (b, body_end),
            block: true,
        });
    }
    None
}

/// Whether the `{` at `j`, in a return type that starts at `from`, opens an object type rather
/// than the body: it follows `:`, `|`, `&`, `<`, `,` or the start of the type.
fn type_brace(r: &TsReader<'_>, j: usize, from: usize) -> bool {
    j == from
        || [':', '|', '&', '<', ',', '(']
            .iter()
            .any(|&c| r.is_sym(j - 1, c))
}

/// The body of an arrow function that starts at `k`: a block, or an expression up to `to`.
fn arrow_body(r: &TsReader<'_>, k: usize, to: usize) -> Option<(Range, bool)> {
    if k >= to || k >= r.len() {
        return None;
    }
    if r.is_sym(k, '{') {
        Some(((k, r.skip_balanced(k, '{', '}').min(to.max(k + 1))), true))
    } else {
        // An expression body ends at a comma or bracket that closes around it.
        let end = r
            .find_top(k, to, |j| {
                r.is_sym(j, ',') || r.is_sym(j, ')') || r.is_sym(j, ']') || r.is_sym(j, '}')
            })
            .unwrap_or(to);
        Some(((k, end), false))
    }
}

/// The names of `const|let|var` declarators starting at `k`.
fn variables(r: &TsReader<'_>, k: usize, end: usize, constant: bool) -> Vec<Decl> {
    r.split_commas(k, end, false)
        .into_iter()
        .filter_map(|(from, to)| {
            let assign = r.find_assign(from, to);
            let pattern_end = r
                .find_top(from, assign.unwrap_or(to), |j| r.is_sym(j, ':'))
                .unwrap_or(assign.unwrap_or(to));
            let names = pattern_names(r, from, pattern_end);
            if names.is_empty() {
                return None;
            }
            let ty = (pattern_end < assign.unwrap_or(to) && r.is_sym(pattern_end, ':'))
                .then(|| (pattern_end + 1, assign.unwrap_or(to)));
            let init = assign.map(|a| (a + 1, to));
            Some(Decl::Var {
                constant,
                names,
                ty,
                init,
            })
        })
        .collect()
}

/// The names bound by a pattern: `x`, `{ a, b: c, d = 1, ...e }` or `[a, b]`.
pub fn pattern_names(r: &TsReader<'_>, from: usize, to: usize) -> Vec<Name> {
    if let Some(word) = r
        .ident(from)
        .filter(|_| to == from + 1 || r.is_sym(from + 1, '!'))
    {
        return vec![Name {
            local: word.to_string(),
            prop: None,
        }];
    }
    let object = r.is_sym(from, '{');
    if !(object || r.is_sym(from, '[')) {
        return Vec::new();
    }
    let close = if object {
        r.skip_balanced(from, '{', '}')
    } else {
        r.skip_balanced(from, '[', ']')
    };
    let mut names = Vec::new();
    for (index, (a, b)) in r
        .split_commas(from + 1, close.saturating_sub(1), false)
        .into_iter()
        .enumerate()
    {
        if r.is_sym(a, '.') {
            if let Some(word) = r.ident(a + 3) {
                names.push(Name {
                    local: word.to_string(),
                    prop: None,
                });
            }
            continue;
        }
        let Some(first) = r.ident(a) else { continue };
        let local = if object && r.is_sym(a + 1, ':') {
            match r.ident(a + 2) {
                Some(word) if a + 3 >= b || r.is_sym(a + 3, '=') => word,
                _ => continue,
            }
        } else {
            first
        };
        names.push(Name {
            local: local.to_string(),
            prop: Some(if object {
                first.to_string()
            } else {
                index.to_string()
            }),
        });
    }
    names
}

/// `export * from 'x'`, `export * as ns from 'x'`, `export { a, b as c } from 'x'`, or
/// `export { a, b as c }` (at `k`, after `export`).
fn export_clause(r: &TsReader<'_>, mut k: usize, end: usize) -> Decl {
    if r.is_word(k, "type") {
        k += 1;
    }
    let from = r.find_top(k, end, |j| r.is_word(j, "from"));
    let source = from.and_then(|f| r.string_value(f + 1));
    if r.is_sym(k, '*') {
        let names = r.is_word(k + 1, "as").then(|| {
            vec![(
                r.ident(k + 2).unwrap_or_default().to_string(),
                "*".to_string(),
            )]
        });
        return Decl::ReExport(ReExport {
            source: source.unwrap_or_default(),
            names,
        });
    }
    let close = r.skip_balanced(k, '{', '}');
    let pairs: Vec<(String, String)> = name_list(r, k + 1, close.saturating_sub(1))
        .into_iter()
        .map(|(first, second, _)| (first, second))
        .collect();
    match source {
        // `(exported, imported)`: the list holds `imported as exported`.
        Some(source) => Decl::ReExport(ReExport {
            source,
            names: Some(pairs.into_iter().map(|(a, b)| (b, a)).collect()),
        }),
        None => Decl::ExportNames(pairs),
    }
}

/// The entries of `{ a, b as c, type d }` in `from..to`: `(name, alias, type_only)`, the alias
/// being the name when there is no `as`.
fn name_list(r: &TsReader<'_>, from: usize, to: usize) -> Vec<(String, String, bool)> {
    r.split_commas(from, to, false)
        .into_iter()
        .filter_map(|(a, b)| {
            let type_only = r.is_word(a, "type") && r.ident(a + 1).is_some();
            let a = if type_only { a + 1 } else { a };
            let name = r
                .ident(a)
                .map(str::to_string)
                .or_else(|| r.string_value(a))?;
            let alias = if r.is_word(a + 1, "as") && a + 2 < b {
                r.ident(a + 2).unwrap_or(&name).to_string()
            } else {
                name.clone()
            };
            Some((name, alias, type_only))
        })
        .collect()
}

/// The bindings of an import clause starting at `k` (after `import`).
fn import_clause(r: &TsReader<'_>, mut k: usize, end: usize) -> Vec<Binding> {
    let all_types = r.is_word(k, "type") && !r.is_word(k + 1, "from") && !r.is_sym(k + 1, ',');
    if all_types {
        k += 1;
    }
    let Some(from) = r.find_top(k, end, |j| r.is_word(j, "from")) else {
        return Vec::new(); // `import './style.css'`
    };
    let source = r.string_value(from + 1).unwrap_or_default();
    let mut out = Vec::new();
    let bind = |local: &str, imported: Imported, type_only: bool| Binding {
        local: local.to_string(),
        source: source.clone(),
        imported,
        type_only: type_only || all_types,
    };
    for (a, b) in r.split_commas(k, from, false) {
        if r.is_sym(a, '*') {
            if let Some(local) = r.ident(a + 2) {
                out.push(bind(local, Imported::Namespace, false));
            }
        } else if r.is_sym(a, '{') {
            for (name, alias, type_only) in name_list(r, a + 1, b.saturating_sub(1)) {
                let imported = if name == "default" {
                    Imported::Default
                } else {
                    Imported::Named(name)
                };
                out.push(bind(&alias, imported, type_only));
            }
        } else if let Some(local) = r.ident(a) {
            out.push(bind(local, Imported::Default, false));
        }
    }
    out
}

/// `class Name<T> extends Base implements I, J { members }` with `class` at `k`.
fn class(
    r: &TsReader<'_>,
    k: usize,
    end: usize,
    is_abstract: bool,
    decorators: Vec<String>,
) -> Vec<Decl> {
    let name = r
        .ident(k + 1)
        .filter(|w| *w != "extends" && *w != "implements");
    let mut h = if name.is_some() { k + 2 } else { k + 1 };
    if r.is_sym(h, '<') {
        h = r.skip_angle(h);
    }
    let Some(open) = r.find_top(h, end, |j| r.is_sym(j, '{')) else {
        return Vec::new();
    };
    let ext = r.find_top(h, open, |j| r.is_word(j, "extends"));
    let imp = r.find_top(h, open, |j| r.is_word(j, "implements"));
    let extends = ext.map(|e| (e + 1, imp.unwrap_or(open)));
    let implements = imp.map(|i| (i + 1, open));
    let close = r.skip_balanced(open, '{', '}');
    vec![Decl::Class {
        name: name.unwrap_or("default").to_string(),
        is_abstract,
        extends,
        implements,
        members: members(r, open + 1, close.saturating_sub(1)),
        decorators,
    }]
}

/// `interface Name<T> extends A, B { members }` with `interface` at `k`.
fn interface(r: &TsReader<'_>, k: usize, end: usize) -> Vec<Decl> {
    let Some(name) = r.ident(k + 1) else {
        return Vec::new();
    };
    let mut h = k + 2;
    if r.is_sym(h, '<') {
        h = r.skip_angle(h);
    }
    let Some(open) = r.find_top(h, end, |j| r.is_sym(j, '{')) else {
        return Vec::new();
    };
    let extends = r.is_word(h, "extends").then_some((h + 1, open));
    let close = r.skip_balanced(open, '{', '}');
    vec![Decl::Interface {
        name: name.to_string(),
        extends,
        members: members(r, open + 1, close.saturating_sub(1)),
    }]
}

fn enum_decl(r: &TsReader<'_>, k: usize) -> Vec<Decl> {
    r.ident(k + 1)
        .map(|name| Decl::Enum {
            name: name.to_string(),
        })
        .into_iter()
        .collect()
}

/// The members of a class body or of an object type, in `from..to`.
pub fn members(r: &TsReader<'_>, from: usize, to: usize) -> Vec<Member> {
    let mut out = Vec::new();
    for (start, end) in r.statements(from, to) {
        for (a, b) in r.split_commas(start, end, true) {
            if let Some(member) = member(r, a, b) {
                out.push(member);
            }
        }
    }
    out
}

/// One member in `start..end`.
fn member(r: &TsReader<'_>, start: usize, end: usize) -> Option<Member> {
    let mut m = Member {
        name: String::new(),
        kind: MemberKind::Property {
            ty: None,
            init: None,
        },
        visibility: None,
        is_static: false,
        readonly: false,
        optional: false,
        is_override: false,
        decorators: Vec::new(),
        start,
        end,
    };
    let mut k = start;
    while r.is_sym(k, '@') {
        m.decorators.extend(r.ident(k + 1).map(str::to_string));
        k = skip_decorator(r, k, end);
    }
    let mut accessor = false;
    let mut is_async = false;
    loop {
        let word = r.ident(k).unwrap_or("");
        // A modifier is only one when a name (or `#name`, `[`, `*`) follows it.
        let modifier_follows = r.ident(k + 1).is_some()
            || r.is_sym(k + 1, '#')
            || r.is_sym(k + 1, '[')
            || r.is_sym(k + 1, '*');
        if !modifier_follows {
            break;
        }
        match word {
            "public" => m.visibility = Some(Visibility::Public),
            "private" => m.visibility = Some(Visibility::Private),
            "protected" => m.visibility = Some(Visibility::Protected),
            "static" => m.is_static = true,
            "readonly" => m.readonly = true,
            "override" => m.is_override = true,
            "async" => is_async = true,
            "get" | "set" => accessor = true,
            "abstract" | "declare" | "accessor" => {}
            _ => break,
        }
        k += 1;
    }
    if r.is_sym(k, '*') {
        k += 1;
    }
    if r.is_sym(k, '#') {
        m.visibility = Some(Visibility::Private);
        k += 1;
    }
    if r.is_sym(k, '(') || r.is_sym(k, '<') {
        // A call signature: `(e: 'saved'): void`.
        let func = callable(r, k, end).or_else(|| signature(r, k, end))?;
        m.kind = MemberKind::Method {
            func,
            has_body: false,
            accessor: false,
        };
        return Some(m);
    }
    m.name = match r.ident(k) {
        Some(word) => word.to_string(),
        None => r.string_value(k)?,
    };
    k += 1;
    if r.is_sym(k, '?') || r.is_sym(k, '!') {
        m.optional = r.is_sym(k, '?');
        k += 1;
    }
    if r.is_sym(k, '(') || r.is_sym(k, '<') {
        let with_body = callable(r, k, end).filter(|f| f.block);
        let func = with_body.or_else(|| signature(r, k, end))?;
        m.kind = if m.name == "constructor" {
            MemberKind::Constructor(Callable { is_async, ..func })
        } else {
            MemberKind::Method {
                func: Callable { is_async, ..func },
                has_body: with_body.is_some(),
                accessor,
            }
        };
        return Some(m);
    }
    let assign = r.find_assign(k, end);
    let ty = r.is_sym(k, ':').then(|| (k + 1, assign.unwrap_or(end)));
    let init = assign.map(|a| (a + 1, end));
    if let Some(func) = init.and_then(|(a, b)| callable(r, a, b)) {
        m.kind = MemberKind::Method {
            func,
            has_body: true,
            accessor: false,
        };
    } else {
        m.kind = MemberKind::Property { ty, init };
    }
    Some(m)
}

/// A signature without a body: `<T>(params): Ret`.
fn signature(r: &TsReader<'_>, mut k: usize, end: usize) -> Option<Callable> {
    if r.is_sym(k, '<') {
        k = r.skip_angle(k);
    }
    if !r.is_sym(k, '(') {
        return None;
    }
    let close = r.skip_balanced(k, '(', ')');
    let ret = r.is_sym(close, ':').then(|| (close + 1, end));
    Some(Callable {
        is_async: false,
        params: (k + 1, close.saturating_sub(1).max(k + 1)),
        ret,
        body: (close, close),
        block: false,
    })
}

/// `callee<T>(args)` at `from`, where the callee is `name` or `a.b.c`: the callee's names, the
/// type arguments, the arguments (inside the parentheses), and the index after the call.
pub fn call_parts<'a>(
    r: &TsReader<'a>,
    from: usize,
    to: usize,
) -> Option<(Vec<&'a str>, Option<Range>, Range, usize)> {
    let mut k = from;
    let mut names = vec![r.ident(k)?];
    k += 1;
    while r.is_sym(k, '.') && k + 1 < to {
        names.push(r.ident(k + 1)?);
        k += 2;
    }
    let mut type_args = None;
    if r.is_sym(k, '<') {
        let close = r.skip_angle(k);
        type_args = Some((k + 1, close.saturating_sub(1)));
        k = close;
    }
    if !r.is_sym(k, '(') || k >= to {
        return None;
    }
    let close = r.skip_balanced(k, '(', ')');
    Some((
        names,
        type_args,
        (k + 1, close.saturating_sub(1).max(k + 1)),
        close,
    ))
}

/// The entries of the object literal whose `{` is at `open`.
pub fn object_entries(r: &TsReader<'_>, open: usize) -> Vec<Entry> {
    if !r.is_sym(open, '{') {
        return Vec::new();
    }
    let close = r.skip_balanced(open, '{', '}');
    let mut out = Vec::new();
    for (a, b) in r.split_commas(open + 1, close.saturating_sub(1), false) {
        if r.is_sym(a, '.') {
            continue; // `...spread`
        }
        let mut k = a;
        let mut prefix = false;
        while matches!(r.ident(k), Some("async" | "get" | "set"))
            && (r.ident(k + 1).is_some() || r.is_literal(k + 1))
        {
            k += 1;
            prefix = true;
        }
        let key = match r.toks.get(k).map(|t| t.token) {
            Some(Token::Ident(word)) => word.to_string(),
            Some(Token::Literal) => r.string_value(k).unwrap_or_else(|| r.raw(k).to_string()),
            _ => continue,
        };
        let method = (r.is_sym(k + 1, '(') || r.is_sym(k + 1, '<'))
            .then(|| callable(r, k + 1, b))
            .flatten()
            .map(|f| Callable {
                is_async: f.is_async || (prefix && r.is_word(a, "async")),
                ..f
            });
        let value = (method.is_none() && r.is_sym(k + 1, ':')).then_some((k + 2, b));
        out.push(Entry {
            key,
            value,
            method,
            start: a,
            end: b,
        });
    }
    out
}

/// The entries of the last `return { ... }` among the top-level statements of the block body
/// `body` (braces included), as `(key, local name)`: the names a composable or a store hands
/// out, and the local function or variable behind each.
pub fn returned_names(r: &TsReader<'_>, body: Range) -> Vec<(String, String)> {
    let inner = (body.0 + 1, body.1.saturating_sub(1));
    let Some((start, _)) = r
        .statements(inner.0, inner.1)
        .into_iter()
        .rev()
        .find(|&(s, _)| r.is_word(s, "return") && r.is_sym(s + 1, '{'))
    else {
        return Vec::new();
    };
    object_entries(r, start + 1)
        .into_iter()
        .map(|entry| {
            let local = entry
                .value
                .and_then(|(a, b)| (b == a + 1).then(|| r.ident(a)).flatten())
                .unwrap_or(&entry.key)
                .to_string();
            (entry.key, local)
        })
        .collect()
}
