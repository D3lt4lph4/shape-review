//! The Rust reader: turns one `.rs` file into the language-neutral [`ParsedFile`].
//!
//! The graph only knows packages, classes, fields, methods and links, so Rust is mapped onto it
//! (the full rules are in `docs/graph-format.md`):
//! - a module is a package. The package tree follows the module tree, read from the file paths
//!   under `src/`: `lib.rs` is the crate root `crate`, `extract/mod.rs` and `extract.rs` are
//!   `crate.extract`. `main.rs` beside a `lib.rs` is the package `crate.main`;
//! - a `struct` or `union` is a class, an `enum` an enum, a `trait` an interface. A struct with
//!   fields and no methods is a record (plain data). The methods of every `impl` block go to
//!   their type, also from another file;
//! - the free functions, constants and statics of a module go to one class of type `module`,
//!   named after the module (`crate.extract.extract`), so that calls to them can be shown;
//! - test code (`#[cfg(test)]`, `#[test]`) is left out.
//!
//! The work is split over a few files: [`lexer`] makes tokens, [`reader`] cuts them into items,
//! [`paths`] resolves names, `build` makes the declarations and `body` reads function bodies.
//! [`assembly`] answers what the assembly asks of Rust.

pub mod assembly;
mod body;
mod build;
pub mod cargo;
mod externals;
pub mod lexer;
mod paths;
mod reader;

use crate::extract::contract::{BuildFacts, LanguageExtractor, ParsedFile, Project};
use crate::extract::syntax::complexity::Keywords;
use crate::extract::syntax::util::src_split;
use anyhow::Result;

/// The Rust words and signs that the complexity counter looks for (see
/// [`complexity`](crate::extract::syntax::complexity) and `docs/graph-format.md`).
pub const RUST_KEYWORDS: Keywords = Keywords {
    decisions: &["if"],
    loops: &["for", "while", "loop"],
    blocks: &["else", "match"],
    labels: &[],
    plain_labels: &[],
    else_word: "else",
    continuations: &[],
    do_while: None,
    parenthesised_headers: false,
    ternary: false,
    lambda_arrow: false,
    arm_arrow: true,
    unary_operators: true,
    closure_bars: true,
    not_loops_after: &["impl"],
    loop_methods: &[
        "for_each",
        "try_for_each",
        "retain",
        "retain_mut",
        "sort_by",
        "sort_by_key",
        "sort_unstable_by",
        "sort_unstable_by_key",
    ],
    stream_methods: &[
        "map",
        "filter",
        "filter_map",
        "flat_map",
        "find",
        "find_map",
        "position",
        "any",
        "all",
        "fold",
        "try_fold",
        "reduce",
        "scan",
        "take_while",
        "skip_while",
        "map_while",
        "inspect",
        "partition",
        "max_by_key",
        "min_by_key",
        "max_by",
        "min_by",
    ],
    stream_sources: &[
        "iter",
        "into_iter",
        "iter_mut",
        "chars",
        "char_indices",
        "bytes",
        "lines",
        "split",
        "split_whitespace",
        "windows",
        "chunks",
        "keys",
        "values",
        "values_mut",
        "drain",
        "match_indices",
    ],
    expression_starters: &[
        "return", "in", "move", "if", "while", "match", "let", "else", "for", "break", "yield",
        "mut", "ref", "await",
    ],
    wildcard_words: &[],
    catch_all_arm: Some("_"),
};

/// The Rust implementation of [`LanguageExtractor`].
pub struct RustExtractor;

impl LanguageExtractor for RustExtractor {
    /// `.rs` files below a `src` folder, at any depth. Integration tests (`tests/`), examples,
    /// benches and build scripts are outside `src` and so are left out, like Java's test tree.
    /// So is a unit-test module kept in its own file: a `tests.rs` or a `tests/` folder below
    /// `src` (the reader cannot see the `#[cfg(test)]` on its `mod tests;`).
    fn is_source_file(&self, path: &str) -> bool {
        let in_src = path.starts_with("src/") || path.contains("/src/");
        let test_module = path.ends_with("/tests.rs") || path.contains("/tests/");
        path.ends_with(".rs") && in_src && !test_module
    }

    /// `Cargo.toml` at any depth.
    fn is_build_file(&self, path: &str) -> bool {
        path == "Cargo.toml" || path.ends_with("/Cargo.toml")
    }

    fn read_build_file(&self, path: &str, text: &str) -> Result<BuildFacts> {
        cargo::read(path, text)
    }

    fn parse(&self, path: &str, source: &str, project: &Project) -> ParsedFile {
        parse_rust(path, source, project)
    }
}

/// Where a file sits in its crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CratePlace {
    /// The module path, such as `["crate", "extract"]`.
    pub module: Vec<String>,
    /// The root package of the crate, such as `["crate"]`.
    pub crate_root: Vec<String>,
    /// The file is `lib.rs`, the root of the library.
    pub library_root: bool,
    /// The file is the root of a binary (`main.rs`, `bin/x.rs`).
    pub binary_root: bool,
}

/// Where the file at `path` sits: `src/lib.rs` is the crate root, `src/a/mod.rs` and `src/a.rs`
/// are `a`, `src/a/b.rs` is `a::b`. `src/main.rs` is the crate root too when there is no
/// `lib.rs`, and the module `main` beside it otherwise. `src/bin/x.rs` is `bin::x`.
pub(super) fn placement(path: &str, project: &Project) -> CratePlace {
    let (dir, rest) = src_split(path).unwrap_or(("", path));
    let crate_root: Vec<String> = cargo::root_package(dir)
        .split('.')
        .map(str::to_string)
        .collect();
    let mut parts: Vec<String> = rest
        .trim_end_matches(".rs")
        .split('/')
        .map(str::to_string)
        .collect();
    let has_lib = project.paths.contains(&format!("{dir}src/lib.rs"));
    let library_root = parts == ["lib"];
    let binary_root = parts == ["main"]
        || (parts.first().is_some_and(|p| p == "bin") && {
            parts.len() == 2 || parts.last().is_some_and(|p| p == "main")
        });
    if library_root || (parts == ["main"] && !has_lib) {
        parts.clear();
    } else if parts.last().is_some_and(|p| p == "mod") || (parts.len() == 3 && binary_root) {
        parts.pop();
    }
    let mut module = crate_root.clone();
    module.extend(parts);
    CratePlace {
        module,
        crate_root,
        library_root,
        binary_root,
    }
}

/// Reads one Rust source file at `path`.
pub fn parse_rust(path: &str, source: &str, project: &Project) -> ParsedFile {
    let lexed = lexer::lex(source);
    let place = placement(path, project);
    build::build(source, &lexed, &place, project)
}

/// The first sentence of a Rust doc comment (`///` lines, `//!` lines or a `/** */` block), as
/// plain text: markers, backticks and link brackets removed. It stops at the first blank line
/// or heading.
pub(super) fn doc_summary(raw: &str) -> String {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        let line = line
            .strip_prefix("///")
            .or_else(|| line.strip_prefix("//!"))
            .or_else(|| line.strip_prefix("/**"))
            .or_else(|| line.strip_prefix("/*!"))
            .unwrap_or(line);
        let line = line.trim_end_matches("*/").trim();
        let line = line.strip_prefix('*').map_or(line, str::trim);
        if line.is_empty() || line.starts_with('#') {
            if lines.is_empty() {
                continue;
            }
            break;
        }
        lines.push(line);
    }
    let text = unlink(&lines.join(" ")).replace('`', "");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::extract::syntax::doc::first_sentence(&text)
}

/// Replaces Markdown links `[text](url)` and `[text][ref]` by their text, and intra-doc links
/// `[Name]` by the name. A `[` right after a name is indexing (`toks[i]`), not a link.
fn unlink(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let indexing = rest[..open]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if indexing {
            out.push('[');
            rest = &rest[open + 1..];
            continue;
        }
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else {
            out.push_str(&rest[open..]);
            return out;
        };
        out.push_str(&after[..close]);
        let mut tail = &after[close + 1..];
        for (left, right) in [('(', ')'), ('[', ']')] {
            if tail.starts_with(left) {
                if let Some(end) = tail.find(right) {
                    tail = &tail[end + 1..];
                }
                break;
            }
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests;
