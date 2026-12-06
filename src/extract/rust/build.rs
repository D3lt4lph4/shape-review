//! Builds the declarations of one Rust file from its items.
//!
//! The work goes in passes, because a name can be used before the item it names:
//! 1. collect every module of the file (the file itself and its inline `mod x { }` blocks) with
//!    what it declares and imports;
//! 2. make a class for every `struct`, `enum`, `union` and `trait`;
//! 3. add the methods of every `impl` block to its type, or to a block of methods for a type
//!    declared in another file;
//! 4. put the free functions, constants and statics of each module into the module's class;
//! 5. read every function body, now that all names and methods of the file are known.

use super::body::{self, split_top, BodyCtx};
use super::lexer::RustLexed;
use super::paths::{self, functions_class_of, join_segments, read_path, type_name_of, ModuleScope};
use super::reader::{Item, ItemKind, RustReader};
use super::{doc_summary, CratePlace};
use crate::extract::contract::BodyFacts;
use crate::extract::contract::{
    CallRef, Import, Language, MethodDecl, ParsedFile, Project, TypeDecl, TypeRef,
};
use crate::extract::syntax::cursor::TokenCursor;
use crate::extract::syntax::util::{add_once, digest};
use crate::model::{ClassType, Field, MethodKind, Relation, Visibility};
use std::collections::{HashMap, HashSet};

/// One module of the file: its scope and its items (test items left out).
struct ModuleNode {
    scope: ModuleScope,
    items: Vec<Item>,
}

/// A class being built: a declared type, a module's class, or the methods of a type declared in
/// another file.
struct Owner {
    decl: TypeDecl,
    /// Its name for the assembly step: a path joined with `::`, or a bare name.
    name: String,
    /// What `Self` stands for; `None` for a module's class.
    self_type: Option<String>,
    /// Field names to the name of their type, for `self.field.method()`.
    fields: HashMap<String, Option<String>>,
    bodies: Vec<Body>,
    /// The token ranges of its items in this file (declaration, `impl` blocks, free items), for
    /// the digest of its text.
    spans: Vec<(usize, usize)>,
}

/// A function body waiting to be read.
#[derive(Clone)]
struct Body {
    /// The index of the method in its owner's declaration.
    method: usize,
    /// The tokens of the body, braces included.
    from: usize,
    to: usize,
    params: Vec<(String, Option<String>)>,
    /// The module node whose names the body uses.
    node: usize,
}

/// A parameter of a function.
struct Param {
    name: String,
    from: usize,
    to: usize,
}

/// The header of a function: `name<..>(params) -> ret`.
struct FnHeader {
    params: Vec<Param>,
    has_self: bool,
    /// The tokens inside the parentheses.
    params_range: (usize, usize),
    ret: Option<(usize, usize)>,
}

/// How a function sits in its owner.
struct FnPlace {
    visibility: Visibility,
    /// The trait of the `impl Trait for Type` block it is in.
    trait_impl: Option<String>,
    /// The simple name of its type; `None` for a free function.
    type_name: Option<String>,
    /// It is an entry point (`main`, a public function of the library root).
    entry: bool,
}

struct Builder<'r> {
    reader: &'r RustReader<'r>,
    docs: &'r [(usize, usize)],
    place: &'r CratePlace,
    nodes: Vec<ModuleNode>,
    owners: Vec<Owner>,
    by_name: HashMap<String, usize>,
    /// The summary of the file's own `//!` doc.
    module_doc: String,
}

/// Builds the parsed file from the tokens of one Rust file.
pub(super) fn build(
    source: &str,
    lexed: &RustLexed<'_>,
    place: &CratePlace,
    project: &Project,
) -> ParsedFile {
    let reader = RustReader::new(source, &lexed.tokens);
    let crates: HashMap<String, Vec<String>> = project
        .crates
        .iter()
        .map(|(name, root)| (name.clone(), root.split('.').map(str::to_string).collect()))
        .collect();
    let module_doc = lexed
        .inner_docs
        .first()
        .map(|&(from, to)| doc_summary(&source[from..to]))
        .unwrap_or_default();
    let mut builder = Builder {
        reader: &reader,
        docs: &lexed.docs,
        place,
        nodes: Vec::new(),
        owners: Vec::new(),
        by_name: HashMap::new(),
        module_doc: module_doc.clone(),
    };
    let top = reader.items(0, reader.toks.len());
    builder.collect(top, place.module.clone(), &crates);
    builder.declare_types();
    builder.add_impls();
    builder.add_free_items();
    builder.scan_bodies();
    builder.mark_subcommand_handlers();
    let imports = builder.imports();
    ParsedFile {
        package: place.module.join("."),
        imports,
        types: builder.into_decls(),
        lines: source.lines().count(),
        package_summary: module_doc,
        language: Language::Rust,
        routes: Vec::new(),
    }
}

impl<'r> Builder<'r> {
    // ----- pass 1: modules -----

    /// Records the module made of `items` and, recursively, its inline modules.
    fn collect(
        &mut self,
        items: Vec<Item>,
        module: Vec<String>,
        crates: &HashMap<String, Vec<String>>,
    ) {
        let reader = self.reader;
        let items: Vec<Item> = items.into_iter().filter(|it| !it.is_test(reader)).collect();
        let mut scope = ModuleScope {
            module: module.clone(),
            crate_root: self.place.crate_root.clone(),
            crates: crates.clone(),
            ..ModuleScope::default()
        };
        let mut inline = Vec::new();
        for item in &items {
            let name = item.name.clone();
            match item.kind {
                ItemKind::Mod => {
                    scope.modules.insert(name.clone());
                    if let Some((from, to)) = item.body {
                        inline.push((reader.items(from, to), name));
                    }
                }
                ItemKind::Struct | ItemKind::Enum | ItemKind::Union | ItemKind::Trait => {
                    scope.types.insert(name);
                }
                ItemKind::Fn => {
                    scope.functions.insert(name);
                }
                ItemKind::Const | ItemKind::Static => {
                    scope.values.insert(name);
                }
                ItemKind::Other if !name.is_empty() => {
                    scope.types.insert(name);
                }
                _ => {}
            }
        }
        let top = self.nodes.is_empty();
        if top && self.place.binary_root && module != self.place.crate_root {
            let own: HashSet<String> = scope
                .types
                .iter()
                .chain(&scope.functions)
                .chain(&scope.modules)
                .chain(&scope.values)
                .cloned()
                .collect();
            scope.binary_items = Some(own);
        }
        for item in items.iter().filter(|it| it.kind == ItemKind::Use) {
            scope.add_use(&paths::read_use(reader, item.keyword, item.end));
        }
        self.nodes.push(ModuleNode { scope, items });
        for (child_items, name) in inline {
            let mut child = module.clone();
            child.push(name);
            self.collect(child_items, child, crates);
        }
    }

    /// The package of types declared in node `n`, when it is not the file's own.
    fn package_override(&self, n: usize) -> Option<String> {
        (n > 0).then(|| self.nodes[n].scope.module.join("."))
    }

    fn add_owner(&mut self, owner: Owner) -> usize {
        let at = self.owners.len();
        self.by_name.insert(owner.name.clone(), at);
        self.owners.push(owner);
        at
    }

    /// The class that holds the free functions of node `n`, made the first time it is needed.
    fn module_owner(&mut self, n: usize) -> usize {
        let module = self.nodes[n].scope.module.clone();
        let name = join_segments(&functions_class_of(&module));
        if let Some(&at) = self.by_name.get(&name) {
            return at;
        }
        let decl = TypeDecl {
            name: module.last().cloned().unwrap_or_default(),
            kind: ClassType::Module,
            summary: if n == 0 {
                self.module_doc.clone()
            } else {
                String::new()
            },
            package: self.package_override(n),
            ..TypeDecl::default()
        };
        self.add_owner(Owner {
            decl,
            name,
            self_type: None,
            fields: HashMap::new(),
            bodies: Vec::new(),
            spans: Vec::new(),
        })
    }

    // ----- small helpers -----

    /// The summary of the doc comment before `item` (between the previous token and the item's
    /// keyword, so a doc after the attributes counts too).
    fn doc(&self, item: &Item) -> String {
        let reader = self.reader;
        let previous_end = item.start.checked_sub(1).map_or(0, |k| reader.toks[k].end);
        let until = reader
            .toks
            .get(item.keyword)
            .map_or(reader.src.len(), |t| t.start);
        self.docs
            .iter()
            .find(|&&(from, to)| from >= previous_end && to <= until)
            .map(|&(from, to)| doc_summary(&reader.src[from..to]))
            .unwrap_or_default()
    }

    /// How many lines the item spans.
    fn lines(&self, item: &Item) -> usize {
        let first = self.reader.line_of(item.start);
        let last = self
            .reader
            .line_of(item.end.saturating_sub(1).max(item.start));
        last - first + 1
    }

    /// The type names in the tokens `from..to`, as references with `relation`.
    fn type_refs(
        &self,
        n: usize,
        from: usize,
        to: usize,
        self_type: Option<&str>,
        relation: Relation,
    ) -> Vec<TypeRef> {
        paths::type_names(self.reader, &self.nodes[n].scope, from, to, self_type)
            .into_iter()
            .map(|name| TypeRef { name, relation })
            .collect()
    }

    // ----- pass 2: types -----

    fn declare_types(&mut self) {
        for n in 0..self.nodes.len() {
            let items = self.nodes[n].items.clone();
            for item in &items {
                if matches!(
                    item.kind,
                    ItemKind::Struct | ItemKind::Enum | ItemKind::Union | ItemKind::Trait
                ) {
                    self.declare_type(item, n);
                }
            }
        }
    }

    fn declare_type(&mut self, item: &Item, n: usize) {
        let reader = self.reader;
        let mut path = self.nodes[n].scope.module.clone();
        path.push(item.name.clone());
        let name = join_segments(&path);
        let decl = TypeDecl {
            name: item.name.clone(),
            kind: match item.kind {
                ItemKind::Enum => ClassType::Enum,
                ItemKind::Trait => ClassType::Interface,
                _ => ClassType::Class,
            },
            annotations: reader.annotations(&item.attrs),
            supertypes: item.derives(reader),
            summary: self.doc(item),
            package: self.package_override(n),
            lines: self.lines(item),
            ..TypeDecl::default()
        };
        let at = self.add_owner(Owner {
            decl,
            name: name.clone(),
            self_type: Some(name.clone()),
            fields: HashMap::new(),
            bodies: Vec::new(),
            spans: vec![(item.start, item.end)],
        });
        match item.kind {
            ItemKind::Struct | ItemKind::Union => {
                if let Some((from, to)) = item.body {
                    for part in split_top(reader, from, to) {
                        self.add_field(at, n, part, None);
                    }
                }
                if let Some((from, to)) = item.tuple {
                    for (index, part) in split_top(reader, from, to).into_iter().enumerate() {
                        self.add_field(at, n, part, Some(index));
                    }
                }
            }
            ItemKind::Enum => {
                if let Some((from, to)) = item.body {
                    // What the variants carry is held by the enum; the variant names are not types.
                    for (start, end) in split_top(reader, from, to) {
                        let (_, variant) = reader.attributes(start);
                        let refs =
                            self.type_refs(n, variant + 1, end, Some(&name), Relation::Holds);
                        self.owners[at].decl.refs.extend(refs);
                    }
                }
            }
            _ => self.declare_trait(item, n, at, &name),
        }
    }

    /// A field of a struct: `name: Type` in braces, or `Type` at `index` in a tuple struct.
    fn add_field(&mut self, owner: usize, n: usize, part: (usize, usize), index: Option<usize>) {
        let reader = self.reader;
        let (attrs, k) = reader.attributes(part.0);
        let (visibility, k) = reader.visibility(k);
        let (name, from) = match index {
            Some(index) => (index.to_string(), k),
            None => {
                let Some(name) = reader.ident(k) else { return };
                if !reader.is_sym(k + 1, ':') {
                    return;
                }
                (name.to_string(), k + 2)
            }
        };
        let to = part.1;
        let self_type = self.owners[owner].self_type.clone();
        let refs = self.type_refs(n, from, to, self_type.as_deref(), Relation::Holds);
        let head = paths::type_head(reader, &self.nodes[n].scope, from, to, self_type.as_deref());
        let owner = &mut self.owners[owner];
        owner.decl.refs.extend(refs);
        owner.fields.insert(name.clone(), head);
        owner.decl.fields.push(Field {
            name,
            type_name: reader.text(from, to),
            visibility,
            annotations: reader.annotations(&attrs),
            ..Field::default()
        });
    }

    /// The supertraits and the items of a trait.
    fn declare_trait(&mut self, item: &Item, n: usize, at: usize, name: &str) {
        let reader = self.reader;
        let mut k = item.keyword + 2;
        if reader.is_sym(k, '<') {
            k = reader.skip_angle(k);
        }
        let header_end = item
            .body
            .map_or(item.end.saturating_sub(1), |(from, _)| from - 1);
        if reader.is_sym(k, ':') {
            let bounds_end = (k..header_end)
                .find(|&j| reader.is_word(j, "where"))
                .unwrap_or(header_end);
            let refs = self.type_refs(n, k + 1, bounds_end, Some(name), Relation::Extends);
            let supers = paths_last_segments(reader, k + 1, bounds_end);
            let owner = &mut self.owners[at];
            owner.decl.refs.extend(refs);
            owner.decl.supertypes.extend(supers);
        }
        let Some((from, to)) = item.body else { return };
        let place = || FnPlace {
            visibility: item.visibility,
            trait_impl: None,
            type_name: Some(item.name.clone()),
            entry: false,
        };
        for member in reader.items(from, to) {
            if member.is_test(reader) {
                continue;
            }
            match member.kind {
                ItemKind::Fn => self.add_method(at, &member, n, place()),
                ItemKind::Const => self.add_value(at, &member, n),
                _ => {}
            }
        }
    }

    // ----- pass 3: impl blocks -----

    fn add_impls(&mut self) {
        for n in 0..self.nodes.len() {
            let items = self.nodes[n].items.clone();
            for item in items.iter().filter(|it| it.kind == ItemKind::Impl) {
                self.add_impl(item, n);
            }
        }
    }

    /// The type named at `k` in an `impl` header: its path segments and the index after it.
    fn impl_type(&self, mut k: usize) -> (Vec<&'r str>, usize) {
        let reader = self.reader;
        while reader.is_sym(k, '&') || matches!(reader.ident(k), Some("mut" | "dyn")) {
            k += 1;
        }
        let Some(path) = read_path(reader, k, reader.toks.len()) else {
            return (Vec::new(), k + 1);
        };
        let mut end = path.end;
        if reader.is_sym(end, '<') {
            end = reader.skip_angle(end);
        }
        (path.segments, end)
    }

    fn add_impl(&mut self, item: &Item, n: usize) {
        let reader = self.reader;
        let Some((from, to)) = item.body else { return };
        let mut k = item.keyword + 1;
        if reader.is_sym(k, '<') {
            k = reader.skip_angle(k);
        }
        if reader.is_sym(k, '!') {
            k += 1;
        }
        let (first, after) = self.impl_type(k);
        let (trait_path, self_path) = if reader.is_word(after, "for") {
            (Some(first), self.impl_type(after + 1).0)
        } else {
            (None, first)
        };
        let scope = &self.nodes[n].scope;
        let Some(target) = type_name_of(scope, &self_path, None) else {
            return; // a type from outside the project
        };
        let trait_ref = trait_path
            .as_ref()
            .and_then(|segments| type_name_of(scope, segments, Some(&target)));
        let trait_name = trait_path
            .as_ref()
            .and_then(|segments| segments.last())
            .map(|s| s.to_string());
        let at = match self.by_name.get(&target) {
            Some(&at) => at,
            None => {
                let decl = TypeDecl {
                    name: target.rsplit("::").next().unwrap_or(&target).to_string(),
                    target: Some(target.clone()),
                    ..TypeDecl::default()
                };
                self.add_owner(Owner {
                    decl,
                    name: target.clone(),
                    self_type: Some(target.clone()),
                    fields: HashMap::new(),
                    bodies: Vec::new(),
                    spans: Vec::new(),
                })
            }
        };
        let lines = self.lines(item);
        {
            let owner = &mut self.owners[at];
            owner.decl.lines += lines;
            owner.spans.push((item.start, item.end));
            if let Some(name) = &trait_name {
                owner.decl.supertypes.push(name.clone());
            }
            if let Some(name) = trait_ref {
                owner.decl.refs.push(TypeRef {
                    name,
                    relation: Relation::Implements,
                });
            }
        }
        let type_name = self.owners[at].decl.name.clone();
        for member in reader.items(from, to) {
            if member.is_test(reader) {
                continue;
            }
            match member.kind {
                ItemKind::Fn => {
                    let place = FnPlace {
                        visibility: if trait_name.is_some() {
                            Visibility::Public
                        } else {
                            member.visibility
                        },
                        trait_impl: trait_name.clone(),
                        type_name: Some(type_name.clone()),
                        entry: false,
                    };
                    self.add_method(at, &member, n, place);
                }
                ItemKind::Const => self.add_value(at, &member, n),
                _ => {}
            }
        }
    }

    // ----- pass 4: free functions, constants and statics -----

    fn add_free_items(&mut self) {
        for n in 0..self.nodes.len() {
            let items = self.nodes[n].items.clone();
            for item in &items {
                match item.kind {
                    ItemKind::Fn => {
                        let at = self.module_owner(n);
                        let entry = n == 0
                            && ((self.place.binary_root && item.name == "main")
                                || (self.place.library_root
                                    && item.visibility == Visibility::Public));
                        let place = FnPlace {
                            visibility: item.visibility,
                            trait_impl: None,
                            type_name: None,
                            entry,
                        };
                        self.add_method(at, item, n, place);
                        self.owners[at].decl.lines += self.lines(item);
                        self.owners[at].spans.push((item.start, item.end));
                    }
                    ItemKind::Const | ItemKind::Static => {
                        let at = self.module_owner(n);
                        self.add_value(at, item, n);
                        self.owners[at].decl.lines += self.lines(item);
                        self.owners[at].spans.push((item.start, item.end));
                    }
                    _ => {}
                }
            }
        }
    }

    /// A `const` or `static` as a field of `owner`: static, and final unless `static mut`.
    fn add_value(&mut self, owner: usize, item: &Item, n: usize) {
        let reader = self.reader;
        let mutable = reader.is_word(item.keyword + 1, "mut");
        let name_at = item.keyword + if mutable { 2 } else { 1 };
        if !reader.is_sym(name_at + 1, ':') {
            return;
        }
        let from = name_at + 2;
        let to = (from..item.end)
            .find(|&k| reader.is_sym(k, '=') || reader.is_sym(k, ';'))
            .unwrap_or(item.end);
        let self_type = self.owners[owner].self_type.clone();
        let refs = self.type_refs(n, from, to, self_type.as_deref(), Relation::Holds);
        let owner = &mut self.owners[owner];
        owner.decl.refs.extend(refs);
        owner.decl.fields.push(Field {
            name: item.name.clone(),
            type_name: reader.text(from, to),
            visibility: item.visibility,
            is_static: true,
            is_final: item.kind == ItemKind::Const || !mutable,
            annotations: reader.annotations(&item.attrs),
            ..Field::default()
        });
    }

    // ----- functions -----

    /// Reads the header of the function `item`.
    fn fn_header(&self, item: &Item) -> FnHeader {
        let reader = self.reader;
        let mut open = item.keyword + 2;
        if reader.is_sym(open, '<') {
            open = reader.skip_angle(open);
        }
        let mut header = FnHeader {
            params: Vec::new(),
            has_self: false,
            params_range: (open, open),
            ret: None,
        };
        if !reader.is_sym(open, '(') {
            return header;
        }
        let close = reader.skip_balanced(open, '(', ')');
        header.params_range = (open + 1, close.saturating_sub(1).max(open + 1));
        let header_end = item
            .body
            .map_or(item.end.saturating_sub(1), |(from, _)| from - 1);
        if reader.is_sym(close, '-') && reader.is_sym(close + 1, '>') {
            let from = close + 2;
            let to = (from..header_end)
                .find(|&k| reader.is_word(k, "where"))
                .unwrap_or(header_end);
            header.ret = Some((from, to));
        }
        for (from, to) in split_top(reader, header.params_range.0, header.params_range.1) {
            let (_, from) = reader.attributes(from);
            let colon = (from..to).find(|&k| {
                reader.is_sym(k, ':') && !reader.is_path_sep(k) && !reader.after_path_sep(k + 1)
            });
            let pattern_end = colon.unwrap_or(to);
            let receiver = (from..pattern_end).any(|k| reader.is_word(k, "self"))
                && (from..pattern_end).all(|k| {
                    reader.is_sym(k, '&') || matches!(reader.ident(k), Some("mut" | "self"))
                });
            if receiver {
                header.has_self = true;
                continue;
            }
            let Some(colon) = colon else { continue };
            let name = (from..colon)
                .rev()
                .filter_map(|k| reader.ident(k))
                .find(|w| !matches!(*w, "mut" | "ref"))
                .unwrap_or("_");
            header.params.push(Param {
                name: name.to_string(),
                from: colon + 1,
                to,
            });
        }
        header
    }

    /// Adds the function `item` as a method of `owner`.
    fn add_method(&mut self, owner: usize, item: &Item, n: usize, place: FnPlace) {
        let reader = self.reader;
        let header = self.fn_header(item);
        let self_type = self.owners[owner].self_type.clone();
        let self_type = self_type.as_deref();
        let scope = &self.nodes[n].scope;
        let mut refs = Vec::new();
        let mut params = Vec::new();
        let mut types = Vec::new();
        for p in &header.params {
            refs.extend(self.type_refs(n, p.from, p.to, self_type, Relation::Takes));
            params.push((
                p.name.clone(),
                paths::type_head(reader, scope, p.from, p.to, self_type),
            ));
            types.push(reader.text(p.from, p.to));
        }
        let ret_text = header
            .ret
            .map(|(from, to)| reader.text(from, to))
            .unwrap_or_default();
        if let Some((from, to)) = header.ret {
            refs.extend(self.type_refs(n, from, to, self_type, Relation::Returns));
        }
        let name = item.name.clone();
        let signature = format!(
            "{name}({}){}",
            reader.text(header.params_range.0, header.params_range.1),
            if ret_text.is_empty() {
                String::new()
            } else {
                format!(" -> {ret_text}")
            }
        );
        let prefix = place
            .trait_impl
            .as_ref()
            .map(|t| format!("{t}::"))
            .unwrap_or_default();
        let kind = preset_kind(
            &name,
            header.has_self,
            &place,
            header.ret.map(|(from, to)| {
                (from..to)
                    .filter_map(|k| reader.ident(k))
                    .collect::<Vec<_>>()
            }),
        );
        let line = reader.line_of(item.start);
        let method = MethodDecl {
            name: name.clone(),
            signature,
            kind,
            summary: self.doc(item),
            visibility: place.visibility,
            is_static: !header.has_self,
            is_abstract: item.body.is_none(),
            annotations: reader.annotations(&item.attrs),
            return_type: ret_text,
            line,
            lines: self.lines(item),
            key: format!("{prefix}{name}({})", types.join(",")),
            text: reader.text(item.start, item.end),
            ..MethodDecl::default()
        };
        let owner = &mut self.owners[owner];
        owner.decl.refs.extend(refs);
        let index = owner.decl.methods.len();
        owner.decl.methods.push(method);
        if let Some((from, to)) = item.body {
            owner.bodies.push(Body {
                method: index,
                from: from - 1,
                to: to + 1,
                params,
                node: n,
            });
        }
    }

    // ----- pass 5: bodies -----

    fn scan_bodies(&mut self) {
        for o in 0..self.owners.len() {
            let found: Vec<(usize, BodyFacts)> = {
                let owner = &self.owners[o];
                let methods: HashSet<String> =
                    owner.decl.methods.iter().map(|m| m.name.clone()).collect();
                owner
                    .bodies
                    .iter()
                    .map(|body| {
                        let ctx = BodyCtx {
                            scope: &self.nodes[body.node].scope,
                            self_type: owner.self_type.as_deref(),
                            owner: &owner.name,
                            owner_methods: &methods,
                            fields: &owner.fields,
                            method: &owner.decl.methods[body.method].name,
                            params: &body.params,
                        };
                        (
                            body.method,
                            body::scan(self.reader, &ctx, body.from, body.to),
                        )
                    })
                    .collect()
            };
            let decl = &mut self.owners[o].decl;
            let mut seen: HashMap<(String, String), usize> = HashMap::new();
            for (index, facts) in found {
                let caller = decl.methods[index].name.clone();
                let method = &mut decl.methods[index];
                method.complexity = facts.complexity;
                for (name, looping) in &facts.own {
                    add_once(&mut method.calls_self, name);
                    if *looping {
                        add_once(&mut method.calls_self_in_loop, name);
                    }
                }
                for (target, called, looping) in facts.calls {
                    let key = (target.clone(), called.clone());
                    let at = *seen.entry(key).or_insert_with(|| {
                        decl.calls.push(CallRef {
                            type_name: target,
                            method: called,
                            callers: Vec::new(),
                            in_loop: Vec::new(),
                        });
                        decl.calls.len() - 1
                    });
                    add_once(&mut decl.calls[at].callers, &caller);
                    if looping {
                        add_once(&mut decl.calls[at].in_loop, &caller);
                    }
                }
                decl.refs
                    .extend(facts.creates.into_iter().map(|name| TypeRef {
                        name,
                        relation: Relation::Creates,
                    }));
                decl.loose.extend(facts.loose);
            }
        }
    }

    /// In a binary root, a free function called from a `match` arm on a clap `Subcommand` enum
    /// (`Command::Diff { .. } => run_diff(..)`) handles that subcommand: an entry point.
    fn mark_subcommand_handlers(&mut self) {
        if !self.place.binary_root || self.nodes.is_empty() {
            return;
        }
        let reader = self.reader;
        let commands: HashSet<&str> = self.nodes[0]
            .items
            .iter()
            .filter(|it| {
                it.kind == ItemKind::Enum && it.derives(reader).iter().any(|d| d == "Subcommand")
            })
            .map(|it| it.name.as_str())
            .collect();
        let name = join_segments(&functions_class_of(&self.nodes[0].scope.module));
        let (Some(&at), false) = (self.by_name.get(&name), commands.is_empty()) else {
            return;
        };
        let functions = &self.nodes[0].scope.functions;
        let mut handlers = HashSet::new();
        for body in &self.owners[at].bodies {
            let mut k = body.from;
            while k < body.to {
                let variant = reader.ident(k).is_some_and(|w| commands.contains(w))
                    && reader.is_path_sep(k + 1);
                if !variant {
                    k += 1;
                    continue;
                }
                let arrow =
                    (k..body.to).find(|&j| reader.is_sym(j, '=') && reader.is_sym(j + 1, '>'));
                let Some(arrow) = arrow else { break };
                let is_handler = |j: usize| {
                    reader.is_sym(j + 1, '(')
                        && !reader.after_dot(j)
                        && !reader.after_path_sep(j)
                        && reader.ident(j).is_some_and(|w| functions.contains(w))
                };
                // The first such call in the arm's block, or the arm's whole expression.
                let handler = if reader.is_sym(arrow + 2, '{') {
                    let end = reader.skip_balanced(arrow + 2, '{', '}');
                    (arrow + 3..end).find(|&j| is_handler(j))
                } else {
                    Some(arrow + 2).filter(|&j| is_handler(j))
                };
                if let Some(word) = handler.and_then(|j| reader.ident(j)) {
                    handlers.insert(word.to_string());
                }
                k = arrow + 2;
            }
        }
        for method in &mut self.owners[at].decl.methods {
            if handlers.contains(&method.name) {
                method.kind = MethodKind::Endpoint;
            }
        }
    }

    // ----- output -----

    /// The project paths the file imports, sorted, for the assembly step's name lookup.
    fn imports(&self) -> Vec<Import> {
        let mut imports: Vec<Import> = Vec::new();
        for node in &self.nodes {
            for target in node.scope.uses.values().flatten() {
                imports.push(Import {
                    path: target.join("."),
                    is_static: false,
                    wildcard: false,
                });
            }
            for glob in &node.scope.globs {
                imports.push(Import {
                    path: glob.join("."),
                    is_static: false,
                    wildcard: true,
                });
            }
        }
        imports.sort_by(|a, b| (&a.path, a.wildcard).cmp(&(&b.path, b.wildcard)));
        imports.dedup();
        imports
    }

    /// The declarations, leaving out module classes that hold nothing.
    fn into_decls(self) -> Vec<TypeDecl> {
        let reader = self.reader;
        let nodes = self.nodes;
        // An owner's package names the inline module it was declared in; the file's own module
        // is node 0.
        let node_of = |package: Option<&str>| {
            package
                .and_then(|p| nodes.iter().position(|n| n.scope.module.join(".") == p))
                .unwrap_or(0)
        };
        let scopes: Vec<&ModuleScope> = nodes.iter().map(|n| &n.scope).collect();
        let externals = super::externals::by_owner(
            reader,
            &scopes,
            self.owners
                .iter()
                .map(|o| (node_of(o.decl.package.as_deref()), o.spans.as_slice())),
        );
        self.owners
            .into_iter()
            .zip(externals)
            .map(|(owner, externals)| {
                let mut decl = owner.decl;
                decl.externals = externals;
                let texts: Vec<String> = owner
                    .spans
                    .iter()
                    .map(|&(from, to)| reader.text(from, to))
                    .collect();
                decl.digest = digest(&texts.join(
                    "
",
                ));
                decl
            })
            .filter(|decl| {
                decl.kind != ClassType::Module
                    || !decl.methods.is_empty()
                    || !decl.fields.is_empty()
            })
            .collect()
    }
}

/// The kind a function's place and name already decide; the rest is decided once the whole
/// class is known (see `merge::method_kind`). First match wins: entry point, constructor (`new`),
/// override (in an `impl Trait for Type` block), factory (an associated function named `from_*`,
/// `with_*` or `default`, or that returns `Self` or the type).
fn preset_kind(
    name: &str,
    has_self: bool,
    place: &FnPlace,
    ret_words: Option<Vec<&str>>,
) -> MethodKind {
    if place.entry {
        return MethodKind::Endpoint;
    }
    let Some(type_name) = &place.type_name else {
        return MethodKind::Operation;
    };
    if !has_self && name == "new" {
        return MethodKind::Constructor;
    }
    if place.trait_impl.is_some() {
        return MethodKind::Override;
    }
    let returns_self = ret_words
        .unwrap_or_default()
        .iter()
        .any(|w| *w == "Self" || *w == type_name);
    let factory_name = name.starts_with("from_") || name.starts_with("with_") || name == "default";
    if !has_self && (factory_name || returns_self) {
        MethodKind::Factory
    } else {
        MethodKind::Operation
    }
}

/// The last segment of each path in the tokens `from..to` (the names of supertraits).
fn paths_last_segments(reader: &RustReader<'_>, from: usize, to: usize) -> Vec<String> {
    let mut names = Vec::new();
    let mut k = from;
    while k < to {
        if reader.ident(k).is_some() && !reader.after_path_sep(k) {
            if let Some(path) = read_path(reader, k, to) {
                let last = path.segments[path.segments.len() - 1];
                if paths::is_type_name(last) {
                    names.push(last.to_string());
                }
                k = path.end.max(k + 1);
                continue;
            }
        }
        k += 1;
    }
    names
}
