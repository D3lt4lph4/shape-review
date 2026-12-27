//! From parsed files to classes and links, for any language: the steps are written here once,
//! and what a language answers or does on its own comes through its [`AssemblyRules`].

mod index;
mod kinds;
pub mod libraries;
mod links;
pub mod roles;
pub mod rules;
mod snapshot;
pub mod source;

pub use self::index::Index;
use self::kinds::assign_kinds;
pub use self::kinds::field_kind;
use self::links::resolve_links;
pub use self::rules::{AssemblyRules, Declared};
pub use self::snapshot::{CallTarget, ClassInfo, LinkInfo, Snapshot, Unit};
use crate::extract::assemble::roles::{ClassRoles, MemberKinds};
use crate::extract::contract::TypeDecl;
use crate::extract::functional_model::StatedModel;
use std::collections::{BTreeMap, BTreeSet};

/// Builds the snapshot from the parsed files of one language: one class per top-level type,
/// then the links.
pub fn assemble(
    rules: &dyn AssemblyRules,
    units: &[Unit],
    libraries: BTreeSet<String>,
    class_roles: &ClassRoles,
    member_kinds: &MemberKinds,
) -> Snapshot {
    let mut classes = BTreeMap::new();
    // Each declared type, with the unit and declaration it came from. The references borrow
    // from `units`, so nothing is copied.
    let mut declared: Vec<Declared<'_>> = Vec::new();
    // Methods added to types declared elsewhere (Rust `impl` blocks in another file).
    let mut extensions: Vec<(&Unit, &TypeDecl)> = Vec::new();
    for unit in units {
        for decl in &unit.parsed.types {
            if decl.target.is_some() {
                extensions.push((unit, decl));
                continue;
            }
            let package = decl.package.as_deref().unwrap_or(&unit.parsed.package);
            let fqn = decl
                .id
                .clone()
                .unwrap_or_else(|| qualify(package, &decl.name));
            // Two files declaring the same name: the first one wins.
            if classes.contains_key(&fqn) {
                continue;
            }
            classes.insert(
                fqn.clone(),
                ClassInfo {
                    fqn: fqn.clone(),
                    name: decl.name.clone(),
                    package: package.to_string(),
                    file: unit.path.clone(),
                    blob: if decl.digest.is_empty() {
                        unit.blob.clone()
                    } else {
                        decl.digest.clone()
                    },
                    lines: if decl.lines > 0 {
                        decl.lines
                    } else {
                        unit.parsed.lines
                    },
                    kind: decl.kind,
                    is_abstract: decl.is_abstract,
                    annotations: decl.annotations.clone(),
                    role: class_roles.role_for(decl),
                    summary: decl.summary.clone(),
                    fields: decl.fields.clone(),
                    methods: decl.methods.clone(),
                    language: unit.parsed.language,
                },
            );
            declared.push((fqn, unit, decl));
        }
    }
    let attached = rules.before_kinds(&mut classes, &declared, &extensions, class_roles);
    assign_kinds(&mut classes, &declared, member_kinds, rules);
    declared.extend(attached);
    rules.after_kinds(&mut classes, &declared, units);
    let links = resolve_links(&classes, &declared, rules);
    let externals = libraries::externals(&declared, rules);
    let package_summaries = units
        .iter()
        .filter(|unit| !unit.parsed.package_summary.is_empty())
        .map(|unit| {
            (
                unit.parsed.package.clone(),
                unit.parsed.package_summary.clone(),
            )
        })
        .collect();
    Snapshot {
        classes,
        libraries,
        package_summaries,
        links,
        externals,
        uses: BTreeSet::new(),
        stated_model: StatedModel::Absent,
    }
}

fn qualify(package: &str, name: &str) -> String {
    if package.is_empty() {
        name.to_string()
    } else {
        format!("{package}.{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::contract::{Import, Language, ParsedFile, TypeRef};
    use crate::extract::java;
    use crate::model::{Complexity, FieldKind, MethodKind, Relation, Visibility};

    fn unit(path: &str, package: &str, imports: Vec<Import>, types: Vec<TypeDecl>) -> Unit {
        Unit {
            path: path.into(),
            blob: format!("blob-{path}"),
            parsed: ParsedFile {
                package: package.into(),
                imports,
                types,
                lines: 10,
                package_summary: String::new(),
                language: Language::Java,
                routes: Vec::new(),
            },
        }
    }

    /// A type that uses these names loosely.
    fn ty(name: &str, loose: &[&str]) -> TypeDecl {
        TypeDecl {
            name: name.into(),
            loose: loose.iter().map(|s| (*s).into()).collect(),
            ..TypeDecl::default()
        }
    }

    /// A type with specific uses of names.
    fn ty_refs(name: &str, refs: &[(&str, Relation)]) -> TypeDecl {
        TypeDecl {
            name: name.into(),
            refs: refs
                .iter()
                .map(|(n, r)| TypeRef {
                    name: (*n).into(),
                    relation: *r,
                })
                .collect(),
            ..TypeDecl::default()
        }
    }

    fn import(path: &str, is_static: bool, wildcard: bool) -> Import {
        Import {
            path: path.into(),
            is_static,
            wildcard,
        }
    }

    fn build(units: &[Unit]) -> Snapshot {
        let lang = units.first().map_or(Language::Java, |u| u.parsed.language);
        let tables = crate::extract::Tables::default();
        let rules = crate::extract::assembly_rules(lang, &tables);
        assemble(
            &*rules,
            units,
            BTreeSet::new(),
            &ClassRoles::default(),
            &MemberKinds::default(),
        )
    }

    fn link(from: &str, to: &str) -> (String, String) {
        (from.to_string(), to.to_string())
    }

    fn relations(snap: &Snapshot, from: &str, to: &str) -> Vec<Relation> {
        snap.links
            .get(&link(from, to))
            .map(|info| info.relations.iter().copied().collect())
            .unwrap_or_default()
    }

    #[test]
    fn imports_nested_types_and_static_members_link_to_the_owner() {
        let units = [
            unit(
                "A.java",
                "p.a",
                vec![
                    import("p.b.Outer.Inner", false, false),
                    import("p.b.Util.helper", true, false),
                    import("p.b.Consts", true, true),
                    import("java.util.List", false, false),
                ],
                vec![ty("A", &[])],
            ),
            unit("Outer.java", "p.b", vec![], vec![ty("Outer", &[])]),
            unit("Util.java", "p.b", vec![], vec![ty("Util", &[])]),
            unit("Consts.java", "p.b", vec![], vec![ty("Consts", &[])]),
        ];
        let snap = build(&units);
        let keys: BTreeSet<_> = snap.links.keys().cloned().collect();
        let expected: BTreeSet<_> = [
            link("p.a.A", "p.b.Outer"),
            link("p.a.A", "p.b.Util"),
            link("p.a.A", "p.b.Consts"),
        ]
        .into();
        assert_eq!(keys, expected);
        // An import that nothing else explains is a plain reference.
        assert_eq!(
            relations(&snap, "p.a.A", "p.b.Util"),
            [Relation::References]
        );
    }

    #[test]
    fn plain_wildcard_links_to_every_class_of_the_package_but_static_does_not() {
        let units = [
            unit(
                "A.java",
                "p.a",
                vec![import("p.b", false, true)],
                vec![ty("A", &[])],
            ),
            unit("B1.java", "p.b", vec![], vec![ty("B1", &[])]),
            unit("B2.java", "p.b", vec![], vec![ty("B2", &[])]),
            unit(
                "C.java",
                "p.a",
                vec![import("p.b", true, true)],
                vec![ty("C", &[])],
            ),
        ];
        let snap = build(&units);
        assert!(snap.links.contains_key(&link("p.a.A", "p.b.B1")));
        assert!(snap.links.contains_key(&link("p.a.A", "p.b.B2")));
        assert!(snap.links.keys().all(|(from, _)| from != "p.a.C"));
    }

    #[test]
    fn same_package_use_links_without_self_links() {
        let units = [
            unit("A.java", "p", vec![], vec![ty("A", &["A", "B", "Other"])]),
            unit("B.java", "p", vec![], vec![ty("B", &["B"])]),
        ];
        let snap = build(&units);
        assert_eq!(snap.links.len(), 1);
        assert_eq!(relations(&snap, "p.A", "p.B"), [Relation::References]);
    }

    #[test]
    fn duplicate_links_are_stored_once() {
        // The same target reached by a direct import, a wildcard import and a repeated import.
        let imports = vec![
            import("q.B", false, false),
            import("q", false, true),
            import("q.B", false, false),
        ];
        let units = [
            unit("A.java", "p", imports, vec![ty("A", &[])]),
            unit("B.java", "q", vec![], vec![ty("B", &[])]),
        ];
        assert_eq!(build(&units).links.len(), 1);
    }

    #[test]
    fn specific_relations_are_collected_and_replace_the_plain_reference() {
        let units = [
            unit(
                "A.java",
                "p",
                vec![import("q.B", false, false)],
                vec![ty_refs(
                    "A",
                    &[
                        ("B", Relation::Takes),
                        ("B", Relation::Holds),
                        ("B", Relation::Takes),
                        ("Unknown", Relation::Returns),
                    ],
                )],
            ),
            unit("B.java", "q", vec![], vec![ty("B", &[])]),
        ];
        let snap = build(&units);
        assert_eq!(
            relations(&snap, "p.A", "q.B"),
            [Relation::Holds, Relation::Takes]
        );
        assert_eq!(snap.links.len(), 1, "an unknown name makes no link");
    }

    #[test]
    fn explicit_import_wins_over_the_same_package_and_wildcards() {
        let units = [
            unit(
                "A.java",
                "p",
                vec![import("q.B", false, false), import("r", false, true)],
                vec![ty_refs(
                    "A",
                    &[("B", Relation::Holds), ("C", Relation::Holds)],
                )],
            ),
            unit("B.java", "q", vec![], vec![ty("B", &[])]),
            unit("B2.java", "p", vec![], vec![ty("B", &[])]),
            unit("C.java", "r", vec![], vec![ty("C", &[])]),
        ];
        let snap = build(&units);
        assert_eq!(relations(&snap, "p.A", "q.B"), [Relation::Holds]);
        assert_eq!(relations(&snap, "p.A", "r.C"), [Relation::Holds]);
        assert!(!snap.links.contains_key(&link("p.A", "p.B")));
    }

    // ----- characterization: how a name is resolved -----

    #[test]
    fn the_same_package_wins_over_a_wildcard_import() {
        let units = [
            unit(
                "A.java",
                "p",
                vec![import("r", false, true)],
                vec![ty_refs("A", &[("B", Relation::Holds)])],
            ),
            unit("B.java", "p", vec![], vec![ty("B", &[])]),
            unit("RB.java", "r", vec![], vec![ty("B", &[])]),
        ];
        let snap = build(&units);
        assert_eq!(relations(&snap, "p.A", "p.B"), [Relation::Holds]);
        // The wildcard still links to every class of its package, as a plain reference.
        assert_eq!(relations(&snap, "p.A", "r.B"), [Relation::References]);
    }

    /// A unit of `language` that declares the one type `decl`.
    fn unit_in(
        language: Language,
        path: &str,
        package: &str,
        decl: TypeDecl,
        imports: Vec<Import>,
    ) -> Unit {
        let mut unit = unit(path, package, imports, vec![decl]);
        unit.parsed.language = language;
        unit
    }

    #[test]
    fn a_rust_path_drops_trailing_segments_to_find_its_class() {
        let user = ty_refs(
            "user",
            &[
                ("crate::model::Graph::Variant", Relation::Holds),
                ("crate::model::Graph::new::deeper", Relation::Takes),
                ("crate::model", Relation::Returns),
                ("crate::other::Thing", Relation::Creates),
            ],
        );
        let units = [
            unit_in(Language::Rust, "src/user.rs", "crate.user", user, vec![]),
            unit_in(
                Language::Rust,
                "src/model.rs",
                "crate.model",
                ty("Graph", &[]),
                vec![],
            ),
        ];
        let snap = build(&units);
        assert_eq!(
            relations(&snap, "crate.user.user", "crate.model.Graph"),
            [Relation::Holds, Relation::Takes]
        );
        // `crate::model` names no class (only `crate.model.Graph` is one): no link.
        assert_eq!(snap.links.len(), 1);
    }

    #[test]
    fn a_rust_import_alone_makes_no_link() {
        let units = [
            unit_in(
                Language::Rust,
                "src/user.rs",
                "crate.user",
                ty("user", &[]),
                vec![import("crate.model.Graph", false, false)],
            ),
            unit_in(
                Language::Rust,
                "src/model.rs",
                "crate.model",
                ty("Graph", &[]),
                vec![],
            ),
        ];
        assert!(build(&units).links.is_empty());
    }

    #[test]
    fn a_typescript_name_must_match_a_class_exactly() {
        let user = ty_refs(
            "user",
            &[
                ("web::types::Task", Relation::Holds),
                ("web::types::Task::extra", Relation::Takes),
                ("web.types.Task", Relation::Returns),
                ("Task", Relation::Creates),
            ],
        );
        let units = [
            unit_in(
                Language::TypeScript,
                "web/src/user.ts",
                "web",
                user,
                vec![import("web.types.Task", false, false)],
            ),
            unit_in(
                Language::TypeScript,
                "web/src/types/task.ts",
                "web.types",
                ty("Task", &[]),
                vec![],
            ),
        ];
        let snap = build(&units);
        // A longer path does not fall back to a shorter one, and a bare name is not looked up in
        // the imports. A name already joined with dots matches as well.
        assert_eq!(
            relations(&snap, "web.user", "web.types.Task"),
            [Relation::Holds, Relation::Returns]
        );
        assert_eq!(snap.links.len(), 1);
    }

    #[test]
    fn two_types_in_one_file_become_two_classes_sharing_the_file() {
        let units = [unit(
            "A.java",
            "p",
            vec![],
            vec![ty("A", &["Helper"]), ty("Helper", &[])],
        )];
        let snap = build(&units);
        assert_eq!(snap.classes.len(), 2);
        assert_eq!(snap.classes["p.A"].file, snap.classes["p.Helper"].file);
        assert!(snap.links.contains_key(&link("p.A", "p.Helper")));
    }

    #[test]
    fn package_info_files_give_summaries_but_no_classes() {
        let mut info = unit("p/package-info.java", "p", vec![], vec![]);
        info.parsed.package_summary = "About p.".into();
        let units = [info, unit("A.java", "p", vec![], vec![ty("A", &[])])];
        let snap = build(&units);
        assert_eq!(snap.classes.len(), 1);
        assert_eq!(snap.package_summaries["p"], "About p.");
    }

    // ----- member kinds -----

    /// Builds a snapshot from Java sources `(path, text)`, with a small set of role and member
    /// rules.
    fn snapshot_of(sources: &[(&str, &str)]) -> Snapshot {
        let roles = ClassRoles::parse(
            "[[rules]]\nannotation = \"Service\"\nrole = \"Service\"\n\n[[rules]]\nsuffix = \"Dto\"\nrole = \"DTO\"\n\n[[rules]]\nannotation = \"Entity\"\nrole = \"Entity\"\n",
        )
        .expect("valid roles");
        let kinds = MemberKinds::parse(
            "endpoint_annotations = [\"GetMapping\", \"Bean\", \"Scheduled\"]\ninjection_annotations = [\"Autowired\", \"Value\"]\n",
        )
        .expect("valid kinds");
        let units: Vec<Unit> = sources
            .iter()
            .map(|(path, text)| Unit {
                path: (*path).into(),
                blob: format!("blob-{path}"),
                parsed: java::parse_java(text),
            })
            .collect();
        assemble(
            &java::assembly::JavaAssembly::without_libraries(),
            &units,
            BTreeSet::new(),
            &roles,
            &kinds,
        )
    }

    fn field_kinds(snap: &Snapshot, class: &str) -> Vec<(String, FieldKind)> {
        snap.classes[class]
            .fields
            .iter()
            .map(|f| (f.name.clone(), f.kind))
            .collect()
    }

    fn method_kinds(snap: &Snapshot, class: &str) -> Vec<(String, MethodKind)> {
        snap.classes[class]
            .methods
            .iter()
            .map(|m| (m.name.clone(), m.kind))
            .collect()
    }

    fn kind_of_field(snap: &Snapshot, class: &str, field: &str) -> FieldKind {
        field_kinds(snap, class)
            .into_iter()
            .find(|(name, _)| name == field)
            .map(|(_, kind)| kind)
            .unwrap_or_else(|| panic!("no field {field}"))
    }

    const FIELD_SOURCES: &[(&str, &str)] = &[
        (
            "p/Svc.java",
            "package p;\n@Service\npublic class Svc { }\n",
        ),
        (
            "p/OrderDto.java",
            "package p;\npublic class OrderDto { }\n",
        ),
        ("p/Color.java", "package p;\npublic enum Color { RED }\n"),
        (
            "p/Money.java",
            "package p;\npublic record Money(int cents) { }\n",
        ),
        (
            "p/Holder.java",
            "package p;\nimport java.util.List;\npublic class Holder {\n  private static final String NAME = \"x\";\n  private static final Svc SHARED = null;\n  static int counter;\n  private final Svc service;\n  private List<Svc> services;\n  private OrderDto dto;\n  private Color color;\n  private Money money;\n  @Autowired private Object injected;\n  @Value(\"${x}\") private String setting;\n  private String name;\n  private int[] numbers;\n}\n",
        ),
        (
            "p/Pair.java",
            "package p;\npublic record Pair(String left, Svc right, Color color) { static final int MAX = 3; static int seen; }\n",
        ),
        (
            "p/Api.java",
            "package p;\npublic interface Api {\n  int LIMIT = 5;\n  Svc DEFAULT = null;\n}\n",
        ),
    ];

    #[test]
    fn field_kinds_follow_the_rules_in_order() {
        let snap = snapshot_of(FIELD_SOURCES);
        let kind = |field: &str| kind_of_field(&snap, "p.Holder", field);
        // static + final wins over everything, even a service type.
        assert_eq!(kind("NAME"), FieldKind::Constant);
        assert_eq!(kind("SHARED"), FieldKind::Constant);
        // A static field that is not final is state, whatever its type.
        assert_eq!(kind("counter"), FieldKind::State);
        // A project class that is not plain data is a dependency, also inside a container.
        assert_eq!(kind("service"), FieldKind::Dependency);
        assert_eq!(kind("services"), FieldKind::Dependency);
        // Plain data (DTO, enum, record without role) is not.
        assert_eq!(kind("dto"), FieldKind::State);
        assert_eq!(kind("color"), FieldKind::State);
        assert_eq!(kind("money"), FieldKind::State);
        // An injection annotation makes a dependency whatever the type.
        assert_eq!(kind("injected"), FieldKind::Dependency);
        assert_eq!(kind("setting"), FieldKind::Dependency);
        assert_eq!(kind("name"), FieldKind::State);
        assert_eq!(kind("numbers"), FieldKind::State);
    }

    #[test]
    fn record_components_are_components_unless_they_are_dependencies() {
        let snap = snapshot_of(FIELD_SOURCES);
        let kinds = field_kinds(&snap, "p.Pair");
        let kind = |name: &str| kinds.iter().find(|(n, _)| n == name).expect("field").1;
        assert_eq!(kind("left"), FieldKind::Component);
        assert_eq!(kind("color"), FieldKind::Component);
        // The dependency rule comes before the component rule.
        assert_eq!(kind("right"), FieldKind::Dependency);
        assert_eq!(kind("MAX"), FieldKind::Constant);
        assert_eq!(kind("seen"), FieldKind::State);
    }

    #[test]
    fn interface_fields_are_constants() {
        let snap = snapshot_of(FIELD_SOURCES);
        assert_eq!(kind_of_field(&snap, "p.Api", "LIMIT"), FieldKind::Constant);
        assert_eq!(
            kind_of_field(&snap, "p.Api", "DEFAULT"),
            FieldKind::Constant
        );
        let field = &snap.classes["p.Api"].fields[0];
        assert!(field.is_static && field.is_final);
        assert_eq!(field.visibility, Visibility::Public);
    }

    #[test]
    fn field_modifiers_and_annotations_are_recorded() {
        let snap = snapshot_of(FIELD_SOURCES);
        let fields = &snap.classes["p.Holder"].fields;
        let injected = fields.iter().find(|f| f.name == "injected").expect("field");
        assert_eq!(injected.annotations, ["Autowired"]);
        assert_eq!(injected.visibility, Visibility::Private);
        assert!(!injected.is_final);
        let counter = fields.iter().find(|f| f.name == "counter").expect("field");
        assert_eq!(counter.visibility, Visibility::Package);
        assert!(counter.is_static);
        let service = fields.iter().find(|f| f.name == "service").expect("field");
        assert!(service.is_final);
    }

    const METHOD_SOURCE: &str = "package p;
@Service
public class Shop implements Named {
    private String name;
    private boolean active;
    private int count;

    private Shop() { }
    public Shop(String name) { }

    @GetMapping(\"/x\")
    public String list() { return null; }
    @Bean
    Object makeBean() { return null; }
    @Scheduled(cron = \"0 * * * * *\")
    private void tick() { }

    public String getName() { return name; }
    @Override
    public boolean isActive() { return active; }
    public void setCount(int count) { }
    public String getMissing() { return null; }
    public String get() { return null; }
    public String getname() { return null; }

    @Override
    public String toString() { return \"\"; }

    public static Shop of(String name) { return null; }
    private static Shop hidden() { return null; }
    static <T> Shop generic(T t) { return null; }
    public static Other other() { return null; }
    private static void util() { }

    private void helper() { }
    protected void run() { }
    void plain() { }
}
";

    #[test]
    fn method_kinds_follow_the_rules_in_order() {
        let snap = snapshot_of(&[("p/Shop.java", METHOD_SOURCE)]);
        let kind = |name: &str| {
            snap.classes["p.Shop"]
                .methods
                .iter()
                .find(|m| m.name == name && !m.constructor)
                .map(|m| m.kind)
                .unwrap_or_else(|| panic!("no method {name}"))
        };
        // Both constructors are constructors, even the private one.
        let constructors: Vec<_> = snap.classes["p.Shop"]
            .methods
            .iter()
            .filter(|m| m.constructor)
            .map(|m| m.kind)
            .collect();
        assert_eq!(
            constructors,
            [MethodKind::Constructor, MethodKind::Constructor]
        );
        // Entry-point annotations win, even on a private method.
        assert_eq!(kind("list"), MethodKind::Endpoint);
        assert_eq!(kind("makeBean"), MethodKind::Endpoint);
        assert_eq!(kind("tick"), MethodKind::Endpoint);
        // Accessors of real fields; an overriding getter is still an accessor.
        assert_eq!(kind("getName"), MethodKind::Accessor);
        assert_eq!(kind("isActive"), MethodKind::Accessor);
        assert_eq!(kind("setCount"), MethodKind::Accessor);
        // No such field, or not a getter name: an ordinary operation.
        assert_eq!(kind("getMissing"), MethodKind::Operation);
        assert_eq!(kind("get"), MethodKind::Operation);
        assert_eq!(kind("getname"), MethodKind::Operation);
        assert_eq!(kind("toString"), MethodKind::Override);
        // A static method returning the class is a factory, even when private or generic.
        assert_eq!(kind("of"), MethodKind::Factory);
        assert_eq!(kind("hidden"), MethodKind::Factory);
        assert_eq!(kind("generic"), MethodKind::Factory);
        assert_eq!(kind("other"), MethodKind::Operation);
        assert_eq!(kind("util"), MethodKind::Helper);
        assert_eq!(kind("helper"), MethodKind::Helper);
        assert_eq!(kind("run"), MethodKind::Operation);
        assert_eq!(kind("plain"), MethodKind::Operation);
    }

    #[test]
    fn method_annotations_and_abstract_are_recorded() {
        let snap = snapshot_of(&[(
            "p/Base.java",
            "package p;\npublic abstract class Base {\n  @Override @Deprecated public String toString() { return \"\"; }\n  abstract void todo();\n  void done() { }\n}\n",
        )]);
        let methods = &snap.classes["p.Base"].methods;
        assert_eq!(methods[0].annotations, ["Override", "Deprecated"]);
        assert!(!methods[0].is_abstract);
        assert!(methods[1].is_abstract);
        assert!(!methods[2].is_abstract);
    }

    #[test]
    fn interface_methods_are_abstract_unless_default_or_static() {
        let snap = snapshot_of(&[(
            "p/Port.java",
            "package p;\npublic interface Port {\n  void send();\n  default void ping() { }\n  static Port none() { return null; }\n}\n",
        )]);
        let flags: Vec<_> = snap.classes["p.Port"]
            .methods
            .iter()
            .map(|m| (m.name.as_str(), m.is_abstract, m.kind))
            .collect();
        assert_eq!(
            flags,
            [
                ("send", true, MethodKind::Operation),
                ("ping", false, MethodKind::Operation),
                ("none", false, MethodKind::Factory),
            ]
        );
    }

    #[test]
    fn record_methods_named_like_components_are_accessors() {
        let snap = snapshot_of(&[(
            "p/Point.java",
            "package p;\npublic record Point(int x, int y) {\n  public int x() { return x; }\n  public double length() { return 0; }\n  public static Point origin() { return null; }\n}\n",
        )]);
        let kinds = method_kinds(&snap, "p.Point");
        assert_eq!(
            kinds,
            [
                ("x".to_string(), MethodKind::Accessor),
                ("length".to_string(), MethodKind::Operation),
                ("origin".to_string(), MethodKind::Factory),
            ]
        );
    }

    #[test]
    fn lombok_does_not_invent_members() {
        let snap = snapshot_of(&[(
            "p/Person.java",
            "package p;\n@Data\n@RequiredArgsConstructor\n@AllArgsConstructor\npublic class Person {\n  private String name;\n  private int age;\n}\n",
        )]);
        assert_eq!(snap.classes["p.Person"].fields.len(), 2);
        assert!(snap.classes["p.Person"].methods.is_empty());
    }

    #[test]
    fn missing_member_kinds_table_is_all_defaults() {
        let kinds = MemberKinds::default();
        assert!(!kinds.is_entry_point(&["GetMapping".to_string()]));
        assert!(!kinds.is_injection(&["Autowired".to_string()]));
    }

    #[test]
    fn calls_become_a_relation_and_a_method_list_on_the_link() {
        let snap = snapshot_of(&[
            (
                "p/Client.java",
                "package p;
import q.Repo;
import q.Util;
class Client {
  private final Repo repo;
  void run(Helper h) {
    repo.save();
    Util.format();
    repo.find();
    repo.save();
    h.assist();
    own();
  }
  void own() { }
}",
            ),
            (
                "q/Repo.java",
                "package q;
public class Repo { }",
            ),
            (
                "q/Util.java",
                "package q;
public class Util { }",
            ),
            (
                "p/Helper.java",
                "package p;
class Helper { }",
            ),
        ]);
        let repo = &snap.links[&link("p.Client", "q.Repo")];
        assert_eq!(
            repo.relations.iter().copied().collect::<Vec<_>>(),
            [Relation::Holds, Relation::Calls]
        );
        let methods = |info: &LinkInfo| -> Vec<String> {
            info.calls.iter().map(|t| t.method.clone()).collect()
        };
        assert_eq!(
            methods(repo),
            ["save", "find"],
            "each once, in order of appearance"
        );
        assert_eq!(repo.calls[0].from, ["run"]);
        // A static call is a call and no longer a plain reference.
        let util = &snap.links[&link("p.Client", "q.Util")];
        assert_eq!(
            util.relations.iter().copied().collect::<Vec<_>>(),
            [Relation::Calls]
        );
        assert_eq!(methods(util), ["format"]);
        // A parameter is both taken and called.
        let helper = &snap.links[&link("p.Client", "p.Helper")];
        assert_eq!(
            helper.relations.iter().copied().collect::<Vec<_>>(),
            [Relation::Takes, Relation::Calls]
        );
        // Calls to the class itself make no link.
        assert!(!snap.links.contains_key(&link("p.Client", "p.Client")));
    }

    #[test]
    fn calls_to_unknown_classes_and_through_containers_make_no_link() {
        let snap = snapshot_of(&[
            (
                "p/Client.java",
                "package p;
class Client {
  private java.util.List<Item> items;
  void run() {
    items.add(null);
    Missing.go();
  }
}",
            ),
            (
                "p/Item.java",
                "package p;
class Item { }",
            ),
        ]);
        let item = &snap.links[&link("p.Client", "p.Item")];
        assert_eq!(
            item.relations.iter().copied().collect::<Vec<_>>(),
            [Relation::Holds]
        );
        assert!(item.calls.is_empty());
        assert_eq!(snap.links.len(), 1);
    }

    #[test]
    fn the_set_of_linked_pairs_does_not_depend_on_call_detection() {
        // `Util` is only used in a static call: it must still be linked.
        let snap = snapshot_of(&[
            (
                "p/A.java",
                "package p;
class A { void f() { Util.go(); } }",
            ),
            (
                "p/Util.java",
                "package p;
class Util { }",
            ),
        ]);
        assert!(snap.links.contains_key(&link("p.A", "p.Util")));
    }

    #[test]
    fn calls_made_in_a_loop_are_noted_with_their_callers() {
        let snap = snapshot_of(&[
            (
                "p/Client.java",
                "package p;
class Client {
  private final Repo repo;
  void run(java.util.List<Item> items) {
    for (Item item : items) {
      repo.save(item);
      check(item);
    }
    repo.flush();
    tidy();
  }
  void once() { repo.save(null); check(null); }
  void each(java.util.List<Item> items) { items.forEach(i -> repo.flush()); }
  void check(Item item) { }
  void tidy() { }
}",
            ),
            (
                "p/Repo.java",
                "package p;
class Repo { }",
            ),
            (
                "p/Item.java",
                "package p;
class Item { }",
            ),
        ]);
        let repo = &snap.links[&link("p.Client", "p.Repo")];
        let target = |name: &str| {
            repo.calls
                .iter()
                .find(|t| t.method == name)
                .unwrap_or_else(|| panic!("no call {name}"))
        };
        // `once` also calls save, but not in a loop.
        assert_eq!(target("save").from, ["run", "once"]);
        assert_eq!(target("save").in_loop, ["run"]);
        // `run` calls flush after its loop; `each` calls it per element.
        assert_eq!(target("flush").from, ["run", "each"]);
        assert_eq!(target("flush").in_loop, ["each"]);
        let method = |name: &str| {
            snap.classes["p.Client"]
                .methods
                .iter()
                .find(|m| m.name == name)
                .unwrap_or_else(|| panic!("no method {name}"))
                .clone()
        };
        assert_eq!(method("run").calls_self, ["check", "tidy"]);
        assert_eq!(method("run").calls_self_in_loop, ["check"]);
        assert!(method("once").calls_self_in_loop.is_empty());
        assert_eq!(
            method("run").complexity,
            Complexity {
                branches: 1,
                nesting: 1,
                loop_depth: 1
            }
        );
        assert_eq!(method("each").complexity.loop_depth, 1);
        assert_eq!(method("tidy").complexity, Complexity::default());
    }

    #[test]
    fn abstract_methods_have_no_complexity() {
        let snap = snapshot_of(&[(
            "p/Port.java",
            "package p;\npublic interface Port {\n  void send(boolean a);\n  default int ping(boolean a) { return a ? 1 : 0; }\n}\n",
        )]);
        let methods = &snap.classes["p.Port"].methods;
        assert_eq!(methods[0].complexity, Complexity::default());
        assert_eq!(methods[1].complexity.branches, 1);
    }
}
