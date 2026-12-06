//! What every TypeScript file of the project declares and exports, learnt before any file is
//! parsed, and the resolution of imports to project files and their declarations.
//!
//! An import names a file (`@/stores/actions`, `./Foo.vue`) and a name in it. To link the
//! importing code to the right class, the reader must know what that name is in that file: a
//! class or interface of its own (`ApiError`), a member of the file's class (a function, a
//! constant, a store), the component itself (the default export of a `.vue`), or a name the
//! file only re-exports from another file (an `index.ts`). [`index`] records this for every
//! file, and [`Resolver`] follows imports through it.

use super::body;
use super::lexer;
use super::reader::TsReader;
use super::script::{self, Decl, Imported, Stmt};
use super::{placement, sfc};
use crate::extract::contract::Project;
use crate::extract::syntax::cursor::TokenCursor;
use std::collections::{BTreeMap, BTreeSet};

/// What one file declares and exports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileExports {
    /// The full name of the file's own class: the component, or the class of a `.ts` file.
    pub node: String,
    /// The file is a Vue component.
    pub is_vue: bool,
    /// The classes, interfaces, object type aliases and enums that are classes of their own:
    /// name to full name.
    pub types: BTreeMap<String, String>,
    /// The top-level functions and variables of a `.ts` file (members of its class).
    pub members: BTreeSet<String>,
    /// The members whose value is a Pinia store (`useXStore = defineStore(...)`).
    pub stores: BTreeSet<String>,
    /// The names that functions and stores hand out (`return { a, b: c }`), by function or
    /// store: key to the local name behind it.
    pub returns: BTreeMap<String, Vec<(String, String)>>,
    /// The local name behind the default export (`export default router`), if any.
    pub default: Option<String>,
    /// `export { a as b }`: exported name to local name.
    pub aliases: BTreeMap<String, String>,
    /// Re-exports, with the path of the file they come from: `(path, names)`, `names` being
    /// `(exported, imported)` pairs, or `None` for `export *`.
    pub reexports: Vec<(String, ReExported)>,
    /// Functions that send an HTTP request to a path given as their first parameter.
    pub wrappers: BTreeMap<String, body::Wrapper>,
    /// Top-level string constants (`const API_BASE = '/api'`): name to value.
    pub strings: BTreeMap<String, String>,
    /// HTTP client instances (`const http = axios.create({ baseURL: '/api' })`): name to base
    /// URL.
    pub clients: BTreeMap<String, String>,
}

/// The names a re-export passes on: `(exported, imported)` pairs, or `None` for `export *`.
pub type ReExported = Option<Vec<(String, String)>>;

/// What an imported name turns out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A class of its own: a component, a class, an interface, an enum.
    Class(String),
    /// A member of a file's class: `(class, member)`.
    Member(String, String),
    /// A whole file, imported as a namespace (`import * as api`): its class and exports.
    Module(String, String),
    /// A package from `node_modules`, by name (`vue`, `@vue-flow/core`).
    External(String),
}

/// Reads every source file once and gives what each exports, by path.
pub fn index(sources: &[(String, String)], project: &Project) -> BTreeMap<String, FileExports> {
    let mut found = BTreeMap::new();
    for (path, text) in sources {
        found.insert(path.clone(), file_exports(path, text, project));
    }
    name_repeated_types(&mut found);
    found
}

/// Gives a type whose full name another file also takes (for its own class or for one of its
/// types, such as `ApiError` in both `api/index.ts` and `api/epic.ts`) a full name after its
/// file: the file's class followed by the type's name (`frontend.api.epic.ApiError`). Names that
/// only one file takes are left as they are.
fn name_repeated_types(found: &mut BTreeMap<String, FileExports>) {
    let mut takers: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for (path, file) in found.iter() {
        if file.is_vue || !file.members.is_empty() {
            takers.entry(file.node.clone()).or_default().insert(path);
        }
        for fqn in file.types.values() {
            takers.entry(fqn.clone()).or_default().insert(path);
        }
    }
    let repeated: BTreeSet<String> = takers
        .into_iter()
        .filter(|(_, paths)| paths.len() > 1)
        .map(|(fqn, _)| fqn)
        .collect();
    for file in found.values_mut() {
        for (name, fqn) in file.types.iter_mut() {
            if repeated.contains(fqn.as_str()) {
                *fqn = format!("{}.{name}", file.node);
            }
        }
    }
}

/// The script of a source file: the text to lex (a masked copy for a `.vue` file) and the
/// token ranges of its script blocks are found by the caller.
pub(super) fn script_text(path: &str, text: &str) -> String {
    if path.ends_with(".vue") {
        let parts = sfc::split(text);
        let blocks: Vec<&sfc::Block> = parts.scripts.iter().collect();
        sfc::mask(text, &blocks)
    } else {
        text.to_string()
    }
}

/// What the file at `path` exports.
fn file_exports(path: &str, text: &str, project: &Project) -> FileExports {
    let place = placement(path);
    let mut out = FileExports {
        node: place.fqn(),
        is_vue: path.ends_with(".vue"),
        ..FileExports::default()
    };
    let code = script_text(path, text);
    let lexed = lexer::lex(&code);
    let r = TsReader::new(&code, &lexed.tokens);
    let stmts = script::read(&r, &lexed.docs, 0, r.len());
    for stmt in &stmts {
        record(&r, stmt, &place.package, path, project, &mut out);
    }
    out.wrappers = body::find_wrappers(&r, &stmts, &out.strings);
    out
}

/// Records what one statement declares or exports.
fn record(
    r: &TsReader<'_>,
    stmt: &Stmt,
    package: &str,
    path: &str,
    project: &Project,
    out: &mut FileExports,
) {
    let is_vue = out.is_vue;
    match &stmt.decl {
        Decl::Class { name, .. } | Decl::Interface { name, .. } | Decl::Enum { name }
            if !is_vue =>
        {
            out.types.insert(name.clone(), format!("{package}.{name}"));
        }
        Decl::TypeAlias { name, value } if !is_vue && super::build::alias_is_class(r, *value) => {
            out.types.insert(name.clone(), format!("{package}.{name}"));
        }
        Decl::Function { name, func } => {
            out.members.insert(name.clone());
            if func.block {
                let returned = script::returned_names(r, func.body);
                if !returned.is_empty() {
                    out.returns.insert(name.clone(), returned);
                }
            }
            if stmt.default {
                out.default = Some(name.clone());
            }
        }
        Decl::Var { names, init, .. } => {
            for name in names {
                out.members.insert(name.local.clone());
            }
            let (Some(first), Some((a, b))) = (names.first(), *init) else {
                return;
            };
            if let Some(value) = r.string_value(a).filter(|_| b == a + 1) {
                out.strings.insert(first.local.clone(), value);
            }
            if let Some(base) = body::client_definition(r, a, b, &out.strings) {
                out.clients.insert(first.local.clone(), base);
            }
            if let Some(returned) = body::store_definition(r, a, b) {
                out.stores.insert(first.local.clone());
                out.returns.insert(first.local.clone(), returned);
            }
        }
        Decl::DefaultExpr((a, b)) if *b == *a + 1 => {
            out.default = r.ident(*a).map(str::to_string);
        }
        Decl::ExportNames(pairs) => {
            for (local, exported) in pairs {
                if exported == "default" {
                    out.default = Some(local.clone());
                } else {
                    out.aliases.insert(exported.clone(), local.clone());
                }
            }
        }
        Decl::ReExport(re) => {
            if let Some(target) = resolve_path(path, &re.source, project) {
                out.reexports.push((target, re.names.clone()));
            }
        }
        _ => {}
    }
}

/// The project file an import specifier names, seen from the file at `from`: through an alias
/// (`@/x`), or relative (`./x`, `../x`), trying the extensions `.ts`, `.vue`, `.js` and the
/// `index` files of a folder. `None` for a package (`vue`) or a file that is not there.
pub fn resolve_path(from: &str, spec: &str, project: &Project) -> Option<String> {
    let base = if spec.starts_with("./") || spec.starts_with("../") || spec == "." {
        let dir = from.rsplit_once('/').map_or("", |(dir, _)| dir);
        resolve_dots(&format!("{dir}/{spec}"))
    } else {
        alias_target(from, spec, project)?
    };
    let stem = base.strip_suffix(".js").unwrap_or(&base);
    let candidates = [
        base.clone(),
        format!("{stem}.ts"),
        format!("{base}.ts"),
        format!("{base}.vue"),
        format!("{base}.js"),
        format!("{base}/index.ts"),
        format!("{base}/index.js"),
    ];
    candidates.into_iter().find(|c| project.paths.contains(c))
}

/// The path an aliased specifier stands for, seen from the file at `from`. An alias is stored as
/// the folder of its `tsconfig.json` followed by its prefix (`frontend/@/`). Without an alias
/// from a `tsconfig.json`, `@/` stands for the front end's `src/`.
fn alias_target(from: &str, spec: &str, project: &Project) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for (key, target) in &project.aliases {
        let (dir, prefix) = key.split_once('\t').unwrap_or(("", key));
        if !from.starts_with(dir) || !spec.starts_with(prefix) {
            continue;
        }
        let rest = &spec[prefix.len()..];
        if best.as_ref().is_none_or(|(len, _)| prefix.len() > *len) {
            best = Some((prefix.len(), resolve_dots(&format!("{target}{rest}"))));
        }
    }
    if let Some((_, path)) = best {
        return Some(path);
    }
    let rest = spec.strip_prefix("@/")?;
    Some(format!("{}src/{rest}", placement(from).dir))
}

/// Resolves `.` and `..` in a path.
fn resolve_dots(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// The package name of a bare specifier: `@scope/name` or `name`, without a sub-path.
pub fn package_name(spec: &str) -> String {
    let mut parts = spec.split('/');
    let first = parts.next().unwrap_or("");
    if first.starts_with('@') {
        format!("{first}/{}", parts.next().unwrap_or(""))
    } else {
        first.to_string()
    }
}

/// Follows imports through the exports of the project.
pub struct Resolver<'p> {
    pub project: &'p Project,
    /// What each file of the project exports, by path.
    pub exports: &'p BTreeMap<String, FileExports>,
}

impl<'p> Resolver<'p> {
    /// What the name `imported` of the module `spec`, imported in the file `from`, is.
    pub fn resolve(&self, from: &str, spec: &str, imported: &Imported) -> Option<Target> {
        let Some(path) = resolve_path(from, spec, self.project) else {
            let relative = spec.starts_with('.') || spec.starts_with("@/");
            return (!relative).then(|| Target::External(package_name(spec)));
        };
        self.in_file(&path, imported, 0)
    }

    /// What `imported` is in the file at `path`, following re-exports a few levels deep.
    fn in_file(&self, path: &str, imported: &Imported, depth: usize) -> Option<Target> {
        let file = self.exports.get(path)?;
        let name = match imported {
            Imported::Namespace => {
                return Some(Target::Module(file.node.clone(), path.to_string()))
            }
            Imported::Default if file.is_vue => return Some(Target::Class(file.node.clone())),
            Imported::Default => match &file.default {
                Some(local) => local.clone(),
                None => return Some(Target::Class(file.node.clone())),
            },
            Imported::Named(name) => file
                .aliases
                .get(name)
                .cloned()
                .unwrap_or_else(|| name.clone()),
        };
        if let Some(fqn) = file.types.get(&name) {
            return Some(Target::Class(fqn.clone()));
        }
        if file.members.contains(&name) {
            return Some(Target::Member(file.node.clone(), name));
        }
        if depth > 4 {
            return None;
        }
        for (source, names) in &file.reexports {
            let next = match names {
                None => Some(Imported::Named(name.clone())),
                Some(pairs) => {
                    pairs
                        .iter()
                        .find(|(exported, _)| *exported == name)
                        .map(|(_, inner)| {
                            if inner == "*" {
                                Imported::Namespace
                            } else if inner == "default" {
                                Imported::Default
                            } else {
                                Imported::Named(inner.clone())
                            }
                        })
                }
            };
            if let Some(found) = next.and_then(|n| self.in_file(source, &n, depth + 1)) {
                return Some(found);
            }
        }
        None
    }

    /// The exports of the file whose own class is `node`.
    pub fn file_of(&self, node: &str) -> Option<&'p FileExports> {
        self.exports.values().find(|f| f.node == node)
    }

    /// What the name `name` exported by the file at `path` is (for `api.getStats()` on a
    /// namespace import).
    pub fn member_of_module(&self, path: &str, name: &str) -> Option<Target> {
        self.in_file(path, &Imported::Named(name.to_string()), 0)
    }
}
