//! Projects: a repository can hold several (a Java back end and a Vue front end, the crates of a
//! workspace, Maven modules), and a page shows one at a time. Each class node says which project
//! it belongs to, and the graph lists the projects. The rule is under "Projects" in
//! `docs/graph-format.md`.

use crate::graph::passes::GraphPass;
use crate::model::Language;
use crate::model::{Graph, Node, Project};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The pass that says which project each class belongs to (see [`annotate`]).
pub struct Projects;

impl GraphPass for Projects {
    fn name(&self) -> &'static str {
        "projects"
    }

    fn apply(&self, graph: &mut Graph) {
        annotate(graph);
    }
}

/// Sets `project` on every class node and fills `graph.projects`, sorted by id.
pub fn annotate(graph: &mut Graph) {
    let mut found: BTreeMap<(String, Language), usize> = BTreeMap::new();
    for node in &graph.nodes {
        if let Node::Class { file, lang, .. } = node {
            *found.entry((project_path(file, *lang), *lang)).or_default() += 1;
        }
    }
    let ids = project_ids(found.keys());
    for node in &mut graph.nodes {
        if let Node::Class {
            file,
            lang,
            project,
            ..
        } = node
        {
            *project = ids[&(project_path(file, *lang), *lang)].clone();
        }
    }
    let mut projects: Vec<Project> = found
        .into_iter()
        .map(|(key, classes)| Project {
            id: ids[&key].clone(),
            path: key.0,
            lang: key.1,
            classes,
        })
        .collect();
    projects.sort_by(|a, b| a.id.cmp(&b.id));
    graph.projects = projects;
}

/// The folder of the project that holds `file`: the part of the path before the first place the
/// language's source root starts a path segment, without a trailing slash; empty when the source
/// root is at the repository root or not in the path at all.
pub fn project_path(file: &str, lang: Language) -> String {
    let file = file.replace('\\', "/");
    let root = lang.source_root();
    let at = file
        .match_indices(root)
        .map(|(i, _)| i)
        .find(|&i| i == 0 || file.as_bytes()[i - 1] == b'/');
    match at {
        Some(i) => file[..i].trim_end_matches('/').to_string(),
        None => String::new(),
    }
}

/// A unique id for each project: its path with `.` for `/`, or the language name for an empty
/// path. When projects of different languages would share an id, each gets `-<lang>` added; any
/// id still taken twice gets `-2`, `-3`... in order.
fn project_ids<'a>(
    keys: impl Iterator<Item = &'a (String, Language)>,
) -> HashMap<(String, Language), String> {
    let keys: Vec<&(String, Language)> = keys.collect();
    let plain = |(path, lang): &(String, Language)| {
        if path.is_empty() {
            lang.name().to_string()
        } else {
            path.replace('/', ".")
        }
    };
    let mut langs_of: HashMap<String, HashSet<Language>> = HashMap::new();
    for key in &keys {
        langs_of.entry(plain(key)).or_default().insert(key.1);
    }
    let mut taken: HashSet<String> = HashSet::new();
    let mut ids = HashMap::new();
    for key in keys {
        let base = plain(key);
        let mut id = if langs_of[&base].len() > 1 {
            format!("{base}-{}", key.1.name())
        } else {
            base
        };
        if taken.contains(&id) {
            let n = (2..)
                .find(|n| !taken.contains(&format!("{id}-{n}")))
                .unwrap_or(2);
            id = format!("{id}-{n}");
        }
        taken.insert(id.clone());
        ids.insert(key.clone(), id);
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClassType, RevInfo, Status};

    fn class(id: &str, file: &str, lang: Language) -> Node {
        Node::Class {
            id: format!("cls:{id}"),
            name: id.into(),
            status: Status::Unchanged,
            parent: "pkg:".into(),
            file: file.into(),
            lines: 1,
            lines_added: 0,
            lines_removed: 0,
            class_type: ClassType::Class,
            is_abstract: false,
            annotations: vec![],
            role: String::new(),
            summary: String::new(),
            lang,
            project: String::new(),
            module: String::new(),
            fields: vec![],
            methods: vec![],
        }
    }

    fn graph(nodes: Vec<Node>) -> Graph {
        let rev = RevInfo {
            git_ref: "main".into(),
            commit: "a".into(),
        };
        let mut g = Graph {
            version: crate::model::FORMAT_VERSION,
            repo: "r".into(),
            base: None,
            head: rev,
            nodes,
            links: vec![],
            overlaps: vec![],
            findings: vec![],
            projects: vec![],
            model_refusal: None,
            actors: vec![],
            http_contract: None,
            processes: None,
            model_faults: vec![],
            matches: vec![],
            unfollowed_comparisons: vec![],
        };
        annotate(&mut g);
        g
    }

    fn project_of(g: &Graph, id: &str) -> String {
        g.nodes
            .iter()
            .find_map(|n| match n {
                Node::Class { id: i, project, .. } if i == &format!("cls:{id}") => {
                    Some(project.clone())
                }
                _ => None,
            })
            .expect("class is there")
    }

    fn listed(g: &Graph) -> Vec<(&str, &str, Language, usize)> {
        g.projects
            .iter()
            .map(|p| (p.id.as_str(), p.path.as_str(), p.lang, p.classes))
            .collect()
    }

    #[test]
    fn java_at_the_root() {
        let g = graph(vec![
            class("a.A", "src/main/java/a/A.java", Language::Java),
            class("a.B", "src/main/java/a/B.java", Language::Java),
        ]);
        assert_eq!(listed(&g), [("java", "", Language::Java, 2)]);
        assert_eq!(project_of(&g, "a.A"), "java");
    }

    #[test]
    fn java_module_in_a_sub_folder_and_a_front_end() {
        let g = graph(vec![
            class("a.A", "services/api/src/main/java/a/A.java", Language::Java),
            class("frontend.App", "frontend/src/App.vue", Language::TypeScript),
            class("frontend.x.y", "frontend/src/x/y.ts", Language::TypeScript),
        ]);
        assert_eq!(
            listed(&g),
            [
                ("frontend", "frontend", Language::TypeScript, 2),
                ("services.api", "services/api", Language::Java, 1),
            ]
        );
        assert_eq!(project_of(&g, "frontend.x.y"), "frontend");
    }

    #[test]
    fn crates_of_a_rust_workspace() {
        let g = graph(vec![
            class("crate.crate", "src/lib.rs", Language::Rust),
            class("crates.a.x", "crates/a/src/x.rs", Language::Rust),
            class("crates.a.y", "crates/a/src/y/mod.rs", Language::Rust),
        ]);
        assert_eq!(
            listed(&g),
            [
                ("crates.a", "crates/a", Language::Rust, 2),
                ("rust", "", Language::Rust, 1),
            ]
        );
    }

    #[test]
    fn ids_shared_by_two_languages_get_the_language() {
        let g = graph(vec![
            class("a.A", "app/src/main/java/a/A.java", Language::Java),
            class("app.main", "app/src/main.ts", Language::TypeScript),
        ]);
        assert_eq!(
            listed(&g),
            [
                ("app-java", "app", Language::Java, 1),
                ("app-typescript", "app", Language::TypeScript, 1),
            ]
        );
    }

    #[test]
    fn the_marker_must_start_a_segment() {
        assert_eq!(project_path("tools/mysrc/x.rs", Language::Rust), "");
        assert_eq!(
            project_path("tools/mysrc/src/x.rs", Language::Rust),
            "tools/mysrc"
        );
        assert_eq!(project_path("Main.java", Language::Java), "");
        assert_eq!(project_path("lib/src/x.java", Language::Java), "");
        assert_eq!(project_path("web\\src\\a.ts", Language::TypeScript), "web");
        // The first place it appears wins.
        assert_eq!(project_path("a/src/b/src/c.rs", Language::Rust), "a");
    }

    #[test]
    fn a_file_without_marker_is_in_the_root_project() {
        let g = graph(vec![
            class("A", "A.java", Language::Java),
            class("a.B", "src/main/java/a/B.java", Language::Java),
        ]);
        assert_eq!(listed(&g), [("java", "", Language::Java, 2)]);
    }
}
