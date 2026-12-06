//! Tests of the Rust reader on source strings, and of the assembly of several Rust files.

use super::*;
use crate::extract::assemble::roles::{ClassRoles, MemberKinds};
use crate::extract::contract::{Language, MethodDecl, TypeDecl};
use crate::extract::rust::assembly::RustAssembly;
use crate::extract::syntax::complexity::measure;
use crate::extract::{assemble, Snapshot, Unit};
use crate::model::{ClassType, Complexity, FieldKind, MethodKind, Relation, Visibility};
use std::collections::BTreeSet;

/// A project made of these file paths, with the crate `app` at the root.
fn project(paths: &[&str]) -> Project {
    Project {
        paths: paths.iter().map(|p| p.to_string()).collect(),
        crates: [("app".to_string(), "crate".to_string())].into(),
        ..Project::default()
    }
}

/// Parses one file of a project that has a `lib.rs`.
fn parse(path: &str, source: &str) -> ParsedFile {
    parse_rust(path, source, &project(&["src/lib.rs", "src/main.rs", path]))
}

fn decl<'a>(file: &'a ParsedFile, name: &str) -> &'a TypeDecl {
    file.types
        .iter()
        .find(|t| t.name == name && t.target.is_none())
        .unwrap_or_else(|| panic!("no type {name} in {:?}", names(file)))
}

fn names(file: &ParsedFile) -> Vec<String> {
    file.types.iter().map(|t| t.name.clone()).collect()
}

fn method<'a>(decl: &'a TypeDecl, name: &str) -> &'a MethodDecl {
    decl.methods
        .iter()
        .find(|m| m.name == name)
        .unwrap_or_else(|| panic!("no method {name} in {}", decl.name))
}

fn refs(decl: &TypeDecl, relation: Relation) -> Vec<String> {
    decl.refs
        .iter()
        .filter(|r| r.relation == relation)
        .map(|r| r.name.clone())
        .collect()
}

/// The calls of a declaration as `type.method <- callers`.
fn calls(decl: &TypeDecl) -> Vec<String> {
    decl.calls
        .iter()
        .map(|c| format!("{}.{} <- {}", c.type_name, c.method, c.callers.join(",")))
        .collect()
}

fn cx(branches: usize, nesting: usize, loop_depth: usize) -> Complexity {
    Complexity {
        branches,
        nesting,
        loop_depth,
    }
}

// ----- where files sit -----

#[test]
fn files_map_onto_the_module_tree() {
    let with_lib = project(&["src/lib.rs", "src/main.rs"]);
    let module = |path: &str, p: &Project| placement(path, p).module.join(".");
    assert_eq!(module("src/lib.rs", &with_lib), "crate");
    assert_eq!(module("src/main.rs", &with_lib), "crate.main");
    assert_eq!(module("src/extract/mod.rs", &with_lib), "crate.extract");
    assert_eq!(module("src/extract.rs", &with_lib), "crate.extract");
    assert_eq!(
        module("src/extract/decl/calls.rs", &with_lib),
        "crate.extract.decl.calls"
    );
    assert_eq!(module("src/bin/tool.rs", &with_lib), "crate.bin.tool");
    assert_eq!(module("src/bin/tool/main.rs", &with_lib), "crate.bin.tool");
    // Without a library, main.rs is the crate root.
    let binary_only = project(&["src/main.rs"]);
    assert_eq!(module("src/main.rs", &binary_only), "crate");
    assert!(placement("src/main.rs", &binary_only).binary_root);
    // A workspace member is rooted at its folder.
    let member = project(&["tools/gen/src/lib.rs"]);
    assert_eq!(module("tools/gen/src/a.rs", &member), "tools.gen.a");
    assert!(placement("src/lib.rs", &with_lib).library_root);
}

#[test]
fn only_sources_below_src_are_read_and_not_test_modules() {
    let rust = RustExtractor;
    assert!(rust.is_source_file("src/lib.rs"));
    assert!(rust.is_source_file("crates/x/src/a/b.rs"));
    assert!(!rust.is_source_file("tests/git_graph.rs"));
    assert!(!rust.is_source_file("build.rs"));
    assert!(!rust.is_source_file("src/extract/rust/tests.rs"));
    assert!(!rust.is_source_file("src/a/tests/helpers.rs"));
    assert!(!rust.is_source_file("src/lib.java"));
    assert!(rust.is_build_file("Cargo.toml") && rust.is_build_file("a/Cargo.toml"));
}

// ----- declarations -----

const MODEL: &str = r#"//! The data model.
//! Second line.

use std::collections::HashMap;
use crate::store::Store;

/// Maximum size. Not this sentence.
pub const LIMIT: usize = 10;
static mut COUNTER: u32 = 0;

/// An order, as `placed` by a [`Customer`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "lowercase")]
pub struct Order {
    pub id: u64,
    pub(crate) lines: Vec<Line>,
    #[serde(skip)]
    store: Box<dyn Store>,
    cache: HashMap<String, Line>,
}

pub struct Line(pub u32, String);

pub struct Marker;

/// What happened.
pub enum Event {
    Placed { order: Order },
    Cancelled(Line),
    Other,
}

/// Something that can be priced.
pub trait Priced: Clone + Named + std::fmt::Debug {
    /// The price.
    fn price(&self) -> u64;
    fn discounted(&self) -> u64 {
        self.price() / 2
    }
}

pub trait Named {}

/// Helper free function.
pub fn total(orders: &[Order]) -> u64 {
    orders.len() as u64
}

fn hidden() {}

#[cfg(test)]
mod tests {
    #[test]
    fn t() {}
}

#[test]
fn stray_test() {}
"#;

#[test]
fn types_fields_and_the_module_class() {
    let file = parse("src/model.rs", MODEL);
    assert_eq!(file.package, "crate.model");
    assert_eq!(file.language, Language::Rust);
    assert_eq!(file.package_summary, "The data model.");
    assert_eq!(
        names(&file),
        ["Order", "Line", "Marker", "Event", "Priced", "Named", "model"]
    );

    let order = decl(&file, "Order");
    assert_eq!(order.kind, ClassType::Class);
    assert_eq!(order.summary, "An order, as placed by a Customer.");
    assert_eq!(order.annotations, ["serde"]);
    assert_eq!(order.supertypes, ["Debug", "Clone", "Serialize"]);
    let fields: Vec<(&str, &str, Visibility)> = order
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.type_name.as_str(), f.visibility))
        .collect();
    assert_eq!(
        fields,
        [
            ("id", "u64", Visibility::Public),
            ("lines", "Vec<Line>", Visibility::Package),
            ("store", "Box<dyn Store>", Visibility::Private),
            ("cache", "HashMap<String, Line>", Visibility::Private),
        ]
    );
    assert_eq!(order.fields[2].annotations, ["serde"]);
    // Field types are held; names from outside the project are not.
    assert_eq!(
        refs(order, Relation::Holds),
        [
            "crate::model::Line",
            "crate::store::Store",
            "crate::model::Line"
        ]
    );

    let line = decl(&file, "Line");
    let tuple: Vec<(&str, &str)> = line
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.type_name.as_str()))
        .collect();
    assert_eq!(tuple, [("0", "u32"), ("1", "String")]);
    assert!(decl(&file, "Marker").fields.is_empty());

    let event = decl(&file, "Event");
    assert_eq!(event.kind, ClassType::Enum);
    assert_eq!(
        refs(event, Relation::Holds),
        ["crate::model::Order", "crate::model::Line"]
    );

    let priced = decl(&file, "Priced");
    assert_eq!(priced.kind, ClassType::Interface);
    assert_eq!(priced.supertypes, ["Clone", "Named", "Debug"]);
    assert_eq!(refs(priced, Relation::Extends), ["crate::model::Named"]);
    assert!(method(priced, "price").is_abstract);
    assert!(!method(priced, "discounted").is_abstract);
    assert_eq!(method(priced, "price").summary, "The price.");
    assert_eq!(method(priced, "discounted").calls_self, ["price"]);

    let module = decl(&file, "model");
    assert_eq!(module.kind, ClassType::Module);
    assert_eq!(module.summary, "The data model.");
    let fns: Vec<&str> = module.methods.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(fns, ["total", "hidden"], "tests are left out");
    assert_eq!(method(module, "total").summary, "Helper free function.");
    assert!(method(module, "total").is_static);
    let values: Vec<(&str, bool, bool)> = module
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.is_static, f.is_final))
        .collect();
    assert_eq!(values, [("LIMIT", true, true), ("COUNTER", true, false)]);
}

#[test]
fn imports_list_project_paths_and_globs() {
    let file = parse(
        "src/a.rs",
        "use crate::b::{Thing, helper};\nuse super::c::*;\nuse std::fmt;\npub struct A;",
    );
    let imports: Vec<(&str, bool)> = file
        .imports
        .iter()
        .map(|i| (i.path.as_str(), i.wildcard))
        .collect();
    assert_eq!(
        imports,
        [
            ("crate.b.Thing", false),
            ("crate.b.helper", false),
            ("crate.c", true)
        ]
    );
}

const SHOP: &str = r#"
use crate::store::{self, Store};
use crate::util::format_price;

pub struct Shop {
    store: Store,
    name: String,
}

impl Shop {
    /// Makes a shop.
    pub fn new(store: Store) -> Self {
        Shop { store, name: String::new() }
    }

    pub fn from_name(name: &str) -> Shop {
        Self::new(store::open(name))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: String) {
        self.name = name;
    }

    pub fn sell(&mut self, items: &[Item], count: usize) -> u64 {
        let mut total = 0;
        for item in items {
            total += self.price_of(item);
            self.store.save(item);
        }
        let report: Report = Report::default();
        report.print();
        let other = Report::new();
        other.flush();
        items.iter().for_each(|i: &Item| i.check());
        format_price(total);
        println!("{}", self.describe());
        total
    }

    fn price_of(&self, item: &Item) -> u64 {
        item.cost()
    }

    fn describe(&self) -> String {
        helper();
        crate::util::other();
        self.name.clone()
    }
}

impl std::fmt::Display for Shop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name)
    }
}

impl Priced for Shop {
    fn price(&self) -> u64 { 1 }
}

fn helper() {}

pub struct Item;
pub struct Report;
"#;

#[test]
fn impl_methods_go_to_their_type_with_kinds_and_signatures() {
    let file = parse("src/shop.rs", SHOP);
    let shop = decl(&file, "Shop");
    let kinds: Vec<(&str, MethodKind, Visibility, bool)> = shop
        .methods
        .iter()
        .map(|m| (m.name.as_str(), m.kind, m.visibility, m.is_static))
        .collect();
    assert_eq!(
        kinds,
        [
            ("new", MethodKind::Constructor, Visibility::Public, true),
            ("from_name", MethodKind::Factory, Visibility::Public, true),
            ("name", MethodKind::Operation, Visibility::Public, false),
            ("set_name", MethodKind::Operation, Visibility::Public, false),
            ("sell", MethodKind::Operation, Visibility::Public, false),
            (
                "price_of",
                MethodKind::Operation,
                Visibility::Private,
                false
            ),
            (
                "describe",
                MethodKind::Operation,
                Visibility::Private,
                false
            ),
            ("fmt", MethodKind::Override, Visibility::Public, false),
            ("price", MethodKind::Override, Visibility::Public, false),
        ]
    );
    let sell = method(shop, "sell");
    assert_eq!(
        sell.signature,
        "sell(&mut self, items: &[Item], count: usize) -> u64"
    );
    assert_eq!(sell.key, "sell(&[Item],usize)");
    assert_eq!(
        method(shop, "fmt").key,
        "Display::fmt(&mut std::fmt::Formatter<'_>)"
    );
    assert_eq!(method(shop, "new").summary, "Makes a shop.");
    assert_eq!(method(shop, "new").signature, "new(store: Store) -> Self");
    // Traits it implements: supertypes always, a relation only for project traits.
    assert_eq!(shop.supertypes, ["Display", "Priced"]);
    assert_eq!(refs(shop, Relation::Implements), ["Priced"]);
    assert_eq!(
        refs(shop, Relation::Takes),
        [
            "crate::store::Store",
            "crate::shop::Item",
            "crate::shop::Item",
        ]
    );
    assert_eq!(
        refs(shop, Relation::Returns),
        ["crate::shop::Shop", "crate::shop::Shop"]
    );
    assert!(refs(shop, Relation::Creates).contains(&"crate::shop::Shop".to_string()));
    // The struct and its impl blocks count, not the whole file.
    assert!(shop.lines > 40 && shop.lines < file.lines);
}

#[test]
fn calls_are_found_in_every_supported_form() {
    let file = parse("src/shop.rs", SHOP);
    let shop = decl(&file, "Shop");
    let sell = method(shop, "sell");
    assert_eq!(sell.calls_self, ["price_of", "describe"]);
    assert_eq!(sell.calls_self_in_loop, ["price_of"]);
    assert_eq!(method(shop, "from_name").calls_self, ["new"]);
    assert_eq!(
        calls(shop),
        [
            "crate::store::store.open <- from_name",
            "crate::store::Store.save <- sell",
            "crate::shop::Report.default <- sell",
            "crate::shop::Report.print <- sell",
            "crate::shop::Report.new <- sell",
            "crate::shop::Report.flush <- sell",
            "crate::shop::Item.check <- sell",
            "crate::util::util.format_price <- sell",
            "crate::shop::Item.cost <- price_of",
            "crate::shop::shop.helper <- describe",
            "crate::util::util.other <- describe",
        ]
    );
    let in_loop: Vec<(&str, &[String])> = shop
        .calls
        .iter()
        .map(|c| (c.method.as_str(), c.in_loop.as_slice()))
        .filter(|(_, l)| !l.is_empty())
        .collect();
    let save = ["sell".to_string()];
    assert_eq!(in_loop, [("save", &save[..]), ("check", &save[..])]);
    assert_eq!(sell.complexity, cx(1, 1, 1));
}

#[test]
fn free_functions_call_each_other_through_the_module_class() {
    let src = "use crate::other::{run, Tool};\npub fn a() { b(); run(); Tool::make(); c::d(); }\nfn b() { b(); }\nmod c { pub fn d() { super::b(); } }";
    let file = parse("src/m.rs", src);
    let module = decl(&file, "m");
    assert_eq!(method(module, "a").calls_self, ["b"]);
    assert!(
        method(module, "b").calls_self.is_empty(),
        "recursion is not a step"
    );
    assert_eq!(
        calls(module),
        [
            "crate::other::other.run <- a",
            "crate::other::Tool.make <- a",
            "crate::m::c::c.d <- a"
        ]
    );
    // An inline module has its own package and class.
    let inner = file
        .types
        .iter()
        .find(|t| t.name == "c")
        .expect("inline module class");
    assert_eq!(inner.package.as_deref(), Some("crate.m.c"));
    assert_eq!(calls(inner), ["crate::m::m.b <- d"]);
}

#[test]
fn variables_with_declared_types_give_calls_and_patterns_hide_names() {
    let src = r#"
use crate::db::{Db, Row};
pub struct S { db: Db }
impl S {
    fn run(&self, db: &mut Db, rows: Vec<Row>) {
        db.open();
        let row = Row { id: 1 };
        row.touch();
        let typed: Box<Row> = make();
        typed.touch2();
        if let Some(db) = other() {
            db.not_seen();
        }
        for row in rows {
            row.not_seen_either();
        }
        let (a, db) = pair();
        db.hidden();
        self.db.query();
        rows.iter().map(Row::convert).count();
        Db::connect().unwrap().chained();
        let check = check(db);
    }
}
fn check(db: &Db) -> bool {
    true
}
"#;
    let file = parse("src/s.rs", src);
    assert_eq!(
        calls(decl(&file, "S")),
        [
            "crate::db::Db.open <- run",
            "crate::db::Row.touch <- run",
            "crate::db::Row.touch2 <- run",
            "crate::db::Db.query <- run",
            "crate::db::Row.convert <- run",
            "crate::db::Db.connect <- run",
            "crate::s::s.check <- run",
        ],
        "a binding is not in scope in its own value"
    );
}

#[test]
fn impls_for_types_of_other_files_become_blocks_with_a_target() {
    let src = "use crate::model::Graph;\nimpl Graph {\n    pub fn size(&self) -> usize { self.count() }\n}\nimpl From<u8> for crate::model::Node { fn from(x: u8) -> Self { todo!() } }\nimpl std::fmt::Debug for String { }\n";
    let file = parse("src/ext.rs", src);
    let targets: Vec<(&str, Option<&str>)> = file
        .types
        .iter()
        .map(|t| (t.name.as_str(), t.target.as_deref()))
        .collect();
    assert_eq!(
        targets,
        [
            ("Graph", Some("crate::model::Graph")),
            ("Node", Some("crate::model::Node"))
        ],
        "an impl for a type outside the project is dropped"
    );
    let graph = &file.types[0];
    assert_eq!(calls(graph), ["crate::model::Graph.count <- size"]);
    assert_eq!(graph.methods[0].kind, MethodKind::Operation);
    assert_eq!(file.types[1].methods[0].kind, MethodKind::Override);
}

#[test]
fn entry_points_are_main_public_library_functions_and_subcommand_handlers() {
    let lib = parse(
        "src/lib.rs",
        "pub mod a;\npub fn api() {}\npub(crate) fn internal() {}\nfn private() {}",
    );
    let kinds: Vec<(&str, MethodKind)> = decl(&lib, "crate")
        .methods
        .iter()
        .map(|m| (m.name.as_str(), m.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("api", MethodKind::Endpoint),
            ("internal", MethodKind::Operation),
            ("private", MethodKind::Operation)
        ]
    );
    let main = parse(
        "src/main.rs",
        r#"
use clap::{Parser, Subcommand};
#[derive(Parser)]
struct Cli { #[command(subcommand)] command: Command }
#[derive(Subcommand)]
enum Command { Run { fast: bool }, Show }
fn main() {
    match Cli::parse().command {
        Command::Run { fast } => run(fast),
        Command::Show => {
            let x = 1;
            show(x);
            other();
        }
    }
    finish();
}
fn run(fast: bool) {}
fn show(x: u8) {}
fn other() {}
fn finish() {}
"#,
    );
    let module = decl(&main, "main");
    assert_eq!(main.package, "crate.main");
    let endpoints: Vec<&str> = module
        .methods
        .iter()
        .filter(|m| m.kind == MethodKind::Endpoint)
        .map(|m| m.name.as_str())
        .collect();
    assert_eq!(endpoints, ["main", "run", "show"]);
    // `crate::app` paths in main.rs: the crate's own name leads to the library.
    let uses_lib = parse("src/main.rs", "fn main() { app::model::build(); }");
    assert_eq!(
        calls(decl(&uses_lib, "main")),
        ["crate::model::model.build <- main"]
    );
}

#[test]
fn docs_before_or_after_attributes_and_markup_are_cleaned() {
    let src = "/// First [`Thing`](crate::Thing) here. More.\n#[derive(Debug)]\npub struct A;\n#[derive(Debug)]\n/** Block *doc* with `code`.\n * Next line. */\npub struct B;\n/// # Heading\n/// Body.\npub struct C;";
    let file = parse("src/d.rs", src);
    assert_eq!(decl(&file, "A").summary, "First Thing here.");
    assert_eq!(decl(&file, "B").summary, "Block *doc* with code.");
    assert_eq!(
        decl(&file, "C").summary,
        "Body.",
        "a leading heading is skipped"
    );
    assert_eq!(
        doc_summary("/// See [the guide][g] and [Foo]."),
        "See the guide and Foo."
    );
    assert_eq!(
        doc_summary("/// Given `toks[i]` is `<`, skips."),
        "Given toks[i] is <, skips."
    );
}

// ----- characterization: which doc comment belongs to an item -----

#[test]
fn a_line_doc_run_before_the_attributes_is_the_summary() {
    let file = parse(
        "src/d.rs",
        "/// Run one\n/// still one. Two.\n#[derive(Debug)]\npub struct A;",
    );
    // The lines of the run are joined, then cut at the first sentence.
    assert_eq!(decl(&file, "A").summary, "Run one still one.");
}

#[test]
fn a_line_doc_after_the_attributes_counts_too() {
    let file = parse("src/d.rs", "#[derive(Debug)]\n/// After.\npub struct A;");
    assert_eq!(decl(&file, "A").summary, "After.");
    // So does a doc between the visibility and the keyword.
    let file = parse("src/d.rs", "pub /** Inside. */ struct B;");
    assert_eq!(decl(&file, "B").summary, "Inside.");
}

#[test]
fn of_two_separate_doc_blocks_the_first_one_is_the_summary() {
    let src = "/// First.\n#[derive(Debug)]\n/// Second.\npub struct A;\n/// One.\n// plain\n/// Two.\npub struct B;\n/** Block. */\n/// Line.\npub struct C;";
    let file = parse("src/d.rs", src);
    assert_eq!(decl(&file, "A").summary, "First.");
    assert_eq!(decl(&file, "B").summary, "One.");
    assert_eq!(decl(&file, "C").summary, "Block.");
}

#[test]
fn a_blank_line_after_a_doc_does_not_cut_it_off() {
    let src = "/// Kept.\n\npub struct A;\n/// Top.\n\n/// Merged.\npub struct B;\nimpl A {\n    /// Method.\n\n    pub fn m(&self) {}\n}";
    let file = parse("src/d.rs", src);
    assert_eq!(decl(&file, "A").summary, "Kept.");
    // Two `///` runs with a blank line between are one doc, whose summary stops at the blank.
    assert_eq!(decl(&file, "B").summary, "Top.");
    assert_eq!(method(decl(&file, "A"), "m").summary, "Method.");
}

#[test]
fn unreadable_code_yields_fewer_facts_but_no_panic() {
    for src in [
        "",
        "fn",
        "impl",
        "struct",
        "fn f(",
        "fn f() {",
        "impl X for",
        "pub(crate",
        "use a::{b, c",
        "#[derive(",
        "let x = 'a",
        "r#\"unterminated",
        "/* /* */",
        "fn f() { let } match { => } |",
        "mod m { fn g() { self.a. } }",
        "impl<T: Fn() -> u8> X<T> where T: Clone { fn a(&self) { x.y::<u8>( } }",
    ] {
        let _ = parse("src/broken.rs", src);
    }
}

// ----- complexity on Rust bodies -----

fn rust_cx(body: &str) -> Complexity {
    let lexed = lexer::lex(body);
    let toks: Vec<_> = lexed.tokens.iter().map(|t| t.token).collect();
    measure(&toks, &RUST_KEYWORDS).measure
}

#[test]
fn the_counter_reads_rust_with_its_own_words() {
    assert_eq!(
        rust_cx("{ for x in xs { if x > 0 && ok(x) { loop { step()?; } } } }"),
        Complexity {
            branches: 4,
            nesting: 3,
            loop_depth: 2
        }
    );
    // Two arms, and the guard `if` is a decision of its own; the `_` arm is not.
    assert_eq!(
        rust_cx("{ match k { A => a(), B if b => c(), _ => d() } }"),
        Complexity {
            branches: 3,
            nesting: 1,
            loop_depth: 0
        }
    );
    assert_eq!(
        rust_cx("{ if a { x() } else if b { y() } else { z() } }"),
        Complexity {
            branches: 2,
            nesting: 1,
            loop_depth: 0
        }
    );
}

#[test]
fn closures_are_a_level_and_iterator_chains_are_loops() {
    assert_eq!(rust_cx("{ let f = |x| { if x { a() } }; }"), cx(1, 2, 0));
    assert_eq!(rust_cx("{ xs.iter().map(|x| x + 1).count() }"), cx(0, 1, 1));
    assert_eq!(rust_cx("{ v.for_each(|x| run(x)); }"), cx(0, 1, 1));
    // `Option::map` is no loop.
    assert_eq!(rust_cx("{ found.map(|x| x.name()) }"), cx(0, 1, 0));
    // A chain inside a chain.
    assert_eq!(
        rust_cx("{ a.iter().flat_map(|x| x.bs.iter().filter(|b| b.ok)).count() }"),
        cx(0, 2, 2)
    );
    assert_eq!(rust_cx("{ let f = move || go(); }"), cx(0, 1, 0));
}

#[test]
fn references_and_empty_closures_are_no_decisions() {
    assert_eq!(rust_cx("{ let a = &&x; f(&&y); }"), cx(0, 0, 0));
    assert_eq!(rust_cx("{ xs.iter().filter(|&&x| x > 0) }"), cx(0, 1, 1));
    assert_eq!(rust_cx("{ if a && b || c { } }"), cx(3, 1, 0));
    assert_eq!(rust_cx("{ x.unwrap_or_else(|| 0) }"), cx(0, 1, 0));
    // `|` as a binary or in a pattern is no closure.
    assert_eq!(rust_cx("{ match k { A | B => 1, _ => 2 } }"), cx(1, 1, 0));
}

#[test]
fn a_match_guard_is_a_decision_without_a_level() {
    assert_eq!(
        rust_cx("{ match k { A if ok => { a() } B => { if c { d() } } _ => {} } }"),
        cx(4, 2, 0)
    );
}

#[test]
fn impl_for_and_higher_ranked_bounds_are_no_loops() {
    assert_eq!(rust_cx("{ impl Tr for X { } struct Y; }"), cx(0, 0, 0));
    assert_eq!(
        rust_cx("{ let f: Box<dyn for<'a> Fn(&'a u8)> = g(); }"),
        cx(0, 0, 0)
    );
    assert_eq!(
        rust_cx("{ for x in xs { while let Some(y) = x.next() { } } }"),
        cx(2, 2, 2)
    );
    assert_eq!(rust_cx("{ 'outer: loop { break 'outer; } }"), cx(1, 1, 1));
    // `let ... else` is a structure.
    assert_eq!(
        rust_cx("{ let Some(x) = y else { return; }; }"),
        cx(0, 1, 0)
    );
}

#[test]
fn calls_in_closures_of_iterator_chains_are_in_a_loop() {
    let src = "use crate::r::Repo;\nstruct S { repo: Repo }\nimpl S { fn go(&self, items: Vec<u8>) { items.iter().for_each(|i| self.repo.save(i)); self.repo.flush(); } }";
    let file = parse("src/s.rs", src);
    let s = decl(&file, "S");
    let save = s.calls.iter().find(|c| c.method == "save").expect("save");
    assert_eq!(save.in_loop, ["go"]);
    let flush = s.calls.iter().find(|c| c.method == "flush").expect("flush");
    assert!(flush.in_loop.is_empty());
}

// ----- assembly of several files -----

fn unit(path: &str, source: &str, paths: &[&str]) -> Unit {
    unit_in(path, source, &project(paths))
}

fn unit_in(path: &str, source: &str, project: &Project) -> Unit {
    Unit {
        path: path.into(),
        blob: format!("blob-{path}"),
        parsed: parse_rust(path, source, project),
    }
}

fn snapshot(files: &[(&str, &str)]) -> Snapshot {
    let paths: Vec<&str> = files.iter().map(|(p, _)| *p).collect();
    let units: Vec<Unit> = files.iter().map(|(p, s)| unit(p, s, &paths)).collect();
    let roles = ClassRoles::parse("[[rules]]\nsupertype = \"Error\"\nrole = \"Error\"\n")
        .expect("valid roles");
    assemble(
        &RustAssembly,
        &units,
        BTreeSet::new(),
        &roles,
        &MemberKinds::default(),
    )
}

const FILES: &[(&str, &str)] = &[
    (
        "src/lib.rs",
        "//! The app.\npub mod model;\npub mod ext;\nuse model::Graph;\n/// Runs it.\npub fn run() -> Graph { let g = Graph::new(); g.size(); model::build(); g }\n",
    ),
    (
        "src/model.rs",
        "use super::*;\npub struct Graph { nodes: Vec<Node>, store: Box<dyn Store> }\nimpl Graph { pub fn new() -> Self { build(); todo!() } }\npub struct Node { pub name: String }\npub trait Store { fn put(&self); }\npub fn build() {}\n",
    ),
    (
        "src/ext.rs",
        "use crate::model::{Graph, Node};\nimpl Graph {\n    pub fn size(&self) -> usize { self.helper(); self.nodes.len() }\n    fn helper(&self) { }\n    pub fn nodes(&self) -> &[Node] { &self.nodes }\n}\nimpl std::error::Error for Graph {}\n",
    ),
];

#[test]
fn methods_from_other_files_land_on_their_type() {
    let snap = snapshot(FILES);
    let graph = &snap.classes["crate.model.Graph"];
    let methods: Vec<(&str, MethodKind)> = graph
        .methods
        .iter()
        .map(|m| (m.name.as_str(), m.kind))
        .collect();
    assert_eq!(
        methods,
        [
            ("new", MethodKind::Constructor),
            ("size", MethodKind::Operation),
            ("helper", MethodKind::Helper),
            ("nodes", MethodKind::Accessor),
        ]
    );
    let size = graph
        .methods
        .iter()
        .find(|m| m.name == "size")
        .expect("size");
    assert_eq!(size.calls_self, ["helper"]);
    assert_eq!(
        graph.role, "Error",
        "a trait implemented in another file gives the role"
    );
    assert!(
        graph.blob.contains('+'),
        "the content id covers the block in ext.rs"
    );
    assert_eq!(graph.kind, ClassType::Class);
}

#[test]
fn plain_data_structs_are_records_and_field_kinds_follow() {
    let snap = snapshot(FILES);
    assert_eq!(snap.classes["crate.model.Node"].kind, ClassType::Record);
    assert_eq!(snap.classes["crate.model.Store"].kind, ClassType::Interface);
    let kinds: Vec<(&str, FieldKind)> = snap.classes["crate.model.Graph"]
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("nodes", FieldKind::State),
            ("store", FieldKind::Dependency)
        ]
    );
    assert_eq!(
        snap.classes["crate.model.Node"].fields[0].kind,
        FieldKind::Component
    );
}

#[test]
fn links_carry_calls_between_types_and_module_classes() {
    let snap = snapshot(FILES);
    let link = |from: &str, to: &str| {
        snap.links
            .get(&(from.to_string(), to.to_string()))
            .unwrap_or_else(|| panic!("no link {from} -> {to}"))
    };
    let run = link("crate.crate", "crate.model.Graph");
    assert_eq!(
        run.relations.iter().copied().collect::<Vec<_>>(),
        [Relation::Returns, Relation::Calls]
    );
    let called: Vec<(&str, &[String])> = run
        .calls
        .iter()
        .map(|c| (c.method.as_str(), c.from.as_slice()))
        .collect();
    let from = ["run".to_string()];
    assert_eq!(called, [("new", &from[..]), ("size", &from[..])]);
    assert_eq!(
        link("crate.crate", "crate.model.model").calls[0].method,
        "build"
    );
    // The glob `use super::*` lets model.rs reach nothing it did not declare itself, and the
    // call from `Graph::new` to the module's own function is a link to the module class.
    assert_eq!(
        link("crate.model.Graph", "crate.model.model").calls[0].method,
        "build"
    );
    assert!(link("crate.model.Graph", "crate.model.Node")
        .relations
        .contains(&Relation::Holds));
    // An impl in another file adds its links to the type.
    assert!(link("crate.model.Graph", "crate.model.Node")
        .relations
        .contains(&Relation::Returns));
    assert!(!snap.links.contains_key(&(
        "crate.model.Graph".to_string(),
        "crate.model.Graph".to_string()
    )));
    // Imports alone make no link.
    assert!(!snap
        .links
        .contains_key(&("crate.crate".to_string(), "crate.model.Node".to_string())));
    assert_eq!(snap.package_summaries["crate"], "The app.");
    let run = snap.classes["crate.crate"]
        .methods
        .iter()
        .find(|m| m.name == "run")
        .expect("run");
    assert_eq!(run.kind, MethodKind::Endpoint);
}

// ----- characterization: assembly of Rust units -----

fn class_methods(snap: &Snapshot, fqn: &str) -> Vec<(String, MethodKind)> {
    snap.classes[fqn]
        .methods
        .iter()
        .map(|m| (m.name.clone(), m.kind))
        .collect()
}

fn self_calls_of(snap: &Snapshot, fqn: &str, name: &str) -> Vec<String> {
    snap.classes[fqn]
        .methods
        .iter()
        .find(|m| m.name == name)
        .unwrap_or_else(|| panic!("no method {name} in {fqn}"))
        .calls_self
        .clone()
}

#[test]
fn impl_blocks_in_two_other_files_add_their_methods_and_their_content() {
    let files: &[(&str, &str)] = &[
        ("src/lib.rs", "pub mod model;\npub mod a;\npub mod b;\n"),
        (
            "src/model.rs",
            "pub struct Graph { n: u8 }\nimpl Graph { pub fn one(&self) {} }\n",
        ),
        (
            "src/a.rs",
            "use crate::model::Graph;\nimpl Graph {\n    pub fn two(&self) {}\n    pub fn one(&self) {}\n}\n",
        ),
        (
            "src/b.rs",
            "use crate::model::Graph;\nimpl Graph { pub fn three(&self) {} }\n",
        ),
    ];
    let snap = snapshot(files);
    let graph = &snap.classes["crate.model.Graph"];
    // Own methods first, then each block in file order; a method with a key already there is
    // not added again.
    let names: Vec<&str> = graph.methods.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["one", "two", "three"]);
    // The content id is the type's own digest, then each block's, joined with `+`.
    let model = parse_rust("src/model.rs", files[1].1, &project(&["src/lib.rs"]));
    let parts: Vec<&str> = graph.blob.split('+').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], decl(&model, "Graph").digest);
    assert_eq!(graph.file, "src/model.rs");
    // The lines of the blocks are added to the type's.
    assert_eq!(graph.lines, 2 + 4 + 1);
}

#[test]
fn a_struct_with_fields_and_no_methods_is_a_record() {
    let files: &[(&str, &str)] = &[
        ("src/lib.rs", "pub mod m;\npub mod ext;\n"),
        (
            "src/m.rs",
            "pub struct Data { a: u8 }\npub struct Pair(pub u8, pub u8);\npub struct Unit;\npub struct Empty {}\npub struct Busy { a: u8 }\nimpl Busy { pub fn go(&self) {} }\npub struct Later { a: u8 }\npub enum E { A }\n",
        ),
        (
            "src/ext.rs",
            "use crate::m::Later;\nimpl Later { pub fn go(&self) {} }\n",
        ),
    ];
    let snap = snapshot(files);
    let kind = |name: &str| snap.classes[&format!("crate.m.{name}")].kind;
    assert_eq!(kind("Data"), ClassType::Record);
    assert_eq!(kind("Pair"), ClassType::Record, "tuple fields count");
    assert_eq!(kind("Unit"), ClassType::Class, "no fields");
    assert_eq!(kind("Empty"), ClassType::Class, "no fields");
    assert_eq!(kind("Busy"), ClassType::Class);
    // A method from another file's impl block is attached before the record rule runs.
    assert_eq!(kind("Later"), ClassType::Class);
    assert_eq!(kind("E"), ClassType::Enum);
}

#[test]
fn self_calls_to_methods_of_other_files_become_calls_self() {
    let files: &[(&str, &str)] = &[
        ("src/lib.rs", "pub mod model;\npub mod ext;\npub mod named;\n"),
        (
            "src/model.rs",
            "pub trait Named { fn name(&self) -> String; }\npub struct Graph { n: u8 }\nimpl Graph {\n    pub fn total(&self) -> u8 { self.count(); self.missing(); self.name(); self.total() }\n    pub fn each(&self) { for _ in 0..2 { self.count(); } }\n}\n",
        ),
        (
            "src/ext.rs",
            "use crate::model::Graph;\nimpl Graph { pub fn count(&self) -> u8 { self.n } }\n",
        ),
        (
            "src/named.rs",
            "use crate::model::{Graph, Named};\nimpl Named for Graph { fn name(&self) -> String { self.count(); String::new() } }\n",
        ),
    ];
    let snap = snapshot(files);
    let graph = "crate.model.Graph";
    // `count` is declared in ext.rs and `name` through a trait implemented in named.rs. A call
    // that names no method of the class (`missing`) and recursion are dropped.
    assert_eq!(self_calls_of(&snap, graph, "total"), ["count", "name"]);
    assert_eq!(self_calls_of(&snap, graph, "each"), ["count"]);
    let each = snap.classes[graph]
        .methods
        .iter()
        .find(|m| m.name == "each")
        .expect("each");
    assert_eq!(each.calls_self_in_loop, ["count"]);
    // A block's method calling back into the type is folded too.
    assert_eq!(self_calls_of(&snap, graph, "name"), ["count"]);
    assert!(!snap
        .links
        .contains_key(&(graph.to_string(), graph.to_string())));
}

#[test]
fn rust_method_kinds_after_assembly() {
    let files: &[(&str, &str)] = &[
        ("src/lib.rs", "pub mod shop;\n"),
        (
            "src/shop.rs",
            r#"pub struct Shop { name: String, flag: bool, static_like: u8 }
impl Shop {
    pub fn new() -> Self { todo!() }
    pub fn from_name(name: &str) -> Self { todo!() }
    fn build() -> Self { todo!() }
    pub fn name(&self) -> &str { &self.name }
    pub fn set_name(&mut self, name: String) {}
    pub fn name_mut(&mut self) -> &mut String { &mut self.name }
    pub fn get_name(&self) -> &str { &self.name }
    pub fn is_flag(&self) -> bool { self.flag }
    pub fn flag(&self, other: bool) -> bool { other }
    pub fn set_missing(&mut self, v: u8) {}
    fn static_like() -> u8 { 0 }
    fn secret(&self) {}
    pub fn work(&self) {}
}
impl std::fmt::Display for Shop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { todo!() }
}
"#,
        ),
    ];
    let snap = snapshot(files);
    let kinds = class_methods(&snap, "crate.shop.Shop");
    let expected: Vec<(String, MethodKind)> = [
        ("new", MethodKind::Constructor),
        ("from_name", MethodKind::Factory),
        // A private factory stays a factory: the reader's kind comes before the helper rule.
        ("build", MethodKind::Factory),
        ("name", MethodKind::Accessor),
        ("set_name", MethodKind::Accessor),
        ("name_mut", MethodKind::Accessor),
        ("get_name", MethodKind::Accessor),
        ("is_flag", MethodKind::Accessor),
        // Named like a field but with a parameter: no accessor.
        ("flag", MethodKind::Operation),
        ("set_missing", MethodKind::Operation),
        // Named like a field but without `self`: a private function, so a helper.
        ("static_like", MethodKind::Helper),
        ("secret", MethodKind::Helper),
        ("work", MethodKind::Operation),
        ("fmt", MethodKind::Override),
    ]
    .iter()
    .map(|(n, k)| (n.to_string(), *k))
    .collect();
    assert_eq!(kinds, expected);
}

#[test]
fn the_tool_reads_its_own_source() {
    // The current files on disk, not a commit: the reader must cope with all of them.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("readable dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let relative = path
                    .strip_prefix(root.parent().expect("parent"))
                    .expect("below the crate")
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push((relative, std::fs::read_to_string(&path).expect("utf-8")));
            }
        }
    }
    let own = Project {
        paths: files.iter().map(|(p, _)| p.clone()).collect(),
        crates: [("shape".to_string(), "crate".to_string())].into(),
        ..Project::default()
    };
    let rust = RustExtractor;
    let units: Vec<Unit> = files
        .iter()
        .filter(|(p, _)| rust.is_source_file(p))
        .map(|(p, s)| unit_in(p, s, &own))
        .collect();
    let snap = assemble(
        &RustAssembly,
        &units,
        BTreeSet::new(),
        &ClassRoles::default(),
        &MemberKinds::default(),
    );
    let assemble_fn = snap.classes["crate.extract.assemble.assemble"]
        .methods
        .iter()
        .find(|m| m.name == "assemble")
        .expect("extract::assemble::assemble");
    assert!(assemble_fn.complexity.branches >= 1);
    assert!(snap
        .classes
        .contains_key("crate.extract.rust.build.Builder"));
    assert!(snap.classes.contains_key("crate.cli.Cli"));
    assert!(
        snap.classes.keys().all(|k| !k.contains(".tests")),
        "test modules are left out"
    );
    // The command line reaches the library through `shape::...`.
    let main_calls = snap
        .links
        .get(&(
            "crate.cli.cli".to_string(),
            "crate.graph.build.build".to_string(),
        ))
        .expect("the command line calls the library");
    assert!(main_calls
        .calls
        .iter()
        .any(|c| c.method == "snapshot_graph"));
}

#[test]
fn a_change_to_one_type_leaves_the_others_of_its_file_unchanged() {
    let before = parse(
        "src/m.rs",
        "pub struct A { x: u8 }
pub struct B;
impl B { fn f(&self) {} }
",
    );
    let after = parse(
        "src/m.rs",
        "pub struct A { x: u8 }
pub struct B;
impl B { fn f(&self) { g(); } }
",
    );
    assert_eq!(decl(&before, "A").digest, decl(&after, "A").digest);
    assert_ne!(decl(&before, "B").digest, decl(&after, "B").digest);
    assert_eq!(decl(&before, "A").digest.len(), 16);
}

// ----- other crates -----

#[test]
fn each_type_notes_the_other_crates_its_code_names() {
    let file = parse(
        "src/store.rs",
        "use serde::{Deserialize, Serialize};\nuse serde_json as json;\nuse std::fmt;\nuse crate::model::Graph;\nuse rayon::prelude::*;\nmod local { pub fn f() {} }\n\n#[derive(Serialize)]\npub struct Saved { at: chrono::DateTime<chrono::Utc> }\n\npub struct Plain { g: Graph }\n\nimpl Plain {\n    pub fn load(&self, text: &str) -> usize { let v: json::Value = json::from_str(text).unwrap(); local::f(); fmt::format(format_args!(\"\")); T::default(); 0 }\n}\n",
    );
    let externals =
        |name: &str| -> Vec<String> { decl(&file, name).externals.iter().cloned().collect() };
    // The derive names `Serialize`, brought in from `serde`; a field names `chrono` by path. The
    // glob from `rayon` counts for every type of the module.
    assert_eq!(externals("Saved"), ["chrono", "rayon", "serde"]);
    // A renamed crate is noted by its real root; `std`, the project's own paths and an inline
    // module are no crate. A generic parameter is noted, and later matches nothing.
    assert_eq!(externals("Plain"), ["T", "rayon", "serde_json"]);
}
