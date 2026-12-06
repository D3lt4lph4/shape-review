//! Reads the body of a TypeScript function: what it calls, what it creates, which project names
//! it mentions, the HTTP request it sends, and how complex it is.
//!
//! Calls are found from the syntax, as for Java and Rust. A name stands for something the reader
//! already knows (a [`Sym`]): an imported function, a store or a composable and what it hands
//! out, a component held in a template ref, an HTTP client. See `docs/graph-format.md` for what
//! is seen and what is missed.

use super::reader::TsReader;
use super::script::{self, call_parts, Callable, Decl, Range, Stmt};
use super::{complexity_tokens, TS_KEYWORDS};
use crate::extract::contract::BodyFacts;
use crate::extract::syntax::complexity;
use crate::extract::syntax::cursor::TokenCursor;
use crate::extract::syntax::token::Spanned;
use crate::extract::syntax::util::add_once;
use crate::model::Http;
use std::collections::{BTreeMap, HashMap, HashSet};

/// What a name stands for in a body.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sym {
    /// The class it belongs to, as a full name (`frontend.stores.actions`); empty for an HTTP
    /// client from a library.
    pub class: String,
    /// The member of that class it is (an imported function), or `None` when it is the class
    /// itself (a store instance, a component, a class name, a namespace import).
    pub member: Option<String>,
    /// For a function: calling it gives back the class itself (a store definition `useXStore`).
    pub makes_class: bool,
    /// For a function that returns `{ a, b: c }` (a composable), or a value holding that object:
    /// the names it hands out and the local names behind them.
    pub returns: Option<Vec<(String, String)>>,
    /// For a namespace import: the path of the file, to look its members up.
    pub module: Option<String>,
    /// An HTTP client (`axios`, an `axios.create(...)` instance), with its base URL.
    pub http: Option<String>,
    /// For a function: it sends a request to the path given as its first argument.
    pub wrapper: Option<Wrapper>,
}

impl Sym {
    /// The name of a member as handed out, turned into the local name behind it.
    fn handed_out(&self, name: &str) -> String {
        self.returns
            .as_ref()
            .and_then(|list| list.iter().find(|(key, _)| key == name))
            .map_or_else(|| name.to_string(), |(_, local)| local.clone())
    }
}

/// A function that sends a request to the path given as its first parameter
/// (`request(path, options)`): the part of the URL before that path, and the verb when the
/// function fixes it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wrapper {
    pub prefix: String,
    pub verb: Option<String>,
}

/// What a body needs to know about its surroundings.
pub struct Ctx<'c> {
    /// The names visible in the body.
    pub names: &'c HashMap<String, Sym>,
    /// The methods of the body's own class (calls to them are `callsSelf`).
    pub own: &'c HashSet<String>,
    /// The full name of the body's own class.
    pub class: &'c str,
    /// Top-level string constants of the file.
    pub strings: &'c BTreeMap<String, String>,
    /// The file's own request wrappers, by name.
    pub wrappers: &'c BTreeMap<String, Wrapper>,
    /// Looks up a member of a namespace import: `(module path, name)` to the symbol.
    pub module_member: &'c dyn Fn(&str, &str) -> Option<Sym>,
}

/// The tokens of the source covered by `ranges`, in order: the body of one method, which can
/// be spread over several statements (the `setup` of a component).
pub fn gather<'a>(r: &TsReader<'a>, ranges: &[Range]) -> Vec<Spanned<'a>> {
    ranges
        .iter()
        .flat_map(|&(from, to)| r.toks[from.min(r.len())..to.min(r.len())].iter().copied())
        .collect()
}

/// Reads a body made of `toks` (from the source `src`), whose parameters are `params`.
pub fn scan(src: &str, toks: &[Spanned<'_>], params: &[String], ctx: &Ctx<'_>) -> BodyFacts {
    let r = TsReader::new(src, toks);
    let (counted, at) = complexity_tokens(&r);
    let measured = complexity::measure(&counted, &TS_KEYWORDS);
    let in_loop: Vec<bool> = at
        .iter()
        .map(|&k| measured.in_loop.get(k).copied().unwrap_or(false))
        .collect();
    let mut names = ctx.names.clone();
    for p in params {
        names.remove(p);
    }
    add_locals(&r, &mut names, ctx.strings);
    let mut walk = TsBodyScan {
        r: &r,
        ctx,
        names: &names,
        in_loop: &in_loop,
        facts: BodyFacts {
            complexity: measured.measure,
            ..BodyFacts::default()
        },
    };
    walk.run();
    walk.facts
}

/// Adds the local variables of the body that stand for something known: `const store =
/// useXStore()`, `const { load } = useThing()`, `const card = ref<InstanceType<typeof Card>>()`,
/// `const http = axios.create({ baseURL })`.
pub fn add_locals(
    r: &TsReader<'_>,
    names: &mut HashMap<String, Sym>,
    strings: &BTreeMap<String, String>,
) {
    let mut k = 0;
    while k < r.len() {
        if matches!(r.ident(k), Some("const" | "let" | "var")) && !r.after_dot(k) {
            let end = r.statements(k, r.len()).first().map_or(r.len(), |s| s.1);
            for decl in script::read(r, &[], k, end) {
                if let Decl::Var {
                    names: bound,
                    init: Some(init),
                    ty,
                    ..
                } = decl.decl
                {
                    bind(r, names, &bound, init, ty, strings);
                }
            }
            k = end.max(k + 1);
            continue;
        }
        k += 1;
    }
}

/// What the variables `bound` stand for, from their initialiser `init` (and type `ty`).
pub fn bind(
    r: &TsReader<'_>,
    names: &mut HashMap<String, Sym>,
    bound: &[script::Name],
    init: Range,
    ty: Option<Range>,
    strings: &BTreeMap<String, String>,
) {
    let Some(value) = value_sym(r, names, init, ty, strings) else {
        return;
    };
    for name in bound {
        let sym = match &name.prop {
            // `const { load } = useThing()`: a member of what the call gives back.
            Some(prop) if value.member.is_none() => Sym {
                class: value.class.clone(),
                member: Some(value.handed_out(prop)),
                ..Sym::default()
            },
            Some(_) => continue,
            None => value.clone(),
        };
        names.insert(name.local.clone(), sym);
    }
}

/// What the value of an initialiser stands for, if anything known.
fn value_sym(
    r: &TsReader<'_>,
    names: &HashMap<String, Sym>,
    (from, to): Range,
    ty: Option<Range>,
    strings: &BTreeMap<String, String>,
) -> Option<Sym> {
    let mut k = from;
    if r.is_word(k, "await") {
        k += 1;
    }
    // A template ref to a component: `ref<InstanceType<typeof Card> | null>(null)`.
    let typeof_class = |range: Range| {
        (range.0..range.1)
            .filter(|&j| r.is_word(j, "typeof"))
            .filter_map(|j| r.ident(j + 1))
            .filter_map(|w| names.get(w))
            .find(|s| s.member.is_none() && s.http.is_none())
            .cloned()
    };
    if let Some(found) = ty.and_then(typeof_class) {
        return Some(found);
    }
    let (callee, type_args, args, _) = call_parts(r, k, to)?;
    if matches!(callee.as_slice(), ["ref" | "shallowRef" | "useTemplateRef"]) {
        return type_args.and_then(typeof_class);
    }
    if callee.len() == 2 && callee[1] == "create" {
        let base = names.get(callee[0]).and_then(|s| s.http.clone())?;
        return Some(Sym {
            http: Some(base + &object_string(r, args.0, "baseURL", strings).unwrap_or_default()),
            ..Sym::default()
        });
    }
    if callee.len() != 1 {
        // `store` from `const { a } = store` is handled by the caller; `x.y()` gives nothing.
        return None;
    }
    if callee[0] == "storeToRefs" {
        return None;
    }
    let sym = names.get(callee[0])?;
    sym.member.as_ref()?;
    if sym.makes_class {
        return Some(Sym {
            class: sym.class.clone(),
            returns: sym.returns.clone(),
            ..Sym::default()
        });
    }
    // A composable: what it gives back is an object of its class's members.
    sym.returns.as_ref().map(|returns| Sym {
        class: sym.class.clone(),
        returns: Some(returns.clone()),
        ..Sym::default()
    })
}

/// The walk over a body's tokens.
struct TsBodyScan<'w, 'r> {
    r: &'w TsReader<'r>,
    ctx: &'w Ctx<'w>,
    names: &'w HashMap<String, Sym>,
    in_loop: &'w [bool],
    facts: BodyFacts,
}

impl TsBodyScan<'_, '_> {
    fn run(&mut self) {
        let r = self.r;
        let mut k = 0;
        while k < r.len() {
            let Some(word) = r.ident(k) else {
                k += 1;
                continue;
            };
            if r.after_dot(k) || r.is_sym(k + 1, ':') && !r.is_sym(k + 2, ':') && self.is_key(k) {
                k += 1;
                continue;
            }
            let looping = self.in_loop.get(k).copied().unwrap_or(false);
            if word == "new" {
                if let Some(sym) = r.ident(k + 1).and_then(|w| self.names.get(w)) {
                    if sym.member.is_none() && !sym.class.is_empty() {
                        add_once(&mut self.facts.creates, &sym.class);
                    }
                }
                k += 2;
                continue;
            }
            if word == "this" && r.is_sym(k + 1, '.') {
                if let Some(name) = r.ident(k + 2).filter(|_| r.is_sym(k + 3, '(')) {
                    if self.ctx.own.contains(name) {
                        self.own(name, looping);
                    }
                }
                k += 3;
                continue;
            }
            k = self.name(k, word, looping);
        }
    }

    /// Whether the name at `k` is a key in an object literal (`{ key: value }`), not a value.
    fn is_key(&self, k: usize) -> bool {
        k > 0 && (self.r.is_sym(k - 1, '{') || self.r.is_sym(k - 1, ','))
    }

    /// A name used in the body, at `k`; returns the index to go on from.
    fn name(&mut self, k: usize, word: &str, looping: bool) -> usize {
        let r = self.r;
        let called = r.is_sym(k + 1, '(') || (r.is_sym(k + 1, '<') && r.is_type_args(k + 1));
        if word == "fetch" && called {
            self.request(k, None, "", None);
            return k + 1;
        }
        if called && self.ctx.own.contains(word) {
            self.own(word, looping);
            if let Some(wrapper) = self.ctx.wrappers.get(word) {
                self.request(k, None, &wrapper.prefix.clone(), wrapper.verb.clone());
            }
            return k + 1;
        }
        let Some(sym) = self.names.get(word) else {
            return k + 1;
        };
        if called {
            if let Some(wrapper) = &sym.wrapper {
                self.request(k, None, &wrapper.prefix.clone(), wrapper.verb.clone());
            }
        }
        if let Some(base) = &sym.http {
            self.http_client(k, base.clone());
            return k + 1;
        }
        // `name.member(...)`, also through a template ref's `.value` and `?.`.
        let mut m = k + 1;
        if r.is_sym(m, '!') {
            m += 1;
        }
        if r.is_sym(m, '.') && r.is_word(m + 1, "value") {
            m += 2;
        }
        if r.is_sym(m, '?') {
            m += 1;
        }
        let member_call = r.is_sym(m, '.') && r.ident(m + 1).is_some() && r.is_sym(m + 2, '(');
        match (&sym.member, member_call, called) {
            (None, true, _) => {
                let method = r.ident(m + 1).unwrap_or_default();
                if let Some(path) = &sym.module {
                    if let Some(inner) = (self.ctx.module_member)(path, method) {
                        self.call_sym(&inner, method, looping);
                        if let Some(wrapper) = &inner.wrapper {
                            self.request(
                                m + 1,
                                None,
                                &wrapper.prefix.clone(),
                                wrapper.verb.clone(),
                            );
                        }
                        return m + 2;
                    }
                }
                self.call(&sym.class.clone(), &sym.handed_out(method), looping);
                m + 2
            }
            // Calling a store definition (`useXStore()`) only fetches the store.
            (Some(member), _, true) if !sym.makes_class => {
                let (class, member) = (sym.class.clone(), member.clone());
                self.call(&class, &member, looping);
                k + 1
            }
            _ => {
                if !sym.class.is_empty() {
                    add_once(&mut self.facts.loose, &sym.class);
                }
                k + 1
            }
        }
    }

    /// A call to a known symbol: on its class, the member it is or `method`.
    fn call_sym(&mut self, sym: &Sym, method: &str, looping: bool) {
        let name = sym.member.clone().unwrap_or_else(|| method.to_string());
        self.call(&sym.class.clone(), &name, looping);
    }

    fn call(&mut self, class: &str, method: &str, looping: bool) {
        if class.is_empty() {
            return;
        }
        if class == self.ctx.class {
            self.own(method, looping);
            return;
        }
        match self
            .facts
            .calls
            .iter_mut()
            .find(|(c, m, _)| c == class && m == method)
        {
            Some(found) => found.2 |= looping,
            None => self
                .facts
                .calls
                .push((class.to_string(), method.to_string(), looping)),
        }
    }

    fn own(&mut self, name: &str, looping: bool) {
        match self.facts.own.iter_mut().find(|(n, _)| n == name) {
            Some(found) => found.1 |= looping,
            None => self.facts.own.push((name.to_string(), looping)),
        }
    }

    /// A call on an HTTP client at `k`: `http.get(url)`, `axios.post(url, body)`,
    /// `axios({ method, url })`, `axios.request({ ... })`.
    fn http_client(&mut self, k: usize, base: String) {
        let r = self.r;
        if r.is_sym(k + 1, '.') {
            if let Some(method) = r.ident(k + 2).filter(|_| r.is_sym(k + 3, '(')) {
                let verb = method.to_ascii_uppercase();
                if ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"]
                    .contains(&verb.as_str())
                {
                    self.request(k + 2, None, &base, Some(verb));
                } else if method == "request" {
                    self.request(k + 2, Some(()), &base, None);
                }
            }
        } else if r.is_sym(k + 1, '(') {
            let config = r.is_sym(k + 2, '{');
            self.request(k, config.then_some(()), &base, None);
        }
    }

    /// Records the request sent by the call at `k` (`name(args)`), unless one is recorded
    /// already. With `config`, the only argument is an object with `url` and `method`.
    fn request(&mut self, k: usize, config: Option<()>, prefix: &str, verb: Option<String>) {
        if self.facts.request.is_some() {
            return;
        }
        let r = self.r;
        let Some((_, _, args, _)) = call_parts(r, k, r.len()) else {
            return;
        };
        let parts = r.split_commas(args.0, args.1, false);
        let (url, options) = if config.is_some() {
            (None, parts.first().copied())
        } else {
            (parts.first().copied(), parts.get(1).copied())
        };
        let path = match url {
            Some(range) => path_of(r, range, self.ctx.strings),
            None => options
                .filter(|o| r.is_sym(o.0, '{'))
                .and_then(|o| object_string(r, o.0, "url", self.ctx.strings)),
        };
        let Some(path) = path else { return };
        let verb = verb
            .or_else(|| {
                options
                    .filter(|o| r.is_sym(o.0, '{'))
                    .and_then(|o| object_string(r, o.0, "method", self.ctx.strings))
            })
            .map_or_else(|| "GET".to_string(), |v| v.to_ascii_uppercase());
        self.facts.request = Some(Http {
            verb,
            path: join_url(prefix, &path),
        });
    }
}

/// Joins a base URL and a path with a single slash between them.
fn join_url(prefix: &str, path: &str) -> String {
    if prefix.is_empty() {
        return path.to_string();
    }
    if path.is_empty() {
        return prefix.to_string();
    }
    format!(
        "{}/{}",
        prefix.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

/// The string value of the entry `key` of the object literal at `open`, if it is a literal or a
/// known string constant.
fn object_string(
    r: &TsReader<'_>,
    open: usize,
    key: &str,
    strings: &BTreeMap<String, String>,
) -> Option<String> {
    script::object_entries(r, open)
        .into_iter()
        .find(|e| e.key == key)
        .and_then(|e| e.value)
        .and_then(|range| path_of(r, range, strings))
}

/// The path a URL expression stands for: a string, a template literal (each `${x}` right after a
/// `/` is a path variable `{x}`, a known string constant is put in, and anything else ends the
/// path), a known string constant, `a + b` of such parts, or a local constant holding one. The
/// query string is left out.
pub fn path_of(
    r: &TsReader<'_>,
    (from, to): Range,
    strings: &BTreeMap<String, String>,
) -> Option<String> {
    let mut out = String::new();
    for (a, b) in split_plus(r, from, to) {
        if let Some(text) = r.string_value(a).filter(|_| b == a + 1) {
            out.push_str(&text);
        } else if let Some(text) = r.template_text(a).filter(|_| b == a + 1) {
            let (part, complete) = template_path(text, strings);
            out.push_str(&part);
            if !complete {
                break;
            }
        } else if let Some(word) = r.ident(a).filter(|_| b == a + 1) {
            if let Some(value) = strings.get(word) {
                out.push_str(value);
            } else if out.ends_with('/') {
                out.push_str(&format!("{{{word}}}"));
            } else if out.is_empty() {
                out = local_value(r, a, word, strings)?;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    let out = out.split(['?', '#']).next().unwrap_or("").to_string();
    (!out.is_empty()).then_some(out)
}

/// Splits `from..to` at the `+` signs outside brackets.
fn split_plus(r: &TsReader<'_>, from: usize, to: usize) -> Vec<Range> {
    let mut parts = Vec::new();
    let mut start = from;
    let mut k = from;
    while k < to {
        if r.is_sym(k, '+') {
            parts.push((start, k));
            start = k + 1;
            k += 1;
        } else {
            k = r.skip_any(k).min(to);
        }
    }
    parts.push((start, to));
    parts
}

/// The path in the value of the local `const word = ...` declared before `at`: its first string
/// or template literal (`const path = query ? `/a?${query}` : '/a'` gives `/a`).
fn local_value(
    r: &TsReader<'_>,
    at: usize,
    word: &str,
    strings: &BTreeMap<String, String>,
) -> Option<String> {
    let decl = (0..at).rev().find(|&j| {
        r.is_word(j + 1, word)
            && matches!(r.ident(j), Some("const" | "let" | "var"))
            && r.is_sym(j + 2, '=')
    })?;
    let end = r.statements(decl, r.len()).first().map_or(r.len(), |s| s.1);
    (decl + 3..end)
        .find(|&j| r.is_literal(j) && (r.string_value(j).is_some() || r.template_text(j).is_some()))
        .and_then(|j| path_of(r, (j, j + 1), strings))
}

/// The path in the text of a template literal, and whether it went to the end (`false` when an
/// unknown `${}` that is not a path variable cut it short).
fn template_path(text: &str, strings: &BTreeMap<String, String>) -> (String, bool) {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let close = matching_brace(after);
        let expr = after[..close].trim();
        if let Some(value) = strings.get(expr) {
            out.push_str(value);
        } else if out.ends_with('/') {
            let name = expr
                .rsplit(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
                .find(|w| !w.is_empty())
                .unwrap_or("param");
            out.push_str(&format!("{{{name}}}"));
        } else {
            return (out, false);
        }
        rest = after.get(close + 1..).unwrap_or("");
    }
    out.push_str(rest);
    (out, true)
}

/// The index of the `}` that closes a `${` part whose text starts `text`.
fn matching_brace(text: &str) -> usize {
    let mut depth = 0usize;
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => return at,
            '}' => depth -= 1,
            _ => {}
        }
    }
    text.len()
}

/// A path with its variables turned into `{}` and no trailing slash, for matching a request with
/// an endpoint: `/api/actions/{id}` and `/api/actions/:actionId/` both give `/api/actions/{}`.
pub fn path_shape(path: &str) -> String {
    let parts: Vec<String> = path
        .split('/')
        .filter(|p| !p.is_empty())
        .map(|p| {
            if p.starts_with('{') || p.starts_with(':') {
                "{}".to_string()
            } else {
                p.to_ascii_lowercase()
            }
        })
        .collect();
    format!("/{}", parts.join("/"))
}

/// The functions of a file that send a request to a path taken from their first parameter, with
/// the part of the URL put before it.
pub fn find_wrappers(
    r: &TsReader<'_>,
    stmts: &[Stmt],
    strings: &BTreeMap<String, String>,
) -> BTreeMap<String, Wrapper> {
    let mut out = BTreeMap::new();
    for stmt in stmts {
        let (name, func) = match &stmt.decl {
            Decl::Function { name, func } => (name.clone(), *func),
            Decl::Var {
                names,
                init: Some((a, b)),
                ..
            } if names.len() == 1 => match script::callable(r, *a, *b) {
                Some(func) => (names[0].local.clone(), func),
                None => continue,
            },
            _ => continue,
        };
        if let Some(wrapper) = wrapper_of(r, &func, strings) {
            out.insert(name, wrapper);
        }
    }
    out
}

/// Whether `func` sends a request whose URL is built from its first parameter, and how.
fn wrapper_of(
    r: &TsReader<'_>,
    func: &Callable,
    strings: &BTreeMap<String, String>,
) -> Option<Wrapper> {
    let param = r.ident(func.params.0)?;
    let (from, to) = func.body;
    let call =
        (from..to).find(|&k| r.is_word(k, "fetch") && r.is_sym(k + 1, '(') && !r.after_dot(k))?;
    let (_, _, args, _) = call_parts(r, call, to)?;
    let url = r.split_commas(args.0, args.1, false).first().copied()?;
    // The URL is the parameter, or a local built from it (`const url = `${BASE}${path}``).
    let mut text_range = url;
    if url.1 == url.0 + 1 {
        if let Some(word) = r.ident(url.0).filter(|w| *w != param) {
            let decl = (from..call).find(|&j| {
                r.is_word(j + 1, word)
                    && r.is_sym(j + 2, '=')
                    && matches!(r.ident(j), Some("const" | "let"))
            })?;
            let end = r.statements(decl, to).first().map_or(to, |s| s.1);
            text_range = (decl + 3, end);
        }
    }
    let uses_param = (text_range.0..text_range.1).any(|j| r.is_word(j, param))
        || (text_range.0..text_range.1)
            .filter_map(|j| r.template_text(j))
            .any(|t| t.contains(&format!("${{{param}}}")));
    if !uses_param {
        return None;
    }
    let prefix = (text_range.0..text_range.1)
        .find_map(|j| r.template_text(j))
        .map(|t| {
            let cut = t.find(&format!("${{{param}}}")).unwrap_or(t.len());
            template_path(&t[..cut], strings).0
        })
        .or_else(|| {
            // `BASE + path`
            let first = r.ident(text_range.0)?;
            strings.get(first).cloned()
        })
        .unwrap_or_default();
    Some(Wrapper { prefix, verb: None })
}

/// The base URL of an HTTP client made in `from..to`: `axios.create({ baseURL: '/api' })`,
/// `ky.create({ prefixUrl })` or `ky.extend(...)`, `ofetch.create({ baseURL })`.
pub fn client_definition(
    r: &TsReader<'_>,
    from: usize,
    to: usize,
    strings: &BTreeMap<String, String>,
) -> Option<String> {
    let (callee, _, args, _) = call_parts(r, from, to)?;
    let [client, make] = callee.as_slice() else {
        return None;
    };
    if !matches!(*client, "axios" | "ky" | "ofetch") || !matches!(*make, "create" | "extend") {
        return None;
    }
    if !r.is_sym(args.0, '{') {
        return Some(String::new());
    }
    Some(
        object_string(r, args.0, "baseURL", strings)
            .or_else(|| object_string(r, args.0, "prefixUrl", strings))
            .unwrap_or_default(),
    )
}

/// Whether `from..to` is a Pinia store definition, `defineStore('id', () => { ... })` or
/// `defineStore('id', { state, getters, actions })` (or `defineStore({ id, ... })`), and the
/// names it hands out: what the setup function returns, or the keys of the state, getters and
/// actions.
pub fn store_definition(r: &TsReader<'_>, from: usize, to: usize) -> Option<Vec<(String, String)>> {
    let (callee, _, args, _) = call_parts(r, from, to)?;
    if callee != ["defineStore"] {
        return None;
    }
    let parts = r.split_commas(args.0, args.1, false);
    let definition = parts.iter().copied().find(|(a, _)| !r.is_literal(*a))?;
    if let Some(func) = script::callable(r, definition.0, definition.1).filter(|f| f.block) {
        return Some(script::returned_names(r, func.body));
    }
    let mut names = Vec::new();
    for entry in script::object_entries(r, definition.0) {
        if !matches!(entry.key.as_str(), "state" | "getters" | "actions") {
            continue;
        }
        let inner = store_section(r, &entry);
        names.extend(inner.into_iter().map(|e| (e.key.clone(), e.key)));
    }
    Some(names)
}

/// The entries of one section of an options store: `state: () => ({ ... })`, `getters: { }`,
/// `actions: { }`.
pub fn store_section(r: &TsReader<'_>, entry: &script::Entry) -> Vec<script::Entry> {
    let open = match (entry.method, entry.value) {
        (Some(func), _) => object_in(r, func.body),
        (None, Some((a, b))) => match script::callable(r, a, b) {
            Some(func) => object_in(r, func.body),
            None => r.is_sym(a, '{').then_some(a),
        },
        _ => None,
    };
    open.map(|o| script::object_entries(r, o))
        .unwrap_or_default()
}

/// The `{` of the object a function body gives back: `({ ... })`, or `{ return { ... } }`.
fn object_in(r: &TsReader<'_>, (from, to): Range) -> Option<usize> {
    if r.is_sym(from, '(') && r.is_sym(from + 1, '{') {
        return Some(from + 1);
    }
    if r.is_sym(from, '{') && !r.is_word(from + 1, "return") {
        let last_return = (from..to)
            .rev()
            .find(|&k| r.is_word(k, "return") && r.is_sym(k + 1, '{'));
        return last_return
            .map(|k| k + 1)
            .or_else(|| (r.ident(from + 1).is_some() && r.is_sym(from + 2, ':')).then_some(from));
    }
    (from..to)
        .find(|&k| r.is_word(k, "return") && r.is_sym(k + 1, '{'))
        .map(|k| k + 1)
}
