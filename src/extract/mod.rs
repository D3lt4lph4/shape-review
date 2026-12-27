//! Turns the source of one commit into a [`Snapshot`]: its classes, the links between them and
//! its libraries.
//!
//! Reading a language is hidden behind the small [`LanguageExtractor`] trait: there is a Java
//! reader, a Rust reader and a TypeScript (Vue) reader. Everything after parsing (placing
//! classes, resolving links) works on the language-neutral [`ParsedFile`], with a few rules that
//! depend on the [`Language`] of the file. A repository can hold several languages: each one is
//! read and assembled on its own, and the snapshots are then put together.

pub mod assemble;
pub mod contract;
pub mod functional_model;
pub mod java;
pub mod rust;
pub mod syntax;
pub mod typescript;

pub use self::assemble::{
    assemble, libraries, source, AssemblyRules, CallTarget, ClassInfo, LinkInfo, Snapshot, Unit,
};
pub use self::contract::{
    BuildFacts, CallRef, Import, Language, LanguageExtractor, MethodDecl, ParsedFile, Project,
    Route, TypeDecl, TypeRef,
};
use crate::extract::assemble::roles::{ClassRoles, MemberKinds};
use crate::hosting::git;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The reader of a language. It is here and not a method of [`Language`], so that `contract` knows
/// nothing of the readers that depend on it.
pub fn extractor(lang: Language) -> Box<dyn LanguageExtractor> {
    match lang {
        Language::Java => Box::new(java::JavaExtractor),
        Language::Rust => Box::new(rust::RustExtractor),
        Language::TypeScript => Box::new(typescript::TsExtractor::default()),
    }
}

/// What the assembly asks of a language (see [`AssemblyRules`]), with the tables it reads.
pub fn assembly_rules(lang: Language, tables: &Tables) -> Box<dyn AssemblyRules + '_> {
    match lang {
        Language::Java => Box::new(java::assembly::JavaAssembly::new(&tables.java_libraries)),
        Language::Rust => Box::new(rust::assembly::RustAssembly),
        Language::TypeScript => Box::new(typescript::assembly::TsAssembly),
    }
}

/// The name of a set of languages, as the merge request index writes it: the names joined with
/// `+`, such as `java+typescript`.
pub fn languages_name(langs: &[Language]) -> String {
    langs
        .iter()
        .map(|lang| lang.name())
        .collect::<Vec<_>>()
        .join("+")
}

/// The tables a snapshot is read with: the class roles of each language and the member kinds.
#[derive(Debug, Clone, Default)]
pub struct Tables {
    /// The class roles table of each language; a language without one gets no roles.
    pub class_roles: BTreeMap<Language, ClassRoles>,
    pub member_kinds: MemberKinds,
    /// Which Maven library each Java import package comes from.
    pub java_libraries: java::libraries::JavaLibraries,
}

/// Reads the repository at `rev` in each of `langs` and builds one snapshot holding them all.
///
/// Each language is read and assembled on its own, so names never resolve across languages;
/// the only links between languages are the front end's HTTP requests to the back end's
/// endpoints (see [`typescript::assembly::link_requests`]).
pub fn read_snapshot(
    repo: &Path,
    rev: &str,
    langs: &[Language],
    tables: &Tables,
) -> Result<Snapshot> {
    let entries = git::list_files(repo, rev)?;
    let mut whole = Snapshot::default();
    let empty = ClassRoles::default();
    for &lang in langs {
        let class_roles = tables.class_roles.get(&lang).unwrap_or(&empty);
        let rules = assembly_rules(lang, tables);
        let mut one = read_language(
            repo,
            &entries,
            lang,
            &*rules,
            class_roles,
            &tables.member_kinds,
        )?;
        libraries::link(&mut one.0, &*rules, &one.1);
        merge_snapshot(&mut whole, one.0);
    }
    for &lang in langs {
        assembly_rules(lang, tables).link_across(&mut whole);
    }
    whole.stated_model = functional_model::read(repo, &entries, &whole)?;
    Ok(whole)
}

/// Reads and assembles the files of one language. Returns the snapshot with the name code uses
/// for each library its build files declare (see [`BuildFacts::code_names`]).
fn read_language(
    repo: &Path,
    entries: &[git::TreeEntry],
    lang: Language,
    rules: &dyn AssemblyRules,
    class_roles: &ClassRoles,
    member_kinds: &MemberKinds,
) -> Result<(Snapshot, BTreeMap<String, String>)> {
    let mut extractor = extractor(lang);
    let mut project = Project {
        paths: entries.iter().map(|entry| entry.path.clone()).collect(),
        ..Project::default()
    };
    // The build files first: the source readers may need to know the project's own crates.
    let mut libraries = BTreeSet::new();
    let mut code_names = BTreeMap::new();
    for entry in entries.iter().filter(|e| extractor.is_build_file(&e.path)) {
        let text = git::read_blob(repo, &entry.blob)?;
        match extractor.read_build_file(&entry.path, &text) {
            Ok(facts) => {
                libraries.extend(facts.libraries);
                code_names.extend(facts.code_names);
                project.crates.extend(facts.crates);
                project.aliases.extend(facts.aliases);
            }
            // A broken build file should not stop the whole run; say so and go on.
            Err(err) => eprintln!("warning: skipping {}: {err:#}", entry.path),
        }
    }
    libraries.retain(|library: &String| rules.keep_library(library, &project));
    let mut sources = Vec::new();
    let mut blobs = Vec::new();
    for entry in entries.iter().filter(|e| extractor.is_source_file(&e.path)) {
        sources.push((entry.path.clone(), git::read_blob(repo, &entry.blob)?));
        blobs.push(entry.blob.clone());
    }
    extractor.index(&sources, &project);
    let units: Vec<Unit> = sources
        .iter()
        .zip(blobs)
        .map(|((path, text), blob)| {
            let mut parsed = extractor.parse(path, text, &project);
            source::fill(&mut parsed, text);
            Unit {
                parsed,
                path: path.clone(),
                blob,
            }
        })
        .collect();
    Ok((
        assemble(rules, &units, libraries, class_roles, member_kinds),
        code_names,
    ))
}

/// Adds the classes, links, libraries and package summaries of `more` to `whole`. A class whose
/// name is already taken (by another language) is left out.
fn merge_snapshot(whole: &mut Snapshot, more: Snapshot) {
    for (fqn, class) in more.classes {
        whole.classes.entry(fqn).or_insert(class);
    }
    whole.libraries.extend(more.libraries);
    for (package, summary) in more.package_summaries {
        whole.package_summaries.entry(package).or_insert(summary);
    }
    for (pair, info) in more.links {
        whole.links.entry(pair).or_insert(info);
    }
    for (fqn, names) in more.externals {
        whole.externals.entry(fqn).or_insert(names);
    }
    whole.uses.extend(more.uses);
}
