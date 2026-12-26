//! What a code reference of the model file (`path::Item`, or `path`) leads to at its commit.

use crate::extract::{ClassInfo, Snapshot};
use crate::hosting::git::{self, TreeEntry};
use crate::model::{ClassType, CodeMatch, CodeReference, TestReference};
use anyhow::Result;
use std::collections::BTreeMap;
use std::path::Path;

/// The files and the classes of one commit, by path.
pub(super) struct CodeAtCommit<'a> {
    repo: &'a Path,
    blob_by_path: BTreeMap<&'a str, &'a str>,
    classes_by_path: BTreeMap<&'a str, Vec<&'a ClassInfo>>,
}

impl<'a> CodeAtCommit<'a> {
    pub fn new(repo: &'a Path, files: &'a [TreeEntry], snapshot: &'a Snapshot) -> CodeAtCommit<'a> {
        let mut classes_by_path: BTreeMap<&str, Vec<&ClassInfo>> = BTreeMap::new();
        for class in snapshot.classes.values() {
            classes_by_path.entry(&class.file).or_default().push(class);
        }
        CodeAtCommit {
            repo,
            blob_by_path: files
                .iter()
                .map(|file| (file.path.as_str(), file.blob.as_str()))
                .collect(),
            classes_by_path,
        }
    }

    /// Looks up the code a reference names.
    pub fn code_reference(&self, reference: &str) -> Result<CodeReference> {
        let (path, item_name): (&str, Option<&str>) = match reference.split_once("::") {
            Some((path, item_name)) => (path, Some(item_name)),
            None => (reference, None),
        };
        let classes: &[&ClassInfo] = self.classes_by_path.get(path).map_or(&[], Vec::as_slice);
        let (code_match, matched_classes): (CodeMatch, Vec<&ClassInfo>) =
            match (self.blob_by_path.get(path), item_name) {
                (None, _) => (CodeMatch::NoFile, vec![]),
                (Some(_), None) => (CodeMatch::File, classes.to_vec()),
                (Some(blob), Some(item_name)) => match item_in(classes, item_name) {
                    Some((code_match, class)) => (code_match, vec![class]),
                    None => self.item_in_text(classes, blob, item_name)?,
                },
            };
        Ok(CodeReference {
            reference: reference.to_string(),
            code_match,
            classes: matched_classes
                .iter()
                .map(|class| format!("cls:{}", class.fqn))
                .collect(),
        })
    }

    /// Looks up the file of a test. Tests are not read, so the test itself is not looked for.
    pub fn test_reference(&self, reference: &str) -> TestReference {
        let path: &str = reference
            .split_once("::")
            .map_or(reference, |(path, _)| path);
        TestReference {
            reference: reference.to_string(),
            file_exists: self.blob_by_path.contains_key(path),
        }
    }

    /// Looks for a name that no class node has or lists. The node of a TypeScript file stands for
    /// the class of the same name that the file exports: it is where such a name leads.
    fn item_in_text<'c>(
        &self,
        classes: &[&'c ClassInfo],
        blob: &str,
        item_name: &str,
    ) -> Result<(CodeMatch, Vec<&'c ClassInfo>)> {
        let text: String = git::read_blob(self.repo, blob)?;
        if !holds_name(&text, item_name) {
            return Ok((CodeMatch::NoItem, vec![]));
        }
        let file_nodes: Vec<&ClassInfo> = classes
            .iter()
            .filter(|class| class.name == item_name)
            .copied()
            .collect();
        Ok((CodeMatch::Text, file_nodes))
    }
}

/// The class called `item_name`, else the class that has a member of that name.
///
/// The node that gathers the free functions of a file is named after the file, and a file is often
/// named after its one function: that node never counts as the item, its function does.
fn item_in<'a>(classes: &[&'a ClassInfo], item_name: &str) -> Option<(CodeMatch, &'a ClassInfo)> {
    let gathers_functions = |class: &&&ClassInfo| class.kind == ClassType::Module;
    let named_class: Option<&&ClassInfo> = classes
        .iter()
        .filter(|class| !gathers_functions(class))
        .find(|class| class.name == item_name);
    if let Some(class) = named_class {
        return Some((CodeMatch::Class, class));
    }
    let has_member = |class: &&&ClassInfo| {
        class.methods.iter().any(|method| method.name == item_name)
            || class.fields.iter().any(|field| field.name == item_name)
    };
    let class_with_member: Option<&&ClassInfo> = classes
        .iter()
        .filter(gathers_functions)
        .find(has_member)
        .or_else(|| classes.iter().find(has_member));
    class_with_member.map(|class| (CodeMatch::Member, *class))
}

/// Whether `text` holds `name` as a whole word.
fn holds_name(text: &str, name: &str) -> bool {
    let in_a_name = |letter: char| letter.is_alphanumeric() || letter == '_';
    !name.is_empty()
        && text.match_indices(name).any(|(start, _)| {
            let before: Option<char> = text[..start].chars().next_back();
            let after: Option<char> = text[start + name.len()..].chars().next();
            !before.is_some_and(in_a_name) && !after.is_some_and(in_a_name)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_inside_a_longer_name_is_not_that_name() {
        assert!(holds_name("type Label = String;", "Label"));
        assert!(!holds_name("type MainLabel = String;", "Label"));
        assert!(!holds_name("type Label_ = String;", "Label"));
    }
}
