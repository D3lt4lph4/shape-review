//! Builds the declarations of one TypeScript file or Vue component.
//!
//! The work goes in passes, as for Rust:
//! 1. read the statements of the script and resolve its imports to symbols;
//! 2. plan the class of the file (component, store, composable or module) with its fields and
//!    methods, and a class for each class, interface, object type alias and enum of a `.ts`
//!    file;
//! 3. read the template of a component: the components it shows, the handlers of its events;
//! 4. read every method body, now that all methods of each class are known.

use super::body::{self, Ctx, Sym};
use super::exports::{self, Resolver, Target};
use super::reader::TsReader;
use super::script::{self, Callable, Decl, Entry, Imported, Range, Stmt};
use super::{doc_summary, lexer, placement, router, FrontEndPlace};
use crate::extract::contract::BodyFacts;
use crate::extract::contract::{
    CallRef, Language, MethodDecl, ParsedFile, Project, Route, TypeDecl, TypeRef,
};
use crate::extract::syntax::cursor::TokenCursor;
use crate::extract::syntax::util::add_once;
pub(super) use crate::extract::syntax::util::digest;
use crate::model::{
    ClassType, Field, FieldKind, MethodKind, Relation, Trigger, TriggerKind, Visibility,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Libraries whose default (or named) import is an HTTP client.
const HTTP_CLIENTS: &[&str] = &["axios", "ky", "ofetch", "redaxios", "wretch", "ohmyfetch"];

/// Vue's lifecycle hooks in the Composition API, and their Options API names.
pub(super) const HOOKS: &[&str] = &[
    "onMounted",
    "onBeforeMount",
    "onUnmounted",
    "onBeforeUnmount",
    "onUpdated",
    "onBeforeUpdate",
    "onActivated",
    "onDeactivated",
    "onErrorCaptured",
    "onServerPrefetch",
];
pub(super) const OPTION_HOOKS: &[&str] = &[
    "beforeCreate",
    "created",
    "beforeMount",
    "mounted",
    "beforeUpdate",
    "updated",
    "activated",
    "deactivated",
    "beforeUnmount",
    "unmounted",
    "beforeDestroy",
    "destroyed",
    "errorCaptured",
];

/// Calls whose value is reactive state.
const STATE_MAKERS: &[&str] = &[
    "ref",
    "shallowRef",
    "reactive",
    "shallowReactive",
    "computed",
    "readonly",
    "toRef",
    "toRefs",
    "customRef",
    "useTemplateRef",
    "storeToRefs",
    "inject",
];

/// A method waiting for its body to be read.
pub(super) struct Plan {
    /// 0 for the file's class, else 1 + the index in `types`.
    pub(super) owner: usize,
    pub(super) method: usize,
    /// The token ranges of its body.
    pub(super) tokens: Vec<Range>,
    pub(super) params: Vec<String>,
    /// Methods of the own class it starts without calling them (the hooks a `setup` registers).
    pub(super) extra_own: Vec<String>,
    /// The names visible in its body, when they differ from the file's (inside a store or a
    /// composable).
    pub(super) names: Option<HashMap<String, Sym>>,
    /// Code written outside the script (a handler in the template), read in place of `tokens`.
    pub(super) inline: Option<String>,
}

/// The state of the build of one file.
pub(super) struct File<'r> {
    pub(super) r: &'r TsReader<'r>,
    pub(super) docs: &'r [(usize, usize)],
    pub(super) path: &'r str,
    pub(super) place: FrontEndPlace,
    pub(super) resolver: Resolver<'r>,
    pub(super) own: Option<&'r exports::FileExports>,
    pub(super) strings: BTreeMap<String, String>,
    pub(super) names: HashMap<String, Sym>,
    pub(super) node: TypeDecl,
    /// The file's class has items of its own (otherwise a `.ts` file makes no class for it).
    pub(super) node_used: bool,
    pub(super) node_texts: Vec<String>,
    pub(super) types: Vec<TypeDecl>,
    pub(super) plans: Vec<Plan>,
    pub(super) routes: Vec<Route>,
}

/// Reads one TypeScript file or Vue component at `path`.
pub(super) fn parse(
    path: &str,
    source: &str,
    project: &Project,
    all_exports: &BTreeMap<String, exports::FileExports>,
) -> ParsedFile {
    let code = exports::script_text(path, source);
    let lexed = lexer::lex(&code);
    let r = TsReader::new(&code, &lexed.tokens);
    let place = placement(path);
    let mut file = File {
        r: &r,
        docs: &lexed.docs,
        path,
        node: TypeDecl {
            name: place.name.clone(),
            kind: ClassType::Module,
            ..TypeDecl::default()
        },
        place,
        resolver: Resolver {
            project,
            exports: all_exports,
        },
        own: all_exports.get(path),
        strings: all_exports
            .get(path)
            .map(|e| e.strings.clone())
            .unwrap_or_default(),
        names: HashMap::new(),
        node_used: false,
        node_texts: Vec::new(),
        types: Vec::new(),
        plans: Vec::new(),
        routes: Vec::new(),
    };
    let stmts = script::read(&r, &lexed.docs, 0, r.len());
    file.imports(&stmts);
    if path.ends_with(".vue") {
        file.component(source, &stmts);
    } else {
        file.module(&stmts);
    }
    file.scan();
    file.finish(source)
}

/// Whether a type alias's value makes a class: an object type (`{ a: string }`), or a union of
/// string literals (`'a' | 'b'`, an enum).
pub(super) fn alias_is_class(r: &TsReader<'_>, (from, to): Range) -> bool {
    alias_object(r, (from, to)).is_some() || alias_is_enum(r, (from, to))
}

pub(super) fn alias_object(r: &TsReader<'_>, (from, _): Range) -> Option<usize> {
    r.is_sym(from, '{').then_some(from)
}

pub(super) fn alias_is_enum(r: &TsReader<'_>, (from, to): Range) -> bool {
    let mut k = from;
    if r.is_sym(k, '|') {
        k += 1;
    }
    let mut any = false;
    while k < to {
        if !(r.is_literal(k) && r.string_value(k).is_some()) {
            return false;
        }
        any = true;
        k += 1;
        if k < to && !r.is_sym(k, '|') {
            return false;
        }
        k += 1;
    }
    any
}

/// The path of a full class name, as the assembly step looks it up (`a::b::C`).
pub(super) fn path_of(fqn: &str) -> String {
    fqn.replace('.', "::")
}

impl<'r> File<'r> {
    fn fqn(&self) -> String {
        self.place.fqn()
    }

    pub(super) fn line_span(&self, start: usize, end: usize) -> (usize, usize) {
        let first = self.r.line_of(start);
        let last = self.r.line_of(end.saturating_sub(1).max(start));
        (first, last - first + 1)
    }

    /// The doc comment at the very top of the script, before any code: the file's own doc.
    pub(super) fn header_doc(&self) -> Option<(usize, usize)> {
        let &(from, to) = self.docs.first()?;
        let before_code = self.r.toks.first().is_none_or(|t| t.start >= to);
        (before_code && self.r.src[..from].trim().is_empty()).then_some((from, to))
    }

    pub(super) fn doc(&self, doc: Option<(usize, usize)>) -> String {
        doc.map(|(a, b)| doc_summary(&self.r.src[a..b]))
            .unwrap_or_default()
    }

    // ----- pass 1: imports -----

    /// Resolves the imports to symbols, and links the file to every project class it imports.
    fn imports(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            let Decl::Import(bindings) = &stmt.decl else {
                continue;
            };
            for binding in bindings {
                let target = self
                    .resolver
                    .resolve(self.path, &binding.source, &binding.imported);
                if let Some(Target::External(package)) = &target {
                    self.node.externals.insert(package.clone());
                }
                let Some(sym) = target.and_then(|t| self.sym_of(t, &binding.imported)) else {
                    continue;
                };
                if !sym.class.is_empty() {
                    self.node.loose.insert(path_of(&sym.class));
                }
                self.names.insert(binding.local.clone(), sym);
            }
        }
        // The file's own classes are names too.
        if let Some(own) = self.own {
            for (name, fqn) in &own.types {
                self.names.entry(name.clone()).or_insert_with(|| Sym {
                    class: fqn.clone(),
                    ..Sym::default()
                });
            }
        }
    }

    /// What an import target stands for in code.
    fn sym_of(&self, target: Target, imported: &Imported) -> Option<Sym> {
        match target {
            Target::Class(class) => Some(Sym {
                class,
                ..Sym::default()
            }),
            Target::Member(class, member) => Some(self.member_sym(&class, &member)),
            Target::Module(class, path) => Some(Sym {
                class,
                module: Some(path),
                ..Sym::default()
            }),
            Target::External(package) => {
                let client = HTTP_CLIENTS.contains(&package.as_str())
                    || matches!(imported, Imported::Named(n) if n == "$fetch" || n == "ofetch");
                client.then(|| Sym {
                    http: Some(String::new()),
                    ..Sym::default()
                })
            }
        }
    }

    /// The symbol of the member `member` of the class `class` (a function, a store, a
    /// composable of another file).
    fn member_sym(&self, class: &str, member: &str) -> Sym {
        let file = self.resolver.file_of(class);
        Sym {
            class: class.to_string(),
            member: Some(member.to_string()),
            makes_class: file.is_some_and(|f| f.stores.contains(member)),
            returns: file.and_then(|f| f.returns.get(member).cloned()),
            wrapper: file.and_then(|f| f.wrappers.get(member).cloned()),
            http: file.and_then(|f| f.clients.get(member).cloned()),
            ..Sym::default()
        }
    }

    // ----- pass 2: the classes -----

    /// A `.ts` file: its functions and variables go to the file's class; its classes,
    /// interfaces, type aliases and enums make classes of their own.
    fn module(&mut self, stmts: &[Stmt]) {
        self.bind_vars(stmts);
        self.node.summary = self.doc(self.header_doc());
        let entry_file = self.is_entry_file(stmts);
        let mut top_level: Vec<Range> = Vec::new();
        for stmt in stmts {
            let visibility = if stmt.exported {
                Visibility::Public
            } else {
                Visibility::Private
            };
            match &stmt.decl {
                Decl::Function { name, func } if is_composable(name, stmt.exported) => {
                    self.composable(stmt, name, func);
                }
                Decl::Function { name, func } => {
                    let doc = self.doc(stmt.doc);
                    self.function(0, name, func, (stmt.start, stmt.end), doc, visibility, None);
                    self.note_item(stmt);
                }
                Decl::Var {
                    names,
                    init,
                    ty,
                    constant,
                } => {
                    if self.var(stmt, names, *init, *ty, *constant, visibility) {
                        self.note_item(stmt);
                    } else {
                        top_level.push((stmt.start, stmt.end));
                    }
                }
                Decl::Class { .. }
                | Decl::Interface { .. }
                | Decl::Enum { .. }
                | Decl::TypeAlias { .. } => {
                    self.type_decl(stmt);
                }
                Decl::Expr((a, b)) => {
                    let is_guard = self.guard(stmt, *a, *b);
                    if !is_guard {
                        top_level.push((*a, *b));
                    }
                }
                _ => {}
            }
        }
        // What an exported composable hands out is public, also when declared beside it.
        let handed_out: Vec<String> = self
            .own
            .map(|o| {
                o.returns
                    .values()
                    .flatten()
                    .map(|(_, local)| local.clone())
                    .collect()
            })
            .unwrap_or_default();
        for method in self
            .node
            .methods
            .iter_mut()
            .filter(|m| handed_out.contains(&m.name))
        {
            method.visibility = Visibility::Public;
        }
        if stmts.iter().any(|s| self.creates_router(s)) {
            self.read_routes();
        }
        if entry_file && !top_level.is_empty() {
            let name = self
                .path
                .rsplit('/')
                .next()
                .unwrap_or(self.path)
                .to_string();
            let (line, lines) = self.line_span(top_level[0].0, top_level[top_level.len() - 1].1);
            let method = MethodDecl {
                name: "main".into(),
                signature: "main()".into(),
                kind: MethodKind::Endpoint,
                trigger: Some(Trigger {
                    kind: TriggerKind::Start,
                    name,
                }),
                visibility: Visibility::Public,
                is_static: true,
                line,
                lines,
                key: "main()".into(),
                text: top_level
                    .iter()
                    .map(|&(a, b)| self.r.text(a, b))
                    .collect::<Vec<_>>()
                    .join(" "),
                spans: top_level
                    .iter()
                    .map(|&(a, b)| self.line_span(a, b))
                    .collect(),
                ..MethodDecl::default()
            };
            self.push_method(0, method, top_level.clone(), Vec::new(), Vec::new(), None);
            self.node_used = true;
            self.node.lines += lines;
        }
        let has_store = self.own.is_some_and(|o| !o.stores.is_empty());
        let has_composable = stmts.iter().any(
            |s| matches!(&s.decl, Decl::Function { name, .. } if is_composable(name, s.exported)),
        );
        self.node.kind = if has_store {
            ClassType::Store
        } else if has_composable {
            ClassType::Composable
        } else {
            ClassType::Module
        };
    }

    /// Whether the file starts the application: `main.ts` (or `.js`) right below `src`, or a
    /// file that calls `createApp`.
    fn is_entry_file(&self, stmts: &[Stmt]) -> bool {
        let at_src_root = self.place.package.split('.').count()
            == super::root_package(&self.place.dir).split('.').count();
        let main = self.path.ends_with("/main.ts") || self.path.ends_with("/main.js");
        (main && at_src_root)
            || stmts.iter().any(|s| {
                (s.start..s.end)
                    .any(|k| self.r.is_word(k, "createApp") && self.r.is_sym(k + 1, '('))
            })
    }

    /// Records that a statement belongs to the file's class (its lines and text).
    fn note_item(&mut self, stmt: &Stmt) {
        self.node_used = true;
        self.node.lines += self.line_span(stmt.start, stmt.end).1;
        self.node_texts.push(self.r.text(stmt.start, stmt.end));
    }

    /// Adds the symbols of the file's top-level variables (`const store = useXStore()`).
    pub(super) fn bind_vars(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            if let Decl::Var {
                names,
                init: Some(init),
                ty,
                ..
            } = &stmt.decl
            {
                body::bind(self.r, &mut self.names, names, *init, *ty, &self.strings);
            }
        }
    }

    /// A top-level variable: a function, a store, a router, or fields. Returns false when it is
    /// none of these (a plain statement of the file's top level).
    fn var(
        &mut self,
        stmt: &Stmt,
        names: &[script::Name],
        init: Option<Range>,
        ty: Option<Range>,
        constant: bool,
        visibility: Visibility,
    ) -> bool {
        let r = self.r;
        if let (Some((a, b)), [only]) = (init, names) {
            if let Some(func) = script::callable(r, a, b) {
                let doc = self.doc(stmt.doc);
                self.function(
                    0,
                    &only.local,
                    &func,
                    (stmt.start, stmt.end),
                    doc,
                    visibility,
                    None,
                );
                return true;
            }
            if body::store_definition(r, a, b).is_some() {
                self.store(stmt, a, b);
                return true;
            }
        }
        for field in self.var_fields(names, init, ty, constant, visibility) {
            self.node.fields.push(field);
        }
        true
    }

    /// The fields made by a variable declaration: one per name, or one for a destructured
    /// composable (`const { a, b } = useThing()` is the field `useThing`).
    pub(super) fn var_fields(
        &self,
        names: &[script::Name],
        init: Option<Range>,
        ty: Option<Range>,
        constant: bool,
        visibility: Visibility,
    ) -> Vec<Field> {
        let r = self.r;
        let call = init.and_then(|(a, b)| {
            let a = if r.is_word(a, "await") { a + 1 } else { a };
            script::call_parts(r, a, b)
        });
        let callee = call.as_ref().map(|c| c.0.join("."));
        let maker = call
            .as_ref()
            .filter(|c| c.0.len() == 1)
            .and_then(|c| self.names.get(c.0[0]))
            .filter(|s| s.member.is_some() && (s.makes_class || s.returns.is_some()));
        let kind = if maker.is_some() {
            FieldKind::Dependency
        } else if callee.as_deref().is_some_and(|c| STATE_MAKERS.contains(&c)) {
            FieldKind::State
        } else if constant {
            FieldKind::Constant
        } else {
            FieldKind::State
        };
        let type_name = match (ty, &call) {
            (Some((a, b)), _) => r.text(a, b),
            (None, Some((callee, type_args, _, _))) => {
                let args = type_args
                    .map(|(a, b)| format!("<{}>", r.text(a, b)))
                    .unwrap_or_default();
                format!("{}{args}", callee.join("."))
            }
            _ => String::new(),
        };
        let field = |name: String, type_name: String| Field {
            name,
            type_name,
            kind,
            visibility,
            is_static: kind == FieldKind::Constant,
            is_final: constant,
            ..Field::default()
        };
        if maker.is_some() && names.iter().any(|n| n.prop.is_some()) {
            let taken: Vec<&str> = names.iter().map(|n| n.local.as_str()).collect();
            let name = callee.clone().unwrap_or_default();
            return vec![field(name, format!("{{ {} }}", taken.join(", ")))];
        }
        names
            .iter()
            .map(|n| field(n.local.clone(), type_name.clone()))
            .collect()
    }

    /// A function `name` of the class `owner`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn function(
        &mut self,
        owner: usize,
        name: &str,
        func: &Callable,
        span: Range,
        summary: String,
        visibility: Visibility,
        names: Option<HashMap<String, Sym>>,
    ) -> usize {
        let r = self.r;
        let params = param_names(r, func.params);
        let types = param_types(r, func.params);
        let ret = func.ret.map(|(a, b)| r.text(a, b)).unwrap_or_default();
        let (line, lines) = self.line_span(span.0, span.1);
        let method = MethodDecl {
            name: name.to_string(),
            signature: signature(name, &r.text(func.params.0, func.params.1), &ret),
            summary,
            visibility,
            is_static: owner == 0,
            return_type: ret,
            line,
            lines,
            key: format!("{name}({})", types.join(",")),
            text: r.text(span.0, span.1),
            ..MethodDecl::default()
        };
        self.type_refs(owner, func.params, Relation::Takes);
        if let Some(range) = func.ret {
            self.type_refs(owner, range, Relation::Returns);
        }
        self.push_method(owner, method, vec![func.body], params, Vec::new(), names)
    }

    pub(super) fn push_method(
        &mut self,
        owner: usize,
        method: MethodDecl,
        tokens: Vec<Range>,
        params: Vec<String>,
        extra_own: Vec<String>,
        names: Option<HashMap<String, Sym>>,
    ) -> usize {
        let decl = self.decl_mut(owner);
        decl.methods.push(method);
        let index = decl.methods.len() - 1;
        self.plans.push(Plan {
            owner,
            method: index,
            tokens,
            params,
            extra_own,
            names,
            inline: None,
        });
        index
    }

    /// Adds a method of the file's class whose body is `code`, written outside the script.
    pub(super) fn push_inline(&mut self, method: MethodDecl, code: String) {
        self.push_method(0, method, Vec::new(), Vec::new(), Vec::new(), None);
        if let Some(plan) = self.plans.last_mut() {
            plan.inline = Some(code);
        }
    }

    pub(super) fn decl_mut(&mut self, owner: usize) -> &mut TypeDecl {
        if owner == 0 {
            &mut self.node
        } else {
            &mut self.types[owner - 1]
        }
    }

    /// The project classes named in the type text `range`, as references of `relation`.
    pub(super) fn type_refs(&mut self, owner: usize, (from, to): Range, relation: Relation) {
        let found: Vec<String> = (from..to)
            .filter(|&k| !self.r.after_dot(k))
            .filter_map(|k| self.r.ident(k))
            .filter_map(|w| self.names.get(w))
            .filter(|s| !s.class.is_empty())
            .map(|s| path_of(&s.class))
            .collect();
        let decl = self.decl_mut(owner);
        for name in found {
            decl.refs.push(TypeRef { name, relation });
        }
    }

    /// A composable `function useThing() { ... }`: the function is a method of the file's class,
    /// and so are the functions it declares; its state is fields. What it returns is public.
    fn composable(&mut self, stmt: &Stmt, name: &str, func: &Callable) {
        let summary = self.doc(stmt.doc);
        if self.node.summary.is_empty() {
            self.node.summary = summary.clone();
        }
        self.inner_scope(stmt, name, func, summary, true);
        self.note_item(stmt);
    }

    /// The functions and state declared in the block body of `func` (a composable or a store's
    /// setup function) become members of the file's class. With `as_method`, `func` itself is a
    /// method too, made of the rest of its body.
    pub(super) fn inner_scope(
        &mut self,
        stmt: &Stmt,
        name: &str,
        func: &Callable,
        summary: String,
        as_method: bool,
    ) {
        let r = self.r;
        let returned: Vec<String> = script::returned_names(r, func.body)
            .into_iter()
            .map(|(_, local)| local)
            .collect();
        let public = |n: &str| {
            if returned.iter().any(|x| x == n) {
                Visibility::Public
            } else {
                Visibility::Private
            }
        };
        let inner = script::read(r, self.docs, func.body.0 + 1, func.body.1.saturating_sub(1));
        let mut names = self.names.clone();
        for s in &inner {
            if let Decl::Var {
                names: bound,
                init: Some(init),
                ty,
                ..
            } = &s.decl
            {
                body::bind(r, &mut names, bound, *init, *ty, &self.strings);
            }
        }
        let mut rest: Vec<Range> = Vec::new();
        let mut hooks = Vec::new();
        for s in &inner {
            match &s.decl {
                Decl::Function {
                    name: f,
                    func: inner_func,
                } => {
                    let doc = self.doc(s.doc);
                    self.function(
                        0,
                        f,
                        inner_func,
                        (s.start, s.end),
                        doc,
                        public(f),
                        Some(names.clone()),
                    );
                }
                Decl::Var {
                    names: bound,
                    init,
                    ty,
                    constant,
                } => {
                    let callable = match (init, bound.as_slice()) {
                        (Some((a, b)), [only]) => {
                            script::callable(r, *a, *b).map(|f| (only.local.clone(), f))
                        }
                        _ => None,
                    };
                    if let Some((f, inner_func)) = callable {
                        let doc = self.doc(s.doc);
                        self.function(
                            0,
                            &f,
                            &inner_func,
                            (s.start, s.end),
                            doc,
                            public(&f),
                            Some(names.clone()),
                        );
                        continue;
                    }
                    let visibility = if bound.iter().any(|b| public(&b.local) == Visibility::Public)
                    {
                        Visibility::Public
                    } else {
                        Visibility::Private
                    };
                    let fields = self.var_fields(bound, *init, *ty, *constant, visibility);
                    self.node.fields.extend(fields);
                    rest.push((s.start, s.end));
                }
                Decl::Expr((a, b)) => match self.hook(s, *a, *b, Some(names.clone())) {
                    Some((hook, true)) => hooks.push(hook),
                    Some(_) => {}
                    None => rest.push((*a, *b)),
                },
                _ => rest.push((s.start, s.end)),
            }
        }
        if as_method {
            let (line, lines) = self.line_span(stmt.start, stmt.end);
            let method = MethodDecl {
                name: name.to_string(),
                signature: signature(
                    name,
                    &r.text(func.params.0, func.params.1),
                    &func.ret.map(|(a, b)| r.text(a, b)).unwrap_or_default(),
                ),
                summary,
                visibility: if stmt.exported {
                    Visibility::Public
                } else {
                    Visibility::Private
                },
                is_static: true,
                line,
                lines,
                key: format!("{name}({})", param_types(r, func.params).join(",")),
                text: r.text(stmt.start, stmt.end),
                ..MethodDecl::default()
            };
            self.push_method(
                0,
                method,
                rest,
                param_names(r, func.params),
                hooks,
                Some(names),
            );
        }
    }

    /// A Pinia store: `defineStore('id', () => { ... })` or with options (`state`, `getters`,
    /// `actions`).
    fn store(&mut self, stmt: &Stmt, from: usize, to: usize) {
        let r = self.r;
        let summary = self.doc(stmt.doc);
        if !summary.is_empty() && self.node.summary.is_empty() {
            self.node.summary = summary.clone();
        }
        self.note_item(stmt);
        let Some((_, _, args, _)) = script::call_parts(r, from, to) else {
            return;
        };
        let Some(definition) = r
            .split_commas(args.0, args.1, false)
            .into_iter()
            .find(|(a, _)| !r.is_literal(*a))
        else {
            return;
        };
        if let Some(func) = script::callable(r, definition.0, definition.1).filter(|f| f.block) {
            self.inner_scope(stmt, "", &func, summary, false);
            return;
        }
        for entry in script::object_entries(r, definition.0) {
            let section = entry.key.clone();
            for item in body::store_section(r, &entry) {
                match section.as_str() {
                    "state" => self.node.fields.push(Field {
                        name: item.key.clone(),
                        type_name: String::new(),
                        kind: FieldKind::State,
                        visibility: Visibility::Public,
                        ..Field::default()
                    }),
                    "getters" | "actions" => {
                        let accessor = section == "getters";
                        self.entry_method(0, &item, Visibility::Public, accessor, None);
                    }
                    _ => {}
                }
            }
        }
    }

    /// A method written as an object entry (`name() { }` or `name: () => ...`).
    pub(super) fn entry_method(
        &mut self,
        owner: usize,
        entry: &Entry,
        visibility: Visibility,
        accessor: bool,
        trigger: Option<Trigger>,
    ) -> Option<usize> {
        let r = self.r;
        let func = entry
            .method
            .or_else(|| entry.value.and_then(|(a, b)| script::callable(r, a, b)))?;
        let doc = self.doc(r.doc_before(entry.start, self.docs));
        let index = self.function(
            owner,
            &entry.key,
            &func,
            (entry.start, entry.end),
            doc,
            visibility,
            None,
        );
        let method = &mut self.decl_mut(owner).methods[index];
        if accessor {
            method.kind = MethodKind::Accessor;
        }
        if let Some(trigger) = trigger {
            method.kind = MethodKind::Endpoint;
            method.trigger = Some(trigger);
        }
        Some(index)
    }

    /// A router guard at the top level (`router.beforeEach((to) => { ... })`): an entry point
    /// of the file's class. Returns false for any other statement.
    fn guard(&mut self, stmt: &Stmt, from: usize, to: usize) -> bool {
        let r = self.r;
        let Some((callee, _, args, _)) = script::call_parts(r, from, to) else {
            return false;
        };
        let Some(&hook) = callee
            .last()
            .filter(|h| matches!(**h, "beforeEach" | "beforeResolve" | "afterEach"))
        else {
            return false;
        };
        if callee.len() != 2 {
            return false;
        }
        let Some(func) = r
            .split_commas(args.0, args.1, false)
            .first()
            .and_then(|&(a, b)| script::callable(r, a, b))
        else {
            return false;
        };
        let doc = self.doc(stmt.doc);
        let index = self.function(
            0,
            hook,
            &func,
            (stmt.start, stmt.end),
            doc,
            Visibility::Public,
            None,
        );
        let method = &mut self.node.methods[index];
        method.kind = MethodKind::Endpoint;
        method.trigger = Some(Trigger {
            kind: TriggerKind::Hook,
            name: hook.to_string(),
        });
        self.note_item(stmt);
        true
    }

    fn creates_router(&self, stmt: &Stmt) -> bool {
        (stmt.start..stmt.end)
            .any(|k| self.r.is_word(k, "createRouter") && self.r.is_sym(k + 1, '('))
    }

    /// The routes of a router file: path and component.
    fn read_routes(&mut self) {
        let r = self.r;
        let component_of = |(a, b): Range| -> Option<String> {
            if b == a + 1 {
                let sym = self.names.get(r.ident(a)?)?;
                return (sym.member.is_none() && !sym.class.is_empty()).then(|| sym.class.clone());
            }
            let spec = router::lazy_import(r, (a, b))?;
            let path = exports::resolve_path(self.path, &spec, self.resolver.project)?;
            self.resolver.exports.get(&path).map(|e| e.node.clone())
        };
        let found = router::routes(r, &component_of);
        self.routes = found
            .into_iter()
            .map(|(path, fqn)| Route {
                path,
                component: path_of(&fqn),
            })
            .collect();
    }

    // ----- pass 4: bodies -----

    fn scan(&mut self) {
        let r = self.r;
        let own_sets: Vec<HashSet<String>> = std::iter::once(&self.node)
            .chain(self.types.iter())
            .map(|d| d.methods.iter().map(|m| m.name.clone()).collect())
            .collect();
        let fqns: Vec<String> = std::iter::once(self.fqn())
            .chain(self.types.iter().map(|d| {
                d.id.clone()
                    .unwrap_or_else(|| format!("{}.{}", self.place.package, d.name))
            }))
            .collect();
        let wrappers = self.own.map(|o| o.wrappers.clone()).unwrap_or_default();
        let module_member = |path: &str, name: &str| -> Option<Sym> {
            match self.resolver.member_of_module(path, name)? {
                Target::Member(class, member) => Some(self.member_sym(&class, &member)),
                Target::Class(class) => Some(Sym {
                    class,
                    ..Sym::default()
                }),
                _ => None,
            }
        };
        let mut results: Vec<(usize, usize, BodyFacts, Vec<String>)> = Vec::new();
        for plan in &self.plans {
            let names = plan.names.as_ref().unwrap_or(&self.names);
            let ctx = Ctx {
                names,
                own: &own_sets[plan.owner],
                class: &fqns[plan.owner],
                strings: &self.strings,
                wrappers: &wrappers,
                module_member: &module_member,
            };
            let facts = match &plan.inline {
                Some(code) => body::scan(code, &super::lexer::lex(code).tokens, &plan.params, &ctx),
                None => body::scan(r.src, &body::gather(r, &plan.tokens), &plan.params, &ctx),
            };
            results.push((plan.owner, plan.method, facts, plan.extra_own.clone()));
        }
        for (owner, index, facts, extra) in results {
            let method_name = self.decl_mut(owner).methods[index].name.clone();
            let is_wrapper = owner == 0 && wrappers.contains_key(&method_name);
            let decl = self.decl_mut(owner);
            let caller = method_name.clone();
            let method = &mut decl.methods[index];
            method.complexity = facts.complexity;
            for name in extra {
                add_once(&mut method.calls_self, &name);
            }
            for (name, looping) in &facts.own {
                if *name == caller {
                    continue;
                }
                add_once(&mut method.calls_self, name);
                if *looping {
                    add_once(&mut method.calls_self_in_loop, name);
                }
            }
            if !is_wrapper {
                method.request = facts.request.clone();
            }
            for (class, called, looping) in facts.calls {
                let type_name = path_of(&class);
                let at = match decl
                    .calls
                    .iter()
                    .position(|c| c.type_name == type_name && c.method == called)
                {
                    Some(at) => at,
                    None => {
                        decl.calls.push(CallRef {
                            type_name,
                            method: called,
                            callers: Vec::new(),
                            in_loop: Vec::new(),
                        });
                        decl.calls.len() - 1
                    }
                };
                add_once(&mut decl.calls[at].callers, &caller);
                if looping {
                    add_once(&mut decl.calls[at].in_loop, &caller);
                }
            }
            decl.refs.extend(facts.creates.into_iter().map(|c| TypeRef {
                name: path_of(&c),
                relation: Relation::Creates,
            }));
            decl.loose
                .extend(facts.loose.into_iter().map(|c| path_of(&c)));
        }
    }

    // ----- output -----

    fn finish(mut self, source: &str) -> ParsedFile {
        let mut types = Vec::new();
        if self.node.kind != ClassType::Component {
            self.node.digest = digest(&self.node_texts.join("\n"));
        }
        let node_used = self.node_used
            && (!self.node.methods.is_empty()
                || !self.node.fields.is_empty()
                || self.node.kind == ClassType::Component);
        if node_used {
            types.push(self.node);
        }
        types.extend(self.types);
        ParsedFile {
            package: self.place.package.clone(),
            imports: Vec::new(),
            types,
            lines: source.lines().count(),
            package_summary: String::new(),
            language: Language::TypeScript,
            routes: self.routes,
        }
    }
}

/// Whether a function is a composable: exported and named `useXxx`.
fn is_composable(name: &str, exported: bool) -> bool {
    exported
        && name
            .strip_prefix("use")
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c.is_ascii_uppercase())
}

/// The names of the parameters in `range` (destructured ones give their inner names).
fn param_names(r: &TsReader<'_>, (from, to): Range) -> Vec<String> {
    let mut out = Vec::new();
    for (a, b) in r.split_commas(from, to, true) {
        let mut k = a;
        while matches!(
            r.ident(k),
            Some("public" | "private" | "protected" | "readonly")
        ) {
            k += 1;
        }
        if r.is_sym(k, '.') {
            k += 3;
        }
        let end = r
            .find_top(k, b, |j| {
                r.is_sym(j, ':') || r.is_sym(j, '=') || r.is_sym(j, '?')
            })
            .unwrap_or(b);
        out.extend(
            script::pattern_names(r, k, end)
                .into_iter()
                .map(|n| n.local),
        );
    }
    out
}

/// The types of the parameters in `range`, as written (empty for an untyped one).
fn param_types(r: &TsReader<'_>, (from, to): Range) -> Vec<String> {
    r.split_commas(from, to, true)
        .into_iter()
        .map(|(a, b)| {
            let colon = r.find_top(a, b, |j| r.is_sym(j, ':'));
            let eq = r.find_assign(a, b).unwrap_or(b);
            colon.map(|c| r.text(c + 1, eq)).unwrap_or_default()
        })
        .collect()
}

fn signature(name: &str, params: &str, ret: &str) -> String {
    if ret.is_empty() {
        format!("{name}({params})")
    } else {
        format!("{name}({params}): {ret}")
    }
}
