//! Names and paths in Rust: `use` trees, and turning a path written in a module into the path
//! of a project item.
//!
//! Every project path is written from the root package of its crate, such as
//! `["crate", "extract", "Snapshot"]`. A path that leads outside the project (`std::fmt`,
//! `serde::Serialize`) resolves to nothing. The reader cannot see the other files, so a few
//! things are left to the assembly step, which knows every class: names brought in by a glob
//! (`use super::*`) and names it cannot place at all.

use super::reader::RustReader;
use crate::extract::syntax::cursor::TokenCursor;
use std::collections::{HashMap, HashSet};

/// One name brought in by a `use` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UseEntry {
    /// The name it is known by in the module (the alias after `as`, or the last segment).
    pub alias: String,
    /// The path as written, segments only.
    pub path: Vec<String>,
}

/// What one `use` declaration brings in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct UseTree {
    pub names: Vec<UseEntry>,
    /// Paths ending in `::*`, without the star.
    pub globs: Vec<Vec<String>>,
}

/// Reads the `use` declaration whose keyword is at `kw` and that ends before `end`.
pub(super) fn read_use(reader: &RustReader<'_>, kw: usize, end: usize) -> UseTree {
    let mut tree = UseTree::default();
    let mut i = kw + 1;
    if reader.is_path_sep(i) {
        i += 2;
    }
    read_tree(reader, i, end, &[], &mut tree);
    tree
}

/// Reads one use tree at `i` below `prefix`. Returns the index after it.
fn read_tree(
    reader: &RustReader<'_>,
    mut i: usize,
    end: usize,
    prefix: &[String],
    tree: &mut UseTree,
) -> usize {
    let mut path: Vec<String> = prefix.to_vec();
    while i < end {
        if reader.is_sym(i, '*') {
            tree.globs.push(path);
            return i + 1;
        }
        if reader.is_sym(i, '{') {
            let mut j = i + 1;
            while j < end && !reader.is_sym(j, '}') {
                j = read_tree(reader, j, end, &path, tree);
                if reader.is_sym(j, ',') {
                    j += 1;
                } else if !reader.is_sym(j, '}') {
                    j += 1; // something unexpected: move on
                }
            }
            return j + 1;
        }
        let Some(word) = reader.ident(i) else {
            return i;
        };
        i += 1;
        if reader.is_path_sep(i) {
            path.push(word.to_string());
            i += 2;
            continue;
        }
        // The last segment, maybe renamed. `self` inside braces names the prefix itself.
        let alias_at = (reader.is_word(i, "as")).then_some(i + 1);
        let full = if word == "self" {
            path.clone()
        } else {
            let mut full = path.clone();
            full.push(word.to_string());
            full
        };
        let alias = match alias_at.and_then(|k| reader.ident(k)) {
            Some(alias) => {
                i += 2;
                alias.to_string()
            }
            None => full.last().cloned().unwrap_or_default(),
        };
        if alias != "_" && !full.is_empty() {
            tree.names.push(UseEntry { alias, path: full });
        }
        return i;
    }
    i
}

/// What a module declares and imports: everything needed to resolve the names used in it.
#[derive(Debug, Clone, Default)]
pub(super) struct ModuleScope {
    /// The path of the module, such as `["crate", "extract"]`.
    pub module: Vec<String>,
    /// The root package of the crate the module belongs to, such as `["crate"]`.
    pub crate_root: Vec<String>,
    /// For a binary root that sits beside a library (`src/main.rs`), the items it declares
    /// itself: `crate::name` means one of them, or else a module of the crate.
    pub binary_items: Option<HashSet<String>>,
    /// Names brought in by `use`: alias to the resolved project path, or `None` for a name from
    /// outside the project.
    pub uses: HashMap<String, Option<Vec<String>>>,
    /// Project paths imported with `::*`.
    pub globs: Vec<Vec<String>>,
    /// Types (structs, enums, unions, traits, aliases) declared in the module.
    pub types: HashSet<String>,
    /// Free functions declared in the module.
    pub functions: HashSet<String>,
    /// Child modules: `mod x;` and `mod x { }`.
    pub modules: HashSet<String>,
    /// Constants and statics declared in the module.
    pub values: HashSet<String>,
    /// The names of the project's crates, to their root package path.
    pub crates: HashMap<String, Vec<String>>,
    /// Names brought in by `use` from another crate, to that crate's root as written
    /// (`Serialize` to `serde` for `use serde::Serialize`). The standard crates are left out.
    pub external_uses: HashMap<String, String>,
    /// The roots of the other crates the module imports with `::*` (`rayon` for
    /// `use rayon::prelude::*`).
    pub external_globs: Vec<String>,
}

/// Crates every Rust program has, which are no library.
pub(super) const STANDARD_CRATES: &[&str] = &["std", "core", "alloc", "proc_macro", "test"];

/// The root of a path that leads into another crate, or `None` for a path into the project or
/// a standard crate.
fn external_root(path: &[String]) -> Option<String> {
    let first = path.first()?;
    let own = matches!(first.as_str(), "crate" | "self" | "super" | "Self");
    (!own && !STANDARD_CRATES.contains(&first.as_str())).then(|| first.clone())
}

impl ModuleScope {
    /// The project path of the item a path written in this module names, or `None` when it
    /// leads outside the project or cannot be placed. `Self` is not handled here.
    pub fn resolve(&self, segments: &[&str]) -> Option<Vec<String>> {
        let (first, rest) = segments.split_first()?;
        let join = |base: Vec<String>, rest: &[&str]| {
            let mut path = base;
            path.extend(rest.iter().map(|s| s.to_string()));
            path
        };
        match *first {
            "crate" => Some(join(self.crate_relative(rest), rest)),
            "self" => self.resolve_from(self.module.clone(), rest),
            "super" => {
                let mut base = self.module.clone();
                let mut rest = rest;
                base.pop();
                while let Some((&"super", tail)) = rest.split_first() {
                    base.pop();
                    rest = tail;
                }
                (base.len() >= self.crate_root.len()).then(|| join(base, rest))
            }
            name => {
                if let Some(target) = self.uses.get(name) {
                    return target.clone().map(|base| join(base, rest));
                }
                let declared = self.modules.contains(name)
                    || self.types.contains(name)
                    || self.functions.contains(name)
                    || self.values.contains(name);
                if declared {
                    return Some(join(self.module.clone(), segments));
                }
                self.crates.get(name).map(|root| join(root.clone(), rest))
            }
        }
    }

    /// `self::rest`: the module's own items.
    fn resolve_from(&self, base: Vec<String>, rest: &[&str]) -> Option<Vec<String>> {
        let mut path = base;
        path.extend(rest.iter().map(|s| s.to_string()));
        Some(path)
    }

    /// The base of `crate::rest`: the crate root, or the binary root for one of its own items.
    fn crate_relative(&self, rest: &[&str]) -> Vec<String> {
        match (&self.binary_items, rest.first()) {
            (Some(items), Some(name)) if items.contains(*name) => self.module.clone(),
            _ => self.crate_root.clone(),
        }
    }

    /// Resolves the path of a `use` declaration. A use path starts like any other path, but an
    /// alias brought in by another `use` is not followed.
    pub fn resolve_use(&self, path: &[String]) -> Option<Vec<String>> {
        let segments: Vec<&str> = path.iter().map(String::as_str).collect();
        let first = *segments.first()?;
        if matches!(first, "crate" | "self" | "super") {
            return self.resolve(&segments);
        }
        let declared = self.modules.contains(first)
            || self.types.contains(first)
            || self.functions.contains(first)
            || self.values.contains(first);
        if declared {
            let mut full = self.module.clone();
            full.extend(path.iter().cloned());
            return Some(full);
        }
        self.crates.get(first).map(|root| {
            let mut full = root.clone();
            full.extend(path[1..].iter().cloned());
            full
        })
    }

    /// Adds the names of one `use` declaration.
    pub fn add_use(&mut self, tree: &UseTree) {
        for entry in &tree.names {
            let target = self.resolve_use(&entry.path);
            if target.is_none() {
                if let Some(root) = external_root(&entry.path) {
                    self.external_uses.insert(entry.alias.clone(), root);
                }
            }
            self.uses.insert(entry.alias.clone(), target);
        }
        for glob in &tree.globs {
            match self.resolve_use(glob) {
                Some(target) => self.globs.push(target),
                None => self.external_globs.extend(external_root(glob)),
            }
        }
    }

    /// Whether a simple name was brought in from outside the project (`use std::fmt::Display`).
    pub fn is_external(&self, name: &str) -> bool {
        matches!(self.uses.get(name), Some(None))
    }

    /// The path of the synthetic class that holds this module's free functions.
    pub fn functions_class(&self) -> Vec<String> {
        functions_class_of(&self.module)
    }
}

/// The path of the class that holds the free functions of `module`: the module path followed by
/// its own last segment (`crate::extract` gives `crate::extract::extract`).
pub(super) fn functions_class_of(module: &[String]) -> Vec<String> {
    let mut path = module.to_vec();
    if let Some(last) = module.last() {
        path.push(last.clone());
    }
    path
}

/// A name as the assembly step expects it: a resolved path joined with `::`, which it looks up
/// directly, or a bare name, which it looks up in the module and its globs.
pub(super) fn join_segments(path: &[String]) -> String {
    path.join("::")
}

/// Whether a name looks like a type (`Graph`) rather than a function or module (`read`).
pub(super) fn is_type_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_uppercase())
}

/// A path read from the tokens: its segments and the index after it.
pub(super) struct PathAt<'a> {
    pub segments: Vec<&'a str>,
    pub end: usize,
}

/// Reads `a::b::C` at `i`, skipping turbofish generics (`Vec::<u8>::new`). `None` when there
/// is no identifier at `i`.
pub(super) fn read_path<'a>(reader: &RustReader<'a>, i: usize, limit: usize) -> Option<PathAt<'a>> {
    let mut segments = vec![reader.ident(i)?];
    let mut j = i + 1;
    while j + 2 < limit + 1 && reader.is_path_sep(j) {
        let mut k = j + 2;
        if reader.is_sym(k, '<') {
            k = reader.skip_angle(k);
            if !reader.is_path_sep(k) {
                return Some(PathAt { segments, end: k });
            }
            k += 2;
        }
        match reader.ident(k) {
            Some(word) if k < limit => {
                segments.push(word);
                j = k + 1;
            }
            _ => break,
        }
    }
    Some(PathAt { segments, end: j })
}

/// Words that may sit inside a type but are never the name of one.
const TYPE_WORDS: &[&str] = &[
    "dyn", "impl", "mut", "const", "fn", "for", "where", "as", "unsafe", "extern", "self", "crate",
    "super",
];

/// The type names in the tokens `from..to` of a type (a field type, a parameter type, a return
/// type, a bound), each as a name for the assembly step. `self_type` stands for `Self`.
pub(super) fn type_names(
    reader: &RustReader<'_>,
    scope: &ModuleScope,
    from: usize,
    to: usize,
    self_type: Option<&str>,
) -> Vec<String> {
    let mut names = Vec::new();
    let mut i = from;
    while i < to {
        let starts_path = reader.ident(i).is_some() && !reader.after_path_sep(i);
        if !starts_path {
            i += 1;
            continue;
        }
        let Some(path) = read_path(reader, i, to) else {
            i += 1;
            continue;
        };
        i = path.end.max(i + 1);
        if let Some(name) = type_name_of(scope, &path.segments, self_type) {
            names.push(name);
        }
    }
    names
}

/// The name of the project type a path stands for, if it may be one. Paths whose last segment
/// is not a type name (`u8`, `fmt::Result`... are fine, `io::stdin` is not) give nothing, and so
/// do paths that lead outside the project.
pub(super) fn type_name_of(
    scope: &ModuleScope,
    segments: &[&str],
    self_type: Option<&str>,
) -> Option<String> {
    let last = *segments.last()?;
    if TYPE_WORDS.contains(&segments[0]) && segments.len() == 1 {
        return None;
    }
    if segments == ["Self"] {
        return self_type.map(str::to_string);
    }
    if !is_type_name(last) {
        return None;
    }
    if let Some(path) = scope.resolve(segments) {
        return Some(join_segments(&path));
    }
    // A bare name that is neither declared nor imported: maybe from a glob, unless it is one of
    // the standard names every module sees. A longer path that could not be placed leads
    // outside the project.
    let open = segments.len() == 1 && !scope.is_external(last) && !PRELUDE.contains(&last);
    open.then(|| last.to_string())
}

/// Standard type and trait names in scope in every module (the prelude, and a few that are
/// almost always imported from `std`). A bare one that the module neither declares nor imports
/// is not looked for in the project.
const PRELUDE: &[&str] = &[
    "String",
    "Vec",
    "Option",
    "Result",
    "Box",
    "Rc",
    "Arc",
    "Some",
    "None",
    "Ok",
    "Err",
    "Fn",
    "FnMut",
    "FnOnce",
    "Default",
    "Clone",
    "Copy",
    "Debug",
    "Display",
    "Iterator",
    "IntoIterator",
    "From",
    "Into",
    "TryFrom",
    "TryInto",
    "ToString",
    "ToOwned",
    "AsRef",
    "AsMut",
    "Send",
    "Sync",
    "Sized",
    "Unpin",
    "Drop",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "Hash",
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "Cow",
    "RefCell",
    "Cell",
    "Mutex",
    "RwLock",
    "Path",
    "PathBuf",
];

/// Wrappers whose methods are, through auto-deref, the methods of what they hold.
const TRANSPARENT: &[&str] = &[
    "Box", "Rc", "Arc", "RefCell", "Cell", "Mutex", "RwLock", "Cow",
];

/// The name of the type a variable of the type `from..to` calls methods on: `&mut Foo`,
/// `Box<dyn Foo>` and `Rc<Foo>` give `Foo`; `Vec<Foo>` gives `Vec`, which is no project type.
pub(super) fn type_head(
    reader: &RustReader<'_>,
    scope: &ModuleScope,
    from: usize,
    to: usize,
    self_type: Option<&str>,
) -> Option<String> {
    let mut i = from;
    while i < to
        && (reader.is_sym(i, '&')
            || reader.is_sym(i, '*')
            || matches!(reader.ident(i), Some("mut" | "dyn" | "impl" | "const")))
    {
        i += 1;
    }
    let path = read_path(reader, i, to)?;
    let last = *path.segments.last()?;
    if TRANSPARENT.contains(&last) && reader.is_sym(path.end, '<') {
        let close = reader.skip_angle(path.end).min(to);
        return type_head(
            reader,
            scope,
            path.end + 1,
            close.saturating_sub(1),
            self_type,
        );
    }
    type_name_of(scope, &path.segments, self_type)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::java::lexer::lex;

    fn uses(src: &str) -> UseTree {
        let lexed = lex(src);
        let reader = RustReader::new(src, &lexed.tokens);
        read_use(&reader, 0, lexed.tokens.len())
    }

    fn entry(alias: &str, path: &[&str]) -> UseEntry {
        UseEntry {
            alias: alias.into(),
            path: path.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn use_trees_with_braces_aliases_self_and_globs() {
        let tree =
            uses("use crate::extract::{self, decl::{Parser as P, calls}, lexer::*, Snapshot};");
        assert_eq!(
            tree.names,
            [
                entry("extract", &["crate", "extract"]),
                entry("P", &["crate", "extract", "decl", "Parser"]),
                entry("calls", &["crate", "extract", "decl", "calls"]),
                entry("Snapshot", &["crate", "extract", "Snapshot"]),
            ]
        );
        assert_eq!(
            tree.globs,
            [vec!["crate".to_string(), "extract".into(), "lexer".into()]]
        );
        assert_eq!(
            uses("use ::std::fmt;").names,
            [entry("fmt", &["std", "fmt"])]
        );
        assert!(uses("use std::io::Write as _;").names.is_empty());
    }

    fn scope() -> ModuleScope {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let mut scope = ModuleScope {
            module: s(&["crate", "extract", "decl"]),
            crate_root: s(&["crate"]),
            types: ["Parser".to_string()].into(),
            functions: ["helper".to_string()].into(),
            modules: ["calls".to_string()].into(),
            crates: [("shape".to_string(), s(&["crate"]))].into(),
            ..ModuleScope::default()
        };
        scope.add_use(&uses("use super::{TypeDecl, lexer::Token};"));
        scope.add_use(&uses("use std::collections::HashMap;"));
        scope.add_use(&uses("use crate::model::*;"));
        scope.add_use(&uses("use shape::git as g;"));
        scope
    }

    fn resolve(scope: &ModuleScope, path: &str) -> Option<String> {
        let segments: Vec<&str> = path.split("::").collect();
        scope.resolve(&segments).map(|p| p.join("::"))
    }

    #[test]
    fn paths_resolve_through_crate_self_super_uses_and_own_items() {
        let scope = scope();
        let r = |p| resolve(&scope, p);
        assert_eq!(
            r("crate::model::Graph").as_deref(),
            Some("crate::model::Graph")
        );
        assert_eq!(
            r("self::calls::find").as_deref(),
            Some("crate::extract::decl::calls::find")
        );
        assert_eq!(r("super::super::lib").as_deref(), Some("crate::lib"));
        assert_eq!(r("TypeDecl").as_deref(), Some("crate::extract::TypeDecl"));
        assert_eq!(
            r("Token::Ident").as_deref(),
            Some("crate::extract::lexer::Token::Ident")
        );
        assert_eq!(r("Parser").as_deref(), Some("crate::extract::decl::Parser"));
        assert_eq!(r("helper").as_deref(), Some("crate::extract::decl::helper"));
        assert_eq!(
            r("calls::scan").as_deref(),
            Some("crate::extract::decl::calls::scan")
        );
        assert_eq!(
            r("g::list_files").as_deref(),
            Some("crate::git::list_files")
        );
        assert_eq!(
            r("shape::diff::compare").as_deref(),
            Some("crate::diff::compare")
        );
        assert_eq!(r("HashMap"), None);
        assert_eq!(r("std::fmt::Display"), None);
        assert!(scope.is_external("HashMap"));
        assert_eq!(scope.globs, [vec!["crate".to_string(), "model".into()]]);
    }

    #[test]
    fn crate_paths_in_a_binary_root_prefer_its_own_items() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let scope = ModuleScope {
            module: s(&["crate", "main"]),
            crate_root: s(&["crate"]),
            binary_items: Some(["Cli".to_string()].into()),
            ..ModuleScope::default()
        };
        assert_eq!(
            resolve(&scope, "crate::Cli").as_deref(),
            Some("crate::main::Cli")
        );
        assert_eq!(
            resolve(&scope, "crate::model::Graph").as_deref(),
            Some("crate::model::Graph")
        );
    }

    fn names_in(src: &str, scope: &ModuleScope) -> Vec<String> {
        let lexed = lex(src);
        let reader = RustReader::new(src, &lexed.tokens);
        type_names(&reader, scope, 0, lexed.tokens.len(), Some("crate::x::Me"))
    }

    #[test]
    fn type_names_resolve_known_names_and_keep_unknown_bare_ones() {
        let scope = scope();
        assert_eq!(
            names_in("HashMap<String, Vec<Parser>>", &scope),
            ["crate::extract::decl::Parser"]
        );
        assert_eq!(
            names_in(
                "&mut dyn Fn(&Self) -> Result<TypeDecl, std::io::Error>",
                &scope
            ),
            ["crate::x::Me", "crate::extract::TypeDecl"]
        );
        // A bare name that is not a standard one may come from a glob.
        assert_eq!(names_in("Option<Unknown>", &scope), ["Unknown"]);
    }

    fn head(src: &str) -> Option<String> {
        let scope = scope();
        let lexed = lex(src);
        let reader = RustReader::new(src, &lexed.tokens);
        type_head(&reader, &scope, 0, lexed.tokens.len(), Some("crate::x::Me"))
    }

    #[test]
    fn type_heads_see_through_references_and_smart_pointers() {
        assert_eq!(
            head("&mut Parser").as_deref(),
            Some("crate::extract::decl::Parser")
        );
        assert_eq!(
            head("Box<dyn TypeDecl>").as_deref(),
            Some("crate::extract::TypeDecl")
        );
        assert_eq!(head("Rc<RefCell<Self>>").as_deref(), Some("crate::x::Me"));
        assert_eq!(head("Vec<Parser>"), None, "a container is no project type");
        assert_eq!(head("&str"), None);
        assert_eq!(head("HashMap<u8, u8>"), None);
    }
}
