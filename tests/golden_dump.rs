//! Not a test of behaviour: writes, as text, what the readers and the assembly make of one commit
//! of a repository, so that two versions of the program can be compared file for file
//! (`scripts/golden.sh`). The graph alone can hide a difference, such as a call listed twice.
//!
//! ```text
//! SHAPE_DUMP_REPO=<repository> SHAPE_DUMP_REV=<commit> SHAPE_DUMP_OUT=<folder> \
//!     cargo test --release --test golden_dump -- --ignored
//! ```
//!
//! It writes `<folder>/parsed.txt`, every source file as its reader describes it, and
//! `<folder>/snapshot.txt`, the classes and links assembled from them.

use shape::extract::contract::Project;
use shape::extract::{self, source};
use shape::hosting::git;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;

#[test]
#[ignore = "writes dumps for scripts/golden.sh; needs SHAPE_DUMP_REPO, SHAPE_DUMP_REV, SHAPE_DUMP_OUT"]
fn dump_parsed_files_and_snapshot() {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let repo = PathBuf::from(var("SHAPE_DUMP_REPO"));
    let rev = var("SHAPE_DUMP_REV");
    let out = PathBuf::from(var("SHAPE_DUMP_OUT"));
    std::fs::create_dir_all(&out).expect("the output folder can be made");

    let langs =
        shape::graph::build::detect_languages(&repo, &rev).expect("the languages are found");
    let (_roles, tables) = shape::graph::tables::TablePaths::default()
        .load(&langs)
        .expect("the tables load");
    let entries = git::list_files(&repo, &rev).expect("the files are listed");

    // Every file as its reader describes it, read the way `read_snapshot` reads it: the build
    // files first, then the index of the sources, then each source.
    let mut parsed_text = String::new();
    for &lang in &langs {
        let mut extractor = extract::extractor(lang);
        let mut project = Project {
            paths: entries.iter().map(|e| e.path.clone()).collect(),
            ..Project::default()
        };
        for entry in entries.iter().filter(|e| extractor.is_build_file(&e.path)) {
            let text = git::read_blob(&repo, &entry.blob).expect("a build file is read");
            if let Ok(facts) = extractor.read_build_file(&entry.path, &text) {
                project.crates.extend(facts.crates);
                project.aliases.extend(facts.aliases);
            }
        }
        let sources: Vec<(String, String)> = entries
            .iter()
            .filter(|e| extractor.is_source_file(&e.path))
            .map(|e| {
                let text = git::read_blob(&repo, &e.blob).expect("a source file is read");
                (e.path.clone(), text)
            })
            .collect();
        extractor.index(&sources, &project);
        for (path, text) in &sources {
            let mut parsed = extractor.parse(path, text, &project);
            source::fill(&mut parsed, text);
            writeln!(parsed_text, "==== {} {path}", lang.name()).unwrap();
            // A hash set prints in an order that changes from run to run: print it sorted, apart.
            for decl in &mut parsed.types {
                let loose: BTreeSet<String> = decl.loose.drain().collect();
                writeln!(parsed_text, "loose of {}: {loose:?}", decl.name).unwrap();
            }
            writeln!(parsed_text, "{parsed:#?}").unwrap();
        }
    }
    std::fs::write(out.join("parsed.txt"), parsed_text).expect("parsed.txt is written");

    let snapshot =
        extract::read_snapshot(&repo, &rev, &langs, &tables).expect("the snapshot is read");
    std::fs::write(out.join("snapshot.txt"), format!("{snapshot:#?}\n"))
        .expect("snapshot.txt is written");
}
