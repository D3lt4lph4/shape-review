//! The TypeScript reader: turns the `.ts` files and Vue single-file components (`.vue`) of a front
//! end into the language-neutral [`ParsedFile`].
//!
//! The graph only knows packages, classes, fields, methods and links, so a front end is mapped
//! onto it (the full rules are in `docs/graph-format.md`):
//! - a front end is a folder with a `package.json` and a `src/` folder. Its root package is named
//!   after the folder (`frontend`), and the folders below `src/` are packages;
//! - a `.vue` file is one class of type `component`: its props, emits, state, stores and
//!   composables are fields, its functions, lifecycle hooks and watchers are methods, and the
//!   code that runs when it is created is the method `setup`;
//! - a `.ts` file is one class holding its functions and constants, like a Rust module: of type
//!   `store` when it defines a Pinia store, `composable` when it exports a `useXxx` function, and
//!   `module` otherwise. Its classes, interfaces, object type aliases and enums are classes of
//!   their own;
//! - names are resolved through the imports to project files (with the `tsconfig.json` aliases
//!   such as `@/`), and calls, HTTP requests, template components and event handlers are read
//!   from the code.
//!
//! The work is split over a few files: [`lexer`] makes tokens, [`sfc`] cuts a `.vue` file into
//! blocks, [`reader`] and [`script`] cut tokens into statements and declarations, [`exports`]
//! knows what every file exports and resolves imports, [`body`] reads function bodies,
//! [`template`] reads templates, [`router`] reads routes, `build` makes the declarations (with
//! `component` for what only a Vue component needs and `types` for classes and interfaces), and
//! [`npm`] reads `package.json` and `tsconfig.json`. [`assembly`] answers what the
//! assembly asks of TypeScript.

pub mod assembly;
pub mod body;
mod build;
mod component;
pub mod exports;
pub mod lexer;
pub mod npm;
pub mod reader;
pub mod router;
pub mod script;
pub mod sfc;
pub mod template;
mod types;

use crate::extract::contract::{BuildFacts, LanguageExtractor, ParsedFile, Project};
use crate::extract::syntax::complexity::Keywords;
use crate::extract::syntax::cursor::TokenCursor;
use crate::extract::syntax::token::Token;
use crate::extract::syntax::util::src_split;
use anyhow::Result;
pub use exports::FileExports;
use std::collections::BTreeMap;

/// The TypeScript words and signs the complexity counter looks for. The tokens are first put
/// through [`complexity_tokens`], which turns `=>` into `->` (so arrow bodies are lambda
/// bodies), `??` into `||` (a decision), drops the `?` of `?.` and of an optional `x?:`, and
/// puts in the semicolons that line breaks stand for.
pub const TS_KEYWORDS: Keywords = Keywords {
    decisions: &["if", "catch"],
    loops: &["for", "while", "do"],
    blocks: &["else", "switch", "try", "finally"],
    labels: &["case"],
    plain_labels: &["default"],
    else_word: "else",
    continuations: &["catch", "finally"],
    do_while: Some(("do", "while")),
    parenthesised_headers: true,
    ternary: true,
    lambda_arrow: true,
    arm_arrow: false,
    unary_operators: false,
    closure_bars: false,
    not_loops_after: &[],
    loop_methods: &[
        "forEach",
        "map",
        "filter",
        "reduce",
        "reduceRight",
        "some",
        "every",
        "flatMap",
        "find",
        "findIndex",
        "findLast",
        "findLastIndex",
    ],
    stream_methods: &[],
    stream_sources: &[],
    expression_starters: &[],
    wildcard_words: &["extends", "super"],
    catch_all_arm: None,
};

/// The tokens of a body as the complexity counter should see them, and for each token of the
/// body its index among them:
/// - `=>` becomes `->`, `??` becomes `||`, and the `?` of `?.` and of an optional `x?:` becomes
///   a neutral symbol, so that only the `?` of a conditional is a decision;
/// - a `;` is put where a line break ends a statement written without one, so that the body of
///   `if (a) return b` ends with its line, as it does in Java at its `;`.
pub fn complexity_tokens<'a>(r: &reader::TsReader<'a>) -> (Vec<Token<'a>>, Vec<usize>) {
    let mut out = Vec::with_capacity(r.len() + r.len() / 4);
    let mut at = Vec::with_capacity(r.len());
    // The open brackets, innermost last: `h` for the `(` of a control header.
    let mut open: Vec<char> = Vec::new();
    let mut header_closed_at = None;
    let mut next: Option<Token<'a>> = None;
    for i in 0..r.len() {
        let in_block = open.last().is_none_or(|c| *c == '{');
        let after_header = header_closed_at == Some(i.wrapping_sub(1))
            || matches!(r.ident(i.wrapping_sub(1)), Some("else" | "do"));
        if i > 0 && in_block && !after_header && r.newline_before(i) && r.ends_line(i) {
            out.push(Token::Symbol(';'));
        }
        at.push(out.len());
        let token = r.toks[i].token;
        let mapped = match (next.take(), token) {
            (Some(forced), _) => forced,
            (None, Token::Symbol('=')) if r.is_arrow(i) => {
                next = Some(Token::Symbol('>'));
                Token::Symbol('-')
            }
            (None, Token::Symbol('?')) if r.is_sym(i + 1, '?') && r.adjacent(i) => {
                next = Some(Token::Symbol('|'));
                Token::Symbol('|')
            }
            (None, Token::Symbol('?'))
                if r.adjacent(i) && [".", ":", ")", ","].contains(&r.raw(i + 1)) =>
            {
                Token::Symbol('\u{0}')
            }
            (None, other) => other,
        };
        match token {
            Token::Symbol('(') => {
                let header = matches!(
                    r.ident(i.wrapping_sub(1)),
                    Some("if" | "for" | "while" | "switch" | "catch" | "with")
                );
                open.push(if header { 'h' } else { '(' });
            }
            Token::Symbol('[') => open.push('['),
            Token::Symbol('{') => open.push('{'),
            Token::Symbol(')') => {
                if open.pop() == Some('h') {
                    header_closed_at = Some(i);
                }
            }
            Token::Symbol(']' | '}') => {
                open.pop();
            }
            _ => {}
        }
        out.push(mapped);
    }
    (out, at)
}

/// The TypeScript implementation of [`LanguageExtractor`]. It keeps what every file of the
/// project exports, learned by [`index`](LanguageExtractor::index) before any file is parsed.
#[derive(Debug, Default)]
pub struct TsExtractor {
    /// What each file declares and exports, by path.
    pub exports: BTreeMap<String, FileExports>,
}

impl LanguageExtractor for TsExtractor {
    /// `.ts`, `.js` and `.vue` files below a `src` folder that is not a Maven `src/main` or
    /// `src/test` tree, leaving out declaration files (`.d.ts`), tests (`.spec.ts`, `.test.ts`,
    /// and `test`, `tests` and `__tests__` folders) and `node_modules`.
    fn is_source_file(&self, path: &str) -> bool {
        let code = [".ts", ".vue", ".js"].iter().any(|ext| path.ends_with(ext));
        let excluded = path.ends_with(".d.ts")
            || [".spec.", ".test.", ".stories."]
                .iter()
                .any(|m| path.contains(m))
            || [
                "/test/",
                "/tests/",
                "/__tests__/",
                "node_modules/",
                "/src/main/",
                "/src/test/",
            ]
            .iter()
            .any(|m| path.contains(m))
            || path.starts_with("src/main/")
            || path.starts_with("src/test/");
        code && !excluded && src_split(path).is_some()
    }

    /// `package.json` (libraries) and `tsconfig.json` (import aliases), at any depth outside
    /// `node_modules`.
    fn is_build_file(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        (name == "package.json" || name == "tsconfig.json") && !path.contains("node_modules/")
    }

    fn read_build_file(&self, path: &str, text: &str) -> Result<BuildFacts> {
        if path.ends_with("tsconfig.json") {
            npm::read_tsconfig(path, text)
        } else {
            npm::read_package(text)
        }
    }

    fn index(&mut self, sources: &[(String, String)], project: &Project) {
        self.exports = exports::index(sources, project);
    }

    fn parse(&self, path: &str, source: &str, project: &Project) -> ParsedFile {
        build::parse(path, source, project, &self.exports)
    }
}

/// Where a file sits in its front end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontEndPlace {
    /// The folder of the front end, empty or ending in `/` (`frontend/`).
    pub dir: String,
    /// The package of the file (`frontend.components.epic`).
    pub package: String,
    /// The name of the file's own class: the file name without its extension, or the folder's
    /// name for an `index.ts`.
    pub name: String,
}

impl FrontEndPlace {
    /// The full name of the file's own class.
    pub fn fqn(&self) -> String {
        format!("{}.{}", self.package, self.name)
    }
}

/// The root package of a front end in the folder `dir`: its path with `.` between the parts
/// (`frontend`, `apps.web`), or `web` for a front end at the repository root.
pub fn root_package(dir: &str) -> String {
    let parts: Vec<String> = dir
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| part.replace('.', "_"))
        .collect();
    if parts.is_empty() {
        "web".to_string()
    } else {
        parts.join(".")
    }
}

/// Where the file at `path` sits: `frontend/src/components/epic/Graph.vue` is the class `Graph`
/// in the package `frontend.components.epic`.
pub fn placement(path: &str) -> FrontEndPlace {
    let (dir, rest) = src_split(path).unwrap_or(("", path));
    let mut package = vec![root_package(dir)];
    let mut parts: Vec<&str> = rest.split('/').collect();
    let file = parts.pop().unwrap_or("");
    package.extend(parts.iter().map(|p| p.replace('.', "_")));
    let stem = file.split('.').next().unwrap_or(file);
    let name = if stem == "index" && !file.ends_with(".vue") {
        package.last().cloned().unwrap_or_default()
    } else {
        stem.replace('-', "_")
    };
    FrontEndPlace {
        dir: dir.to_string(),
        package: package.join("."),
        name,
    }
}

/// The first sentence of a JSDoc comment (`/** ... */`) or an HTML comment, as plain text:
/// markers, tags after the first `@`, backticks and `{@link}` braces removed.
pub fn doc_summary(raw: &str) -> String {
    let text = crate::extract::syntax::doc::javadoc_summary(
        raw.trim_start_matches("<!--").trim_end_matches("-->"),
    );
    text.replace('`', "")
}

#[cfg(test)]
mod tests;
