//! The parts of the build that only a Vue component needs: the members of `<script setup>`
//! (props, emits, the compiler macros, hooks and watchers, and the method `setup`), the Options
//! API, and the template.

use super::body::{self, Sym};
use super::build::{path_of, File, HOOKS, OPTION_HOOKS};
use super::script::{self, Decl, Entry, MemberKind, Range, Stmt};
use super::{doc_summary, sfc, template};
use crate::extract::contract::{MethodDecl, TypeRef};
use crate::extract::syntax::cursor::TokenCursor;
use crate::model::{
    ClassType, Field, FieldKind, MethodKind, Relation, Trigger, TriggerKind, Visibility,
};
use std::collections::HashMap;

impl<'r> File<'r> {
    /// A Vue component: its script (`<script setup>`, or the Options API), and its template.
    pub(super) fn component(&mut self, source: &str, stmts: &[Stmt]) {
        let parts = sfc::split(source);
        self.node.kind = ClassType::Component;
        self.node_used = true;
        self.node.lines = 0;
        self.bind_vars(stmts);
        if let Some((a, b)) = parts.comment {
            self.node.summary = doc_summary(&source[a..b]);
        }
        if self.node.summary.is_empty() {
            self.node.summary = self.doc(self.header_doc());
        }
        let setup_block = parts.scripts.iter().find(|b| b.has_attr("setup"));
        let in_setup = |stmt: &Stmt| {
            let offset = self.r.toks.get(stmt.start).map_or(0, |t| t.start);
            setup_block.is_some_and(|b| offset >= b.start && offset < b.end)
        };
        let mut setup: Vec<Range> = Vec::new();
        let mut hooks: Vec<String> = Vec::new();
        let mut exposed: Vec<String> = Vec::new();
        for stmt in stmts {
            if !in_setup(stmt) {
                if let Decl::DefaultExpr(range) = &stmt.decl {
                    self.options(*range, &mut setup, &mut hooks);
                }
                continue;
            }
            match &stmt.decl {
                Decl::Function { name, func } => {
                    let doc = self.doc(stmt.doc);
                    self.function(
                        0,
                        name,
                        func,
                        (stmt.start, stmt.end),
                        doc,
                        Visibility::Private,
                        None,
                    );
                }
                Decl::Var {
                    names,
                    init,
                    ty,
                    constant,
                } => {
                    if self.macro_call(
                        stmt,
                        init.unwrap_or((stmt.end, stmt.end)),
                        names,
                        &mut exposed,
                    ) {
                        continue;
                    }
                    if let (Some((a, b)), [only]) = (init, names.as_slice()) {
                        if let Some(func) = script::callable(self.r, *a, *b) {
                            let doc = self.doc(stmt.doc);
                            self.function(
                                0,
                                &only.local,
                                &func,
                                (stmt.start, stmt.end),
                                doc,
                                Visibility::Private,
                                None,
                            );
                            continue;
                        }
                    }
                    let fields = self.var_fields(names, *init, *ty, *constant, Visibility::Private);
                    self.node.fields.extend(fields);
                    setup.push((stmt.start, stmt.end));
                }
                Decl::Expr((a, b)) => {
                    if self.macro_call(stmt, (*a, *b), &[], &mut exposed) {
                        continue;
                    }
                    match self.hook(stmt, *a, *b, None) {
                        Some((hook, true)) => hooks.push(hook),
                        Some(_) => {}
                        None => setup.push((*a, *b)),
                    }
                }
                _ => {}
            }
        }
        for name in exposed {
            for m in self.node.methods.iter_mut().filter(|m| m.name == name) {
                m.visibility = Visibility::Public;
            }
            for f in self.node.fields.iter_mut().filter(|f| f.name == name) {
                f.visibility = Visibility::Public;
            }
        }
        self.setup_method(setup, hooks, &parts);
        if let Some(t) = &parts.template {
            self.template(&source[t.start..t.end], t.start);
        }
    }

    /// The method `setup`: the code that runs when the component is created, with the hooks it
    /// registers as its calls.
    fn setup_method(&mut self, tokens: Vec<Range>, hooks: Vec<String>, parts: &sfc::Sfc) {
        let r = self.r;
        let script = parts
            .scripts
            .iter()
            .find(|b| b.has_attr("setup"))
            .or(parts.scripts.first());
        let (line, lines) = script.map_or((1, 1), |b| {
            let first = r.line_of_offset(b.start);
            (first, r.line_of_offset(b.end) - first + 1)
        });
        let method = MethodDecl {
            name: "setup".into(),
            signature: "setup()".into(),
            kind: MethodKind::Constructor,
            visibility: Visibility::Public,
            line,
            lines,
            key: "setup()".into(),
            text: tokens
                .iter()
                .map(|&(a, b)| r.text(a, b))
                .collect::<Vec<_>>()
                .join(" "),
            // Its source is the lines of the statements it is made of, not the whole script.
            spans: tokens.iter().map(|&(a, b)| self.line_span(a, b)).collect(),
            ..MethodDecl::default()
        };
        self.push_method(0, method, tokens, Vec::new(), hooks, None);
    }

    /// The compiler macros of `<script setup>`: `defineProps`, `withDefaults`, `defineEmits`,
    /// `defineModel`, `defineExpose`. Returns false for any other statement.
    fn macro_call(
        &mut self,
        stmt: &Stmt,
        (from, to): Range,
        names: &[script::Name],
        exposed: &mut Vec<String>,
    ) -> bool {
        let r = self.r;
        let Some((callee, type_args, args, _)) = script::call_parts(r, from, to) else {
            return false;
        };
        let _ = stmt;
        match callee.as_slice() {
            ["withDefaults"] => {
                let inner = r.split_commas(args.0, args.1, false).first().copied();
                inner.is_some_and(|(a, b)| self.macro_call(stmt, (a, b), names, exposed))
            }
            ["defineProps"] => {
                self.props(type_args, args);
                true
            }
            ["defineEmits"] => {
                self.emits(type_args, args);
                true
            }
            ["defineModel"] => {
                let name = r
                    .split_commas(args.0, args.1, false)
                    .first()
                    .and_then(|&(a, _)| r.string_value(a))
                    .or_else(|| names.first().map(|n| n.local.clone()))
                    .unwrap_or_else(|| "modelValue".into());
                self.node.fields.push(Field {
                    name,
                    type_name: type_args.map(|(a, b)| r.text(a, b)).unwrap_or_default(),
                    kind: FieldKind::Component,
                    visibility: Visibility::Public,
                    ..Field::default()
                });
                true
            }
            ["defineExpose"] => {
                for entry in script::object_entries(r, args.0) {
                    exposed.push(entry.key);
                }
                true
            }
            ["defineOptions" | "defineSlots"] => true,
            _ => false,
        }
    }

    /// The props of `defineProps<{ ... }>()`, `defineProps<Props>()` (an interface or type of
    /// the same script), `defineProps({ a: String })` or `defineProps(['a'])`.
    fn props(&mut self, type_args: Option<Range>, args: Range) {
        let r = self.r;
        let mut fields = Vec::new();
        if let Some((a, b)) = type_args {
            let open = if r.is_sym(a, '{') {
                Some(a)
            } else {
                r.ident(a).and_then(|name| self.local_type(name, b))
            };
            if let Some(open) = open {
                for m in script::members(
                    r,
                    open + 1,
                    r.skip_balanced(open, '{', '}').saturating_sub(1),
                ) {
                    if let MemberKind::Property { ty, .. } = m.kind {
                        if let Some(range) = ty {
                            self.type_refs(0, range, Relation::Holds);
                        }
                        let type_name = ty.map(|(x, y)| r.text(x, y)).unwrap_or_default();
                        fields.push((
                            m.name,
                            if m.optional {
                                format!("{type_name} (optional)")
                            } else {
                                type_name
                            },
                        ));
                    }
                }
            }
        } else if r.is_sym(args.0, '[') {
            fields.extend(
                self.string_list(args.0)
                    .into_iter()
                    .map(|n| (n, String::new())),
            );
        } else {
            for entry in script::object_entries(r, args.0) {
                let type_name = match entry.value {
                    Some((x, _)) if r.is_sym(x, '{') => script::object_entries(r, x)
                        .into_iter()
                        .find(|e| e.key == "type")
                        .and_then(|e| e.value)
                        .map(|(p, q)| r.text(p, q))
                        .unwrap_or_default(),
                    Some((x, y)) => r.text(x, y),
                    None => String::new(),
                };
                fields.push((entry.key, type_name));
            }
        }
        for (name, type_name) in fields {
            self.node.fields.push(Field {
                name,
                type_name,
                kind: FieldKind::Component,
                visibility: Visibility::Public,
                ..Field::default()
            });
        }
    }

    /// The `{` of the body of an interface or object type alias named `name` in the same file,
    /// declared before `before`.
    fn local_type(&self, name: &str, before: usize) -> Option<usize> {
        let r = self.r;
        let _ = before;
        (0..r.len()).find_map(|k| {
            let declares =
                (r.is_word(k, "interface") || r.is_word(k, "type")) && r.is_word(k + 1, name);
            if !declares {
                return None;
            }
            (k + 2..r.len()).find(|&j| r.is_sym(j, '{'))
        })
    }

    /// The strings of an array literal `['a', 'b']` whose `[` is at `open`.
    fn string_list(&self, open: usize) -> Vec<String> {
        let r = self.r;
        let close = r.skip_balanced(open, '[', ']');
        r.split_commas(open + 1, close.saturating_sub(1), false)
            .into_iter()
            .filter_map(|(a, _)| r.string_value(a))
            .collect()
    }

    /// The events of `defineEmits<{ (e: 'saved'): void }>()`, `defineEmits<{ saved: [id:
    /// string] }>()` or `defineEmits(['saved'])`, as fields of kind `event`.
    fn emits(&mut self, type_args: Option<Range>, args: Range) {
        let r = self.r;
        let mut events: Vec<(String, String)> = Vec::new();
        if let Some((a, _)) = type_args.filter(|(a, _)| r.is_sym(*a, '{')) {
            for m in script::members(r, a + 1, r.skip_balanced(a, '{', '}').saturating_sub(1)) {
                match m.kind {
                    MemberKind::Method { func, .. } if m.name.is_empty() => {
                        let params = r.split_commas(func.params.0, func.params.1, true);
                        let Some(&(p, q)) = params.first() else {
                            continue;
                        };
                        let Some(name) = (p..q).find_map(|k| r.string_value(k)) else {
                            continue;
                        };
                        let rest: Vec<String> =
                            params[1..].iter().map(|&(x, y)| r.text(x, y)).collect();
                        events.push((name, rest.join(", ")));
                    }
                    MemberKind::Property { ty, .. } => {
                        let text = ty.map(|(x, y)| r.text(x, y)).unwrap_or_default();
                        events.push((
                            m.name,
                            text.trim_start_matches('[')
                                .trim_end_matches(']')
                                .to_string(),
                        ));
                    }
                    _ => {}
                }
            }
        } else if r.is_sym(args.0, '[') {
            events.extend(
                self.string_list(args.0)
                    .into_iter()
                    .map(|n| (n, String::new())),
            );
        } else {
            events.extend(
                script::object_entries(r, args.0)
                    .into_iter()
                    .map(|e| (e.key, String::new())),
            );
        }
        for (name, type_name) in events {
            if self
                .node
                .fields
                .iter()
                .any(|f| f.kind == FieldKind::Event && f.name == name)
            {
                continue;
            }
            self.node.fields.push(Field {
                name,
                type_name,
                kind: FieldKind::Event,
                visibility: Visibility::Public,
                ..Field::default()
            });
        }
    }

    /// A lifecycle hook (`onMounted(() => { })`) or a watcher (`watch(source, cb)`,
    /// `watchEffect(cb)`) as a statement: a method of the file's class, an entry point. Returns
    /// the method's name and whether it is a lifecycle hook, or `None` for any other statement.
    pub(super) fn hook(
        &mut self,
        stmt: &Stmt,
        from: usize,
        to: usize,
        names: Option<HashMap<String, Sym>>,
    ) -> Option<(String, bool)> {
        let r = self.r;
        let (callee, _, args, _) = script::call_parts(r, from, to)?;
        let [word] = callee.as_slice() else {
            return None;
        };
        let parts = r.split_commas(args.0, args.1, false);
        let (kind, base, func_part, source) = if HOOKS.contains(word) {
            (
                TriggerKind::Hook,
                word.to_string(),
                parts.first().copied(),
                word.to_string(),
            )
        } else if *word == "watch" {
            let source = parts
                .first()
                .map(|&(a, b)| r.text(a, b))
                .unwrap_or_default();
            let source = source
                .trim_start_matches("()")
                .trim_start()
                .trim_start_matches("=>")
                .trim()
                .to_string();
            (
                TriggerKind::Watch,
                format!("watch {source}"),
                parts.get(1).copied(),
                source,
            )
        } else if *word == "watchEffect" {
            let name = "watchEffect".to_string();
            (
                TriggerKind::Watch,
                name.clone(),
                parts.first().copied(),
                name,
            )
        } else {
            return None;
        };
        let func = func_part.and_then(|(a, b)| script::callable(r, a, b))?;
        let mut name = base.clone();
        let mut n = 2;
        while self.node.methods.iter().any(|m| m.name == name) {
            name = format!("{base} {n}");
            n += 1;
        }
        let doc = self.doc(stmt.doc);
        let index = self.function(
            0,
            &name,
            &func,
            (stmt.start, stmt.end),
            doc,
            Visibility::Private,
            names,
        );
        let method = &mut self.node.methods[index];
        method.kind = MethodKind::Endpoint;
        method.key = format!("{name}()");
        method.trigger = Some(Trigger { kind, name: source });
        Some((name, kind == TriggerKind::Hook))
    }

    /// The Options API: `export default { ... }` or `export default defineComponent({ ... })`.
    fn options(&mut self, (from, to): Range, setup: &mut Vec<Range>, hooks: &mut Vec<String>) {
        let r = self.r;
        let open = if r.is_sym(from, '{') {
            from
        } else {
            match script::call_parts(r, from, to) {
                Some((callee, _, args, _))
                    if callee == ["defineComponent"] && r.is_sym(args.0, '{') =>
                {
                    args.0
                }
                _ => return,
            }
        };
        for entry in script::object_entries(r, open) {
            let key = entry.key.as_str();
            match key {
                "props" => match entry.value {
                    Some((a, _)) if r.is_sym(a, '[') || r.is_sym(a, '{') => {
                        self.props(None, (a, a + 1))
                    }
                    _ => {}
                },
                "emits" => {
                    if let Some((a, _)) = entry.value {
                        self.emits(None, (a, a + 1));
                    }
                }
                "data" => {
                    let func = entry
                        .method
                        .or_else(|| entry.value.and_then(|(a, b)| script::callable(r, a, b)));
                    if let Some(func) = func {
                        let state = body::store_section(
                            r,
                            &Entry {
                                method: Some(func),
                                ..entry.clone()
                            },
                        );
                        for item in state {
                            self.node.fields.push(Field {
                                name: item.key,
                                kind: FieldKind::State,
                                visibility: Visibility::Private,
                                ..Field::default()
                            });
                        }
                        setup.push(func.body);
                    }
                }
                "computed" | "methods" | "watch" => {
                    let Some((a, _)) = entry.value.filter(|(a, _)| r.is_sym(*a, '{')) else {
                        continue;
                    };
                    for item in script::object_entries(r, a) {
                        let trigger = (key == "watch").then(|| Trigger {
                            kind: TriggerKind::Watch,
                            name: format!("watch {}", item.key),
                        });
                        let item = if key == "watch" {
                            Entry {
                                key: format!("watch {}", item.key),
                                ..item
                            }
                        } else {
                            item
                        };
                        // A computed with `get` and `set`: the getter stands for it.
                        let item = match item.value {
                            Some((x, _)) if r.is_sym(x, '{') => match script::object_entries(r, x)
                                .into_iter()
                                .find(|e| e.key == "get" || e.key == "handler")
                            {
                                Some(inner) => Entry {
                                    key: item.key.clone(),
                                    ..inner
                                },
                                None => item,
                            },
                            _ => item,
                        };
                        self.entry_method(0, &item, Visibility::Public, key == "computed", trigger);
                    }
                }
                "setup" => {
                    if let Some(func) = entry.method {
                        let stmt = Stmt {
                            decl: Decl::Expr((entry.start, entry.end)),
                            exported: false,
                            default: false,
                            start: entry.start,
                            end: entry.end,
                            doc: None,
                        };
                        self.inner_scope(&stmt, "setup()", &func, String::new(), false);
                    }
                }
                "components" => {
                    if let Some((a, _)) = entry.value {
                        for item in script::object_entries(r, a) {
                            if let Some(sym) = self.names.get(&item.key) {
                                self.node.refs.push(TypeRef {
                                    name: path_of(&sym.class),
                                    relation: Relation::Renders,
                                });
                            }
                        }
                    }
                }
                _ if OPTION_HOOKS.contains(&key) => {
                    let trigger = Trigger {
                        kind: TriggerKind::Hook,
                        name: key.to_string(),
                    };
                    if self
                        .entry_method(0, &entry, Visibility::Private, false, Some(trigger))
                        .is_some()
                    {
                        hooks.push(key.to_string());
                    }
                }
                _ => {}
            }
        }
    }

    /// Reads the template, which starts at byte `offset` of the file: the components it shows
    /// (`renders`), the handlers bound to events (entry points), and the names its expressions
    /// mention.
    fn template(&mut self, text: &str, offset: usize) {
        let t = template::read(text);
        for tag in &t.components {
            if let Some(sym) = self
                .names
                .get(tag)
                .filter(|s| s.member.is_none() && !s.class.is_empty())
            {
                self.node.refs.push(TypeRef {
                    name: path_of(&sym.class),
                    relation: Relation::Renders,
                });
            }
        }
        for handler in &t.handlers {
            let trigger = handler_trigger(handler);
            let own = handler
                .call
                .as_ref()
                .and_then(|name| self.node.methods.iter_mut().find(|m| &m.name == name));
            match own {
                // A handler that only calls a function of the component makes that function the
                // entry point.
                Some(method) => {
                    if method.kind != MethodKind::Endpoint {
                        method.kind = MethodKind::Endpoint;
                        method.trigger = Some(trigger);
                    }
                }
                None => self.inline_handler(handler, trigger, offset),
            }
        }
        for name in &t.names {
            if let Some(sym) = self.names.get(name).filter(|s| !s.class.is_empty()) {
                self.node.loose.insert(path_of(&sym.class));
            }
        }
    }

    /// A handler written in the template that does more than call a function of the component
    /// (`store.toggle(g)`, `visible = false`, `save(item)` with `save` from a composable): an
    /// entry point of its own, named after its element and its code (`button: visible = false`),
    /// whose calls are read like those of the script.
    fn inline_handler(&mut self, handler: &template::Handler, trigger: Trigger, offset: usize) {
        let code = handler
            .code
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let base = format!("{}: {code}", handler.tag);
        let mut name = base.clone();
        for n in 2.. {
            if !self.node.methods.iter().any(|m| m.name == name) {
                break;
            }
            name = format!("{base} #{n}");
        }
        let line = self.r.line_of_offset(offset + handler.at);
        let method = MethodDecl {
            name: name.clone(),
            signature: format!("@{}=\"{code}\"", handler.event),
            kind: MethodKind::Endpoint,
            trigger: Some(trigger),
            visibility: Visibility::Private,
            line,
            lines: handler.code.matches('\n').count() + 1,
            key: format!("{name}()"),
            text: code.clone(),
            ..MethodDecl::default()
        };
        // A handler that names a function (`toggle`, `store.save`) calls it.
        let is_path = code.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
        });
        let body = if is_path { format!("{code}()") } else { code };
        self.push_inline(method, body);
    }
}

/// What sets off a handler: an event of an HTML element, or an event a child component emits.
fn handler_trigger(handler: &template::Handler) -> Trigger {
    match template::component_name(&handler.tag) {
        Some(component) => Trigger {
            kind: TriggerKind::Emit,
            name: format!("{} on {component}", handler.event),
        },
        None => Trigger {
            kind: TriggerKind::Event,
            name: handler.event.clone(),
        },
    }
}
