//! The Java reader: finds the package, the imports and the top-level types of a source file.
//!
//! It works on the tokens from [`lexer`], not on the raw text, so keywords inside
//! comments and strings are ignored. This module finds where each top-level declaration starts;
//! [`decl`] reads the declaration itself (header and members), and [`pom`] the build file.

pub mod assembly;
pub mod decl;
pub mod lexer;
pub mod libraries;
pub mod pom;

use self::decl::Parser;
use self::lexer::lex;
use crate::extract::contract::{BuildFacts, Import, LanguageExtractor, ParsedFile, Project};
use crate::extract::syntax::complexity::Keywords;
use crate::extract::syntax::doc;
use crate::extract::syntax::token::{Lexed, Token};
use anyhow::Result;

/// The Java words and signs that the complexity counter looks for (see
/// [`complexity`](crate::extract::syntax::complexity) and `docs/graph-format.md`).
pub const JAVA_KEYWORDS: Keywords = Keywords {
    decisions: &["if", "catch"],
    loops: &["for", "while", "do"],
    blocks: &["else", "switch", "try", "finally", "synchronized"],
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
    loop_methods: &["forEach", "forEachOrdered", "removeIf"],
    stream_methods: &[
        "map",
        "filter",
        "flatMap",
        "mapToInt",
        "mapToLong",
        "mapToDouble",
        "mapToObj",
        "peek",
        "anyMatch",
        "allMatch",
        "noneMatch",
        "reduce",
        "takeWhile",
        "dropWhile",
    ],
    stream_sources: &[
        "stream",
        "parallelStream",
        "Stream",
        "IntStream",
        "LongStream",
        "DoubleStream",
    ],
    expression_starters: &[],
    wildcard_words: &["extends", "super"],
    catch_all_arm: None,
};

/// The Java implementation of [`LanguageExtractor`].
pub struct JavaExtractor;

impl LanguageExtractor for JavaExtractor {
    /// Java files below a `src/main/java` directory, at any depth in the repository.
    fn is_source_file(&self, path: &str) -> bool {
        path.ends_with(".java")
            && (path.starts_with("src/main/java/") || path.contains("/src/main/java/"))
    }

    /// Maven build files: `pom.xml` at any depth.
    fn is_build_file(&self, path: &str) -> bool {
        path == "pom.xml" || path.ends_with("/pom.xml")
    }

    fn read_build_file(&self, _path: &str, text: &str) -> Result<BuildFacts> {
        Ok(BuildFacts {
            libraries: pom::dependencies(text)?,
            ..BuildFacts::default()
        })
    }

    fn parse(&self, _path: &str, source: &str, _project: &Project) -> ParsedFile {
        parse_java(source)
    }
}

/// Reads one Java source file.
pub fn parse_java(source: &str) -> ParsedFile {
    let lexed = lex(source);
    let tokens = &lexed.tokens;
    let mut parser = Parser::new(source, tokens, &lexed.docs);
    let mut file = ParsedFile {
        lines: source.lines().count(),
        ..ParsedFile::default()
    };
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;
    // Index of the first token (modifier or annotation) of the declaration being read.
    let mut decl_start: Option<usize> = None;

    let mut i = 0;
    while i < tokens.len() {
        let at_top = brace_depth == 0 && paren_depth == 0;
        match tokens[i].token {
            Token::Ident("package") if at_top && file.package.is_empty() => {
                let (name, end) = read_dotted_name(&lexed, i + 1);
                file.package = name;
                // The Javadoc of a package-info.java sits before the annotations, if any.
                file.package_summary = doc_before(&lexed, decl_start.unwrap_or(i), source)
                    .map(doc::javadoc_summary)
                    .unwrap_or_default();
                decl_start = None; // annotations before `package` belong to the package
                i = skip_statement(&lexed, end);
                continue;
            }
            Token::Ident("import") if at_top => {
                let (import, end) = read_import(&lexed, i + 1);
                file.imports.push(import);
                decl_start = None;
                i = skip_statement(&lexed, end);
                continue;
            }
            Token::Ident(keyword @ ("class" | "interface" | "enum" | "record")) if at_top => {
                if is_type_start(&lexed, i, keyword) {
                    let start = decl_start.unwrap_or(i);
                    if let Some((mut decl, end)) = parser.parse_type(start, i) {
                        decl.summary = doc_before(&lexed, start, source)
                            .map(doc::javadoc_summary)
                            .unwrap_or_default();
                        file.types.push(decl);
                        decl_start = None;
                        i = end;
                        continue;
                    }
                }
            }
            Token::Symbol('{') => brace_depth += 1,
            Token::Symbol('}') => brace_depth = brace_depth.saturating_sub(1),
            Token::Symbol('(') => paren_depth += 1,
            Token::Symbol(')') => paren_depth = paren_depth.saturating_sub(1),
            Token::Symbol(';') if at_top => {
                decl_start = None;
                i += 1;
                continue;
            }
            _ => {}
        }
        if at_top && decl_start.is_none() {
            decl_start = Some(i);
        }
        i += 1;
    }
    file
}

/// The doc comment that sits directly before the token at `first`: after the previous token,
/// before this one. Returns its text.
fn doc_before<'s>(lexed: &Lexed<'_>, first: usize, source: &'s str) -> Option<&'s str> {
    let tokens = &lexed.tokens;
    let starts = tokens[first].start;
    let previous_end = if first == 0 { 0 } else { tokens[first - 1].end };
    lexed
        .docs
        .iter()
        .rev()
        .find(|&&(from, to)| from >= previous_end && to <= starts)
        .map(|&(from, to)| &source[from..to])
}

/// Whether the keyword at `tokens[at]` really starts a type declaration.
///
/// `record` is only a keyword when followed by `Name(` or `Name<`; elsewhere it is an ordinary
/// identifier.
fn is_type_start(lexed: &Lexed<'_>, at: usize, keyword: &str) -> bool {
    let tokens = &lexed.tokens;
    if !matches!(tokens.get(at + 1).map(|t| t.token), Some(Token::Ident(_))) {
        return false;
    }
    keyword != "record"
        || matches!(
            tokens.get(at + 2).map(|t| t.token),
            Some(Token::Symbol('(' | '<'))
        )
}

/// Reads `a.b.c` starting at `start`. Returns the dotted name and the index after it.
fn read_dotted_name(lexed: &Lexed<'_>, start: usize) -> (String, usize) {
    let mut name = String::new();
    let mut i = start;
    while let Some(spanned) = lexed.tokens.get(i) {
        match spanned.token {
            Token::Ident(segment) => name.push_str(segment),
            Token::Symbol('.') => name.push('.'),
            _ => break,
        }
        i += 1;
    }
    (name, i)
}

/// Reads the part of an import after the `import` keyword: `[static] a.b.C` or `a.b.*`.
fn read_import(lexed: &Lexed<'_>, start: usize) -> (Import, usize) {
    let tokens = &lexed.tokens;
    let mut i = start;
    let is_static = matches!(tokens.get(i).map(|t| t.token), Some(Token::Ident("static")));
    if is_static {
        i += 1;
    }
    let (mut path, end) = read_dotted_name(lexed, i);
    let wildcard = matches!(tokens.get(end).map(|t| t.token), Some(Token::Symbol('*')));
    if wildcard {
        // `a.b.` + `*`: drop the dot that was read before the star.
        path.pop();
    }
    let import = Import {
        path,
        is_static,
        wildcard,
    };
    (import, end + usize::from(wildcard))
}

/// Returns the index after the next `;`, or the end of the tokens if there is none.
fn skip_statement(lexed: &Lexed<'_>, start: usize) -> usize {
    let tokens = &lexed.tokens;
    tokens[start.min(tokens.len())..]
        .iter()
        .position(|t| t.token == Token::Symbol(';'))
        .map_or(tokens.len(), |offset| start + offset + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClassType, Relation, Visibility};

    fn names(file: &ParsedFile) -> Vec<&str> {
        file.types.iter().map(|t| t.name.as_str()).collect()
    }

    /// The names used with `relation` in the first type, sorted and without duplicates.
    fn used(file: &ParsedFile, relation: Relation) -> Vec<String> {
        let mut found: Vec<String> = file.types[0]
            .refs
            .iter()
            .filter(|r| r.relation == relation)
            .map(|r| r.name.clone())
            .collect();
        found.sort();
        found.dedup();
        found
    }

    fn signatures(file: &ParsedFile) -> Vec<&str> {
        file.types[0]
            .methods
            .iter()
            .map(|m| m.signature.as_str())
            .collect()
    }

    #[test]
    fn package_imports_and_class() {
        let file = parse_java(
            "package com.x.a;\n\nimport java.util.List;\nimport static com.x.b.Util.helper;\nimport com.x.c.*;\n\npublic class Foo {\n}\n",
        );
        assert_eq!(file.package, "com.x.a");
        assert_eq!(file.lines, 8);
        assert_eq!(names(&file), ["Foo"]);
        assert_eq!(
            file.imports,
            [
                Import {
                    path: "java.util.List".into(),
                    is_static: false,
                    wildcard: false
                },
                Import {
                    path: "com.x.b.Util.helper".into(),
                    is_static: true,
                    wildcard: false
                },
                Import {
                    path: "com.x.c".into(),
                    is_static: false,
                    wildcard: true
                },
            ]
        );
    }

    #[test]
    fn static_wildcard_import() {
        let file = parse_java("package p; import static a.B.*; class C {}");
        assert_eq!(
            file.imports,
            [Import {
                path: "a.B".into(),
                is_static: true,
                wildcard: true
            }]
        );
    }

    #[test]
    fn keywords_in_comments_and_strings_are_ignored() {
        let src = r#"
// import fake.Line;
/* package fake.block; class Fake {} */
package real.pkg;
import real.Imported; // import trailing.Comment;
public class Real {
    String s = "class Fake2 { } import nope.Nope;";
    char c = '"';
    String t = """
        interface Fake3 { }
        import nope.Block;
        """;
}
"#;
        let file = parse_java(src);
        assert_eq!(file.package, "real.pkg");
        assert_eq!(names(&file), ["Real"]);
        assert_eq!(file.imports.len(), 1);
        assert_eq!(file.imports[0].path, "real.Imported");
        assert!(!file.types[0].loose.contains("Fake2"));
        assert_eq!(file.types[0].fields.len(), 3);
    }

    #[test]
    fn annotations_before_package_and_class() {
        let src = "@Deprecated\n@Generated(\"x\")\npackage a.b;\n@SuppressWarnings(\"all\") @Named(Other.class)\npublic final class Foo {}";
        let file = parse_java(src);
        assert_eq!(file.package, "a.b");
        assert_eq!(names(&file), ["Foo"]);
        assert_eq!(file.types[0].annotations, ["SuppressWarnings", "Named"]);
        // Annotation arguments are loose identifiers of the type.
        assert!(file.types[0].loose.contains("Other"));
        assert!(!file.types[0].loose.contains("Deprecated"));
        assert_eq!(
            used(&file, Relation::Annotated),
            ["Named", "SuppressWarnings"]
        );
    }

    #[test]
    fn class_literal_in_annotation_is_not_a_declaration() {
        let file = parse_java("package p;\n@Foo(Bar.class)\nenum E { A, B }");
        assert_eq!(names(&file), ["E"]);
        assert_eq!(file.types[0].kind, ClassType::Enum);
    }

    #[test]
    fn generics_extends_and_implements() {
        let file = parse_java(
            "package p;\npublic abstract class Repo<T extends Entity & Comparable<T>, ID> extends Base<T> implements Store<T, ID>, Closeable {\n  <R> R run(Function<T, R> f) { return null; }\n}",
        );
        assert_eq!(names(&file), ["Repo"]);
        let decl = &file.types[0];
        assert!(decl.is_abstract);
        assert_eq!(decl.supertypes, ["Base", "Store", "Closeable"]);
        assert_eq!(used(&file, Relation::Extends), ["Base", "T"]);
        assert_eq!(
            used(&file, Relation::Implements),
            ["Closeable", "ID", "Store", "T"]
        );
        // The type-parameter bound is not a specific relation: it stays loose.
        assert!(decl.loose.contains("Entity"));
        assert_eq!(signatures(&file), ["run(Function<T, R> f): R"]);
    }

    #[test]
    fn records_enums_interfaces_and_annotation_types() {
        let src = "package p;\nrecord Point<T>(int x, T y) {}\ninterface Shape { }\nenum Color { RED }\n@interface Marker { }\n";
        let file = parse_java(src);
        assert_eq!(names(&file), ["Point", "Shape", "Color", "Marker"]);
        let kinds: Vec<_> = file.types.iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            [
                ClassType::Record,
                ClassType::Interface,
                ClassType::Enum,
                ClassType::Annotation
            ]
        );
    }

    #[test]
    fn record_components_are_fields_and_holds() {
        let file = parse_java(
            "package p;\npublic record Order(@NotNull String id, List<Item> items, Money... prices) implements Comparable<Order> {\n  public Order { check(); }\n  Money total() { return null; }\n}",
        );
        let fields: Vec<_> = file.types[0]
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.type_name.as_str()))
            .collect();
        assert_eq!(
            fields,
            [
                ("id", "String"),
                ("items", "List<Item>"),
                ("prices", "Money[]")
            ]
        );
        assert_eq!(
            used(&file, Relation::Holds),
            ["Item", "List", "Money", "String"]
        );
        assert_eq!(used(&file, Relation::Implements), ["Comparable", "Order"]);
        assert_eq!(used(&file, Relation::Annotated), ["NotNull"]);
        // The compact constructor is skipped; `total` is listed.
        assert_eq!(signatures(&file), ["total(): Money"]);
    }

    #[test]
    fn record_as_a_plain_identifier_is_not_a_declaration() {
        let file =
            parse_java("package p;\nclass A { void f() { Object record = null; record = 1; } }");
        assert_eq!(names(&file), ["A"]);
    }

    #[test]
    fn nested_types_are_skipped_but_their_names_stay_loose() {
        let src = "package p;\npublic class Outer {\n  static class Inner { void hidden() {} int x; }\n  interface Callback { }\n  enum Mode { A }\n  record R(int a) { }\n  @interface Tag { }\n  void shown() { }\n}\n";
        let file = parse_java(src);
        assert_eq!(names(&file), ["Outer"]);
        assert_eq!(signatures(&file), ["shown(): void"]);
        assert!(file.types[0].fields.is_empty());
        assert!(file.types[0].loose.contains("Inner"));
    }

    #[test]
    fn several_top_level_types_keep_their_own_names() {
        let src = "package p;\nclass A { B b; }\nclass B { C c; }\nclass C { }\n";
        let file = parse_java(src);
        assert_eq!(names(&file), ["A", "B", "C"]);
        assert_eq!(file.types[0].fields[0].type_name, "B");
        assert!(!file.types[0].loose.contains("C"));
        assert_eq!(file.types[1].fields[0].type_name, "C");
    }

    #[test]
    fn identifiers_in_imports_are_not_code() {
        let file = parse_java("package p;\nimport q.Hidden;\nclass A { }");
        assert!(!file.types[0].loose.contains("Hidden"));
    }

    #[test]
    fn default_package_and_package_info() {
        assert_eq!(parse_java("class A {}").package, "");
        let info = parse_java("/** Docs here. More. */\n@Deprecated\npackage a.b;\n");
        assert_eq!(info.package, "a.b");
        assert_eq!(info.package_summary, "Docs here.");
        assert!(info.types.is_empty());
    }

    #[test]
    fn unterminated_class_is_still_reported() {
        assert_eq!(
            names(&parse_java("package p;\nclass A { void f() {")),
            ["A"]
        );
    }

    #[test]
    fn fields_with_generics_arrays_and_several_declarators() {
        let src = "package p;\nclass A {\n  private final Map<String, List<Bar>> index = new HashMap<String, List<Bar>>();\n  static int[] a = {1, 2}, b[] = new int[3][];\n  @Autowired private Baz baz;\n  String s = \"x;y\", t;\n}";
        let file = parse_java(src);
        let fields: Vec<_> = file.types[0]
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.type_name.as_str(), f.is_static))
            .collect();
        assert_eq!(
            fields,
            [
                ("index", "Map<String, List<Bar>>", false),
                ("a", "int[]", true),
                ("b", "int[][]", true),
                ("baz", "Baz", false),
                ("s", "String", false),
                ("t", "String", false),
            ]
        );
        assert_eq!(
            used(&file, Relation::Holds),
            ["Bar", "Baz", "List", "Map", "String", "int"]
        );
        assert_eq!(
            used(&file, Relation::Creates),
            ["Bar", "HashMap", "List", "String", "int"]
        );
        assert_eq!(used(&file, Relation::Annotated), ["Autowired"]);
    }

    #[test]
    fn methods_constructors_and_multi_line_signatures() {
        let src = r#"package p;
public class Billing {
    private final Repo repo;

    @Inject
    public Billing(Repo repo, @Named("x") final Clock... clocks) throws IOException {
        this.repo = repo;
    }

    public <T extends Item> List<T> charge(
            Order order,
            RetryPolicy retry
    ) throws PaymentException, TimeoutException {
        Runnable r = () -> { new Thread(() -> {}).start(); };
        Object o = new Object() { void inner() { } };
        return null;
    }

    protected static void helper(int[] values, String... names) { }
    abstract void gone();
    void legacy()[] { }
}"#;
        let file = parse_java(src);
        assert_eq!(
            signatures(&file),
            [
                "Billing(Repo repo, Clock... clocks)",
                "charge(Order order, RetryPolicy retry): List<T>",
                "helper(int[] values, String... names): void",
                "gone(): void",
                "legacy(): void",
            ]
        );
        let methods = &file.types[0].methods;
        assert!(methods[0].constructor);
        assert_eq!(methods[0].visibility, Visibility::Public);
        assert_eq!(methods[0].line, 5, "starts at the annotation");
        assert_eq!(methods[0].lines, 4);
        assert_eq!(methods[1].line, 10);
        assert_eq!(methods[1].lines, 8);
        assert_eq!(methods[2].visibility, Visibility::Protected);
        assert!(methods[2].is_static);
        assert_eq!(methods[3].visibility, Visibility::Package);
        assert_eq!(methods[1].key, "charge(Order,RetryPolicy)");
        assert_eq!(
            used(&file, Relation::Takes),
            ["Clock", "Order", "Repo", "RetryPolicy", "String", "int"]
        );
        assert_eq!(used(&file, Relation::Returns), ["List", "T", "void"]);
        assert_eq!(
            used(&file, Relation::Throws),
            ["IOException", "PaymentException", "TimeoutException"]
        );
        assert_eq!(used(&file, Relation::Creates), ["Object", "Thread"]);
        assert_eq!(used(&file, Relation::Annotated), ["Inject", "Named"]);
    }

    #[test]
    fn interface_with_default_and_static_methods_and_constants() {
        let src = "package p;\npublic interface Shape extends Drawable, Named {\n  int SIDES = 4;\n  double area();\n  default String describe(Locale l) { return \"a\" + area(); }\n  static Shape unit() { return null; }\n  private void hidden() { }\n}";
        let file = parse_java(src);
        let decl = &file.types[0];
        assert_eq!(decl.kind, ClassType::Interface);
        assert_eq!(used(&file, Relation::Extends), ["Drawable", "Named"]);
        assert_eq!(decl.fields.len(), 1);
        assert!(decl.fields[0].is_static);
        let methods: Vec<_> = decl
            .methods
            .iter()
            .map(|m| (m.name.as_str(), m.visibility, m.is_static))
            .collect();
        assert_eq!(
            methods,
            [
                ("area", Visibility::Public, false),
                ("describe", Visibility::Public, false),
                ("unit", Visibility::Public, true),
                ("hidden", Visibility::Private, false),
            ]
        );
    }

    #[test]
    fn enum_with_constant_bodies_fields_and_constructor() {
        let src = "package p;\npublic enum Op implements IntBinaryOperator {\n  ADD(\"+\") { int apply(int a, int b) { return a + b; } },\n  SUB(\"-\") { int apply(int a, int b) { return a - b; } };\n  private final String sign;\n  Op(String sign) { this.sign = sign; }\n  public String sign() { return sign; }\n}";
        let file = parse_java(src);
        let decl = &file.types[0];
        assert_eq!(decl.kind, ClassType::Enum);
        let fields: Vec<_> = decl.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(fields, ["sign"], "enum constants are not fields");
        assert_eq!(signatures(&file), ["Op(String sign)", "sign(): String"]);
        assert_eq!(decl.supertypes, ["IntBinaryOperator"]);
    }

    #[test]
    fn enum_without_members_after_constants() {
        let file = parse_java("package p;\nenum E { A, B, C }\nclass After {}");
        assert_eq!(names(&file), ["E", "After"]);
        assert!(file.types[0].methods.is_empty());
    }

    #[test]
    fn annotation_members_with_default_values() {
        let file = parse_java(
            "package p;\n@Retention(RUNTIME)\n@interface Tag {\n  String value() default \"x\";\n  Class<?>[] types() default {A.class, B.class};\n}",
        );
        assert_eq!(
            signatures(&file),
            ["value(): String", "types(): Class<?>[]"]
        );
    }

    #[test]
    fn lambdas_anonymous_classes_and_braces_in_strings_keep_the_balance() {
        let src = "package p;\nclass A {\n  void f() {\n    list.forEach(x -> { if (x) { g(\"}\"); } });\n    new Thread() { public void run() { char c = '}'; } }.start();\n  }\n  void after() { }\n}\nclass B { }";
        let file = parse_java(src);
        assert_eq!(names(&file), ["A", "B"]);
        assert_eq!(signatures(&file), ["f(): void", "after(): void"]);
    }

    #[test]
    fn initialiser_blocks_and_static_blocks_are_not_members() {
        let file =
            parse_java("package p;\nclass A {\n  static { init(); }\n  { other(); }\n  int x;\n}");
        assert_eq!(file.types[0].fields.len(), 1);
        assert!(file.types[0].methods.is_empty());
    }

    #[test]
    fn javadoc_before_annotations_gives_the_summary() {
        let src = "package p;\nimport q.R;\n\n/**\n * Does {@link R} things. More text.\n * @author x\n */\n@Service\npublic class A { }\n\n/* not doc */\nclass B { }\n\n/** Doc of C. */\n// comment between\nclass C { }\n/** Orphan. */\n\nint x;\nclass D { }";
        let file = parse_java(src);
        let summaries: Vec<_> = file.types.iter().map(|t| t.summary.as_str()).collect();
        assert_eq!(summaries, ["Does R things.", "", "Doc of C.", ""]);
    }

    #[test]
    fn javadoc_words_are_not_code() {
        let src = "package p;\n/** Uses Hidden and class Fake. */\nclass A { }";
        let file = parse_java(src);
        assert!(!file.types[0].loose.contains("Hidden"));
        assert_eq!(names(&file), ["A"]);
    }

    #[test]
    fn local_variables_and_casts_stay_loose_and_static_calls_are_calls() {
        let src = "package p;
class A {
  void f(Object o) {
    Local l = (Cast) o;
    Util.run();
  }
}";
        let file = parse_java(src);
        for name in ["Local", "Cast"] {
            assert!(file.types[0].loose.contains(name), "{name} should be loose");
        }
        assert!(
            !file.types[0].loose.contains("Util"),
            "Util is a call receiver"
        );
        assert!(
            !file.types[0].loose.contains("Object"),
            "Object is a parameter type"
        );
    }

    #[test]
    fn broken_member_does_not_stop_the_parse() {
        let file = parse_java("package p;\nclass A {\n  int = ;\n  void ok() { }\n}");
        assert_eq!(signatures(&file), ["ok(): void"]);
    }

    #[test]
    fn only_files_below_src_main_java_are_sources() {
        let java = JavaExtractor;
        assert!(java.is_source_file("src/main/java/a/B.java"));
        assert!(java.is_source_file("backend/src/main/java/a/B.java"));
        assert!(!java.is_source_file("backend/src/test/java/a/BTest.java"));
        assert!(!java.is_source_file("backend/src/main/java/a/readme.md"));
    }

    // ----- calls -----

    /// The `(receiver type, method)` pairs found in the first type, in order of appearance.
    fn calls(source: &str) -> Vec<(String, String)> {
        parse_java(source).types[0]
            .calls
            .iter()
            .map(|c| (c.type_name.clone(), c.method.clone()))
            .collect()
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(t, m)| ((*t).to_string(), (*m).to_string()))
            .collect()
    }

    #[test]
    fn calls_on_fields_this_fields_and_parameters() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  private Bar bar;\n  void run(Baz baz) {\n    foo.one();\n    this.bar.two();\n    baz.three();\n    foo.one();\n  }\n}";
        assert_eq!(
            calls(src),
            pairs(&[("Foo", "one"), ("Bar", "two"), ("Baz", "three")]),
            "each call once"
        );
    }

    #[test]
    fn calls_on_typed_locals_loops_resources_catches_and_patterns() {
        let src = "package p;\nclass A {\n  void run(Object o) {\n    Local l = make();\n    l.a();\n    for (Item i : items) { i.b(); }\n    try (Res r = open()) { r.c(); } catch (Boom e) { e.d(); }\n    if (o instanceof Pat q) { q.e(); }\n    list.forEach((Lam x) -> x.f());\n  }\n}";
        assert_eq!(
            calls(src),
            pairs(&[
                ("Local", "a"),
                ("Item", "b"),
                ("Res", "c"),
                ("Boom", "d"),
                ("Pat", "e"),
                ("Lam", "f"),
            ])
        );
    }

    #[test]
    fn method_references_count_but_constructor_references_do_not() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  void run() {\n    list.forEach(foo::accept);\n    list.stream().map(Util::wrap).map(Box::new).toList();\n    list.forEach(this::own);\n  }\n}";
        assert_eq!(calls(src), pairs(&[("Foo", "accept"), ("Util", "wrap")]));
    }

    #[test]
    fn static_calls_count_but_enum_constants_and_constants_do_not() {
        let src = "package p;\nclass A {\n  void run() {\n    Util.go();\n    Status s = Status.ACTIVE;\n    int m = Util.MAX;\n    String n = Status.ACTIVE.name();\n    Util.other();\n  }\n}";
        let file = parse_java(src);
        assert_eq!(calls(src), pairs(&[("Util", "go"), ("Util", "other")]));
        // `Util` was consumed by the calls; `Status` is still an ordinary reference.
        let loose = &file.types[0].loose;
        assert!(loose.contains("Status"));
        assert!(loose.contains("Util"), "`Util.MAX` still mentions Util");
    }

    #[test]
    fn a_static_call_replaces_the_plain_reference() {
        let file = parse_java("package p;\nclass A {\n  void run() { Util.go(); }\n}");
        assert!(!file.types[0].loose.contains("Util"));
    }

    #[test]
    fn super_calls_go_to_the_superclass() {
        let src = "package p;\nclass A extends Base implements Port {\n  void run() {\n    super.init();\n    Port.super.hello();\n    Runnable r = super::start;\n  }\n}";
        assert_eq!(
            calls(src),
            pairs(&[("Base", "init"), ("Port", "hello"), ("Base", "start")])
        );
    }

    #[test]
    fn locals_shadow_parameters_which_shadow_fields() {
        let src = "package p;\nclass A {\n  private Field svc;\n  void param(Param svc) {\n    svc.a();\n  }\n  void local(Param svc) {\n    Local svc = null;\n    svc.b();\n  }\n  void plain() {\n    svc.c();\n    this.svc.d();\n  }\n  void block() {\n    { Inner svc = null; svc.e(); }\n    svc.f();\n  }\n}";
        assert_eq!(
            calls(src),
            pairs(&[
                ("Param", "a"),
                ("Local", "b"),
                ("Field", "c"),
                ("Field", "d"),
                ("Inner", "e"),
                ("Field", "f"),
            ])
        );
    }

    #[test]
    fn this_field_lookup_ignores_locals_of_the_same_name() {
        let src = "package p;\nclass A {\n  private Field svc;\n  void run() {\n    Local svc = null;\n    this.svc.a();\n    svc.b();\n  }\n}";
        assert_eq!(calls(src), pairs(&[("Field", "a"), ("Local", "b")]));
    }

    #[test]
    fn var_untyped_lambda_parameters_and_arrays_are_skipped() {
        let src = "package p;\nclass A {\n  private Foo x;\n  private Foo[] arr;\n  void run() {\n    var x = make();\n    x.a();\n    arr.clone();\n  }\n  void lambdas() {\n    list.forEach(x -> x.b());\n    list.forEach((x, y) -> x.c());\n  }\n}";
        // `var x` and the lambda parameters hide the field `x`; the array gives no call.
        assert_eq!(calls(src), pairs(&[]));
    }

    #[test]
    fn generic_containers_are_calls_on_the_container() {
        let src = "package p;\nclass A {\n  private List<Foo> foos;\n  private Map<String, Foo> byName;\n  void run(Foo f) {\n    foos.add(f);\n    byName.get(\"x\").go();\n    for (Foo item : foos) { item.go(); }\n  }\n}";
        assert_eq!(
            calls(src),
            pairs(&[("List", "add"), ("Map", "get"), ("Foo", "go")])
        );
    }

    #[test]
    fn chained_calls_are_seen_only_at_the_first_receiver() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  void run() {\n    foo.first().second().third();\n    a.b.c();\n  }\n}";
        assert_eq!(calls(src), pairs(&[("Foo", "first")]));
    }

    #[test]
    fn calls_inside_lambdas_anonymous_classes_initialisers_and_constructors() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  private Runnable job = () -> foo.inField();\n  static { Util.boot(); }\n  A(Bar bar) { bar.init(); }\n  void run() {\n    Runnable r = () -> foo.inLambda();\n    new Thread() { public void run() { foo.inAnon(); } }.start();\n  }\n}";
        assert_eq!(
            calls(src),
            pairs(&[
                ("Foo", "inField"),
                ("Util", "boot"),
                ("Bar", "init"),
                ("Foo", "inLambda"),
                ("Foo", "inAnon"),
            ])
        );
    }

    #[test]
    fn calls_in_nested_types_and_unqualified_calls_are_not_seen() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  void run() { own(); helper(); }\n  static class N { void m(Other o) { o.go(); } }\n}";
        assert_eq!(calls(src), pairs(&[]));
    }

    #[test]
    fn keywords_are_not_mistaken_for_declarations() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  Object run() {\n    if (x) return foo.a();\n    throw foo.b();\n  }\n}";
        assert_eq!(calls(src), pairs(&[("Foo", "a"), ("Foo", "b")]));
    }

    // ----- which method makes a call, and calls to the own class -----

    /// `(method, callers)` for the calls in the first type.
    fn callers(source: &str) -> Vec<(String, Vec<String>)> {
        parse_java(source).types[0]
            .calls
            .iter()
            .map(|c| (c.method.clone(), c.callers.clone()))
            .collect()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn two_methods_calling_the_same_target_method_are_both_listed_in_source_order() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  void first() { foo.record(); }\n  void second() { foo.other(); foo.record(); }\n  void first(int x) { foo.record(); }\n}";
        assert_eq!(
            callers(src),
            [
                ("record".to_string(), strings(&["first", "second"])),
                ("other".to_string(), strings(&["second"])),
            ],
            "overloads share one name, each listed once"
        );
    }

    #[test]
    fn a_constructor_is_listed_under_the_class_name() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  A(Foo foo) { foo.init(); }\n  void run() { foo.init(); }\n}";
        assert_eq!(callers(src), [("init".to_string(), strings(&["A", "run"]))]);
    }

    #[test]
    fn calls_in_initialisers_have_no_caller() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  private Object o = foo.inField();\n  static { Util.boot(); }\n  void run() { foo.inField(); }\n}";
        assert_eq!(
            callers(src),
            [
                ("inField".to_string(), strings(&["run"])),
                ("boot".to_string(), strings(&[])),
            ]
        );
        // A call made only outside methods has an empty list.
        let only = "package p;\nclass B {\n  private Foo foo;\n  private Object o = foo.once();\n}";
        assert_eq!(callers(only), [("once".to_string(), strings(&[]))]);
    }

    #[test]
    fn a_call_inside_a_lambda_or_anonymous_class_counts_for_the_method() {
        let src = "package p;\nclass A {\n  private Foo foo;\n  void run() {\n    list.forEach(x -> foo.inLambda());\n    new Thread() { public void run() { foo.inAnon(); } }.start();\n  }\n}";
        assert_eq!(
            callers(src),
            [
                ("inLambda".to_string(), strings(&["run"])),
                ("inAnon".to_string(), strings(&["run"])),
            ]
        );
    }

    /// `(method, callsSelf)` for every method and constructor of the first type.
    fn self_calls(source: &str) -> Vec<(String, Vec<String>)> {
        parse_java(source).types[0]
            .methods
            .iter()
            .map(|m| (m.name.clone(), m.calls_self.clone()))
            .collect()
    }

    #[test]
    fn unqualified_and_this_calls_to_own_methods_are_listed_once_in_order() {
        let src = "package p;\nclass A {\n  A() { setup(); }\n  void run() {\n    validate(1);\n    this.save();\n    validate(2);\n    list.forEach(x -> helper(x));\n  }\n  void setup() { }\n  void validate(int x) { }\n  void save() { }\n  void helper(Object o) { }\n}";
        assert_eq!(
            self_calls(src),
            [
                ("A".to_string(), strings(&["setup"])),
                ("run".to_string(), strings(&["validate", "save", "helper"])),
                ("setup".to_string(), strings(&[])),
                ("validate".to_string(), strings(&[])),
                ("save".to_string(), strings(&[])),
                ("helper".to_string(), strings(&[])),
            ]
        );
    }

    #[test]
    fn names_that_are_not_methods_of_the_class_are_ignored() {
        let src = "package p;\nclass A {\n  void run() {\n    external(1);\n    this.other();\n    Util.helper();\n    foo.known();\n    new Known();\n  }\n  void known() { }\n}";
        // `known` is a method here, but `foo.known()` has a receiver and `new Known()` is a
        // constructor call: neither counts.
        assert_eq!(
            self_calls(src),
            [
                ("run".to_string(), strings(&[])),
                ("known".to_string(), strings(&[]))
            ]
        );
    }

    #[test]
    fn recursion_is_not_listed_but_calls_to_overloads_by_other_methods_are() {
        let src = "package p;\nclass A {\n  int fact(int n) { return n < 2 ? 1 : n * fact(n - 1); }\n  int twice(int n) { return this.twice(n - 1) + other(n); }\n  int other(int n) { return fact(n); }\n}";
        assert_eq!(
            self_calls(src),
            [
                ("fact".to_string(), strings(&[])),
                ("twice".to_string(), strings(&["other"])),
                ("other".to_string(), strings(&["fact"])),
            ]
        );
    }

    // ----- method summaries and HTTP endpoints -----

    /// `(name, summary)` of every method of the first type.
    fn summaries(source: &str) -> Vec<(String, String)> {
        parse_java(source).types[0]
            .methods
            .iter()
            .map(|m| (m.name.clone(), m.summary.clone()))
            .collect()
    }

    /// `(name, verb, path)` of the methods with an endpoint.
    fn endpoints(source: &str) -> Vec<(String, String, String)> {
        parse_java(source).types[0]
            .methods
            .iter()
            .filter_map(|m| {
                m.http
                    .as_ref()
                    .map(|h| (m.name.clone(), h.verb.clone(), h.path.clone()))
            })
            .collect()
    }

    fn endpoint(name: &str, verb: &str, path: &str) -> (String, String, String) {
        (name.to_string(), verb.to_string(), path.to_string())
    }

    #[test]
    fn method_summary_is_the_first_sentence_of_the_javadoc_before_it() {
        let src = "package p;\nclass A {\n  /** Finds {@link Foo} by id. Slow. */\n  Foo find() { return null; }\n\n  /**\n   * Saves the thing.\n   *\n   * @param x the thing\n   * @return nothing\n   */\n  @Deprecated\n  public void save(Object x) { }\n\n  void plain() { }\n\n  /* not a doc comment */\n  void ordinary() { }\n\n  /** Builds it. */\n  A() { }\n}";
        assert_eq!(
            summaries(src),
            [
                ("find".to_string(), "Finds Foo by id.".to_string()),
                ("save".to_string(), "Saves the thing.".to_string()),
                ("plain".to_string(), String::new()),
                ("ordinary".to_string(), String::new()),
                ("A".to_string(), "Builds it.".to_string()),
            ]
        );
    }

    // ----- characterization: which doc comment belongs to a declaration -----

    fn type_summaries(source: &str) -> Vec<String> {
        parse_java(source)
            .types
            .iter()
            .map(|t| t.summary.clone())
            .collect()
    }

    #[test]
    fn of_two_docs_in_a_row_the_last_one_is_the_summary() {
        let src = "package p;\n/** First. */\n/** Second. */\nclass A {\n  /** One. */\n  /** Two. */\n  void run() { }\n}";
        assert_eq!(type_summaries(src), ["Second."]);
        assert_eq!(summaries(src), [("run".to_string(), "Two.".to_string())]);
    }

    #[test]
    fn a_blank_line_between_the_doc_and_the_declaration_does_not_matter() {
        let src =
            "package p;\n/** Kept. */\n\n\nclass A {\n  /** Also kept. */\n\n  void run() { }\n}";
        assert_eq!(type_summaries(src), ["Kept."]);
        assert_eq!(
            summaries(src),
            [("run".to_string(), "Also kept.".to_string())]
        );
    }

    #[test]
    fn a_doc_counts_before_the_annotations_but_not_between_them_and_the_declaration() {
        let src = "package p;\n/** Before. */\n@Service\nclass A {\n  /** Before too. */\n  @Deprecated\n  void a() { }\n  @Deprecated\n  /** After. */\n  void b() { }\n}\n@Service\n/** After. */\nclass B { }";
        assert_eq!(type_summaries(src), ["Before.", ""]);
        assert_eq!(
            summaries(src),
            [
                ("a".to_string(), "Before too.".to_string()),
                ("b".to_string(), String::new())
            ]
        );
    }

    #[test]
    fn javadoc_of_a_field_is_not_the_summary_of_the_next_method() {
        let src = "package p;\nclass A {\n  /** About the field. */\n  int x;\n  void run() { }\n}";
        assert_eq!(summaries(src), [("run".to_string(), String::new())]);
    }

    #[test]
    fn mapping_annotation_forms_give_verb_and_path() {
        let src = "package p;\n@RestController\n@RequestMapping(\"/api/items\")\nclass A {\n  @GetMapping\n  void list() { }\n  @GetMapping(\"/x\")\n  void a() { }\n  @PostMapping(value = \"/{id}/y\")\n  void b() { }\n  @PutMapping(path = \"z\", produces = \"text/plain\")\n  void c() { }\n  @DeleteMapping({\"/first\", \"/second\"})\n  void d() { }\n  @PatchMapping(value = {\"/p1\", \"/p2\"})\n  void e() { }\n  void notAnEndpoint() { }\n}";
        assert_eq!(
            endpoints(src),
            [
                endpoint("list", "GET", "/api/items"),
                endpoint("a", "GET", "/api/items/x"),
                endpoint("b", "POST", "/api/items/{id}/y"),
                endpoint("c", "PUT", "/api/items/z"),
                endpoint("d", "DELETE", "/api/items/first"),
                endpoint("e", "PATCH", "/api/items/p1"),
            ]
        );
    }

    #[test]
    fn request_mapping_verb_comes_from_the_method_argument() {
        let src = "package p;\nclass A {\n  @RequestMapping(\"/any\")\n  void any() { }\n  @RequestMapping(method = RequestMethod.POST)\n  void post() { }\n  @RequestMapping(value = \"/v\", method = {RequestMethod.PUT, RequestMethod.PATCH})\n  void put() { }\n}";
        assert_eq!(
            endpoints(src),
            [
                endpoint("any", "ANY", "/any"),
                endpoint("post", "POST", "/"),
                endpoint("put", "PUT", "/v"),
            ]
        );
    }

    #[test]
    fn slashes_are_joined_singly() {
        let src = "package p;\n@RequestMapping(\"api/\")\nclass A {\n  @GetMapping(\"/x\")\n  void a() { }\n  @GetMapping(\"y/\")\n  void b() { }\n}";
        assert_eq!(
            endpoints(src),
            [
                endpoint("a", "GET", "/api/x"),
                endpoint("b", "GET", "/api/y/")
            ]
        );
    }

    #[test]
    fn non_literal_paths_are_copied_as_written() {
        let src = "package p;\n@RequestMapping(Routes.BASE)\nclass A {\n  @GetMapping(Routes.ITEMS + \"/all\")\n  void a() { }\n  @GetMapping(\"/lit\")\n  void b() { }\n}";
        assert_eq!(
            endpoints(src),
            [
                endpoint("a", "GET", "Routes.BASE/Routes.ITEMS + \"/all\""),
                endpoint("b", "GET", "Routes.BASE/lit"),
            ]
        );
    }

    #[test]
    fn a_mapping_without_class_prefix_and_other_annotations_with_arguments() {
        let src = "package p;\nclass A {\n  @PreAuthorize(\"hasRole('x')\") @GetMapping(\"/solo\")\n  void a() { }\n  @Operation(summary = \"s\")\n  void b() { }\n}";
        assert_eq!(endpoints(src), [endpoint("a", "GET", "/solo")]);
        // The annotation name lists are unchanged.
        assert_eq!(
            parse_java(src).types[0].methods[0].annotations,
            ["PreAuthorize", "GetMapping"]
        );
    }

    #[test]
    fn parameter_annotations_do_not_become_endpoints() {
        let src = "package p;\nclass A {\n  void a(@PathVariable(\"id\") String id) { }\n}";
        assert!(endpoints(src).is_empty());
    }

    #[test]
    fn operation_summary_is_the_fallback_when_there_is_no_javadoc() {
        let src = "package p;\nclass A {\n  @Operation(summary = \"  Lists things  \", description = \"long\")\n  void only() { }\n\n  /** Javadoc wins. */\n  @Operation(summary = \"From the annotation\")\n  void both() { }\n\n  @Operation(description = \"no summary here\")\n  void without() { }\n\n  @Operation(summary = \"Part one, \" + \"part two\")\n  void joined() { }\n\n  @Operation(summary = TEXT)\n  void constant() { }\n\n  @Operation(summary = \"a\" + TEXT)\n  void mixed() { }\n\n  @Operation\n  void bare() { }\n}";
        assert_eq!(
            summaries(src),
            [
                ("only".to_string(), "Lists things".to_string()),
                ("both".to_string(), "Javadoc wins.".to_string()),
                ("without".to_string(), String::new()),
                ("joined".to_string(), "Part one, part two".to_string()),
                ("constant".to_string(), String::new()),
                ("mixed".to_string(), String::new()),
                ("bare".to_string(), String::new()),
            ]
        );
    }
}
