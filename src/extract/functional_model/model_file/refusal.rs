//! Why a model file whose keys are right is still refused: a name that stands for nothing, for
//! something of another kind, or for two things.

use super::declaration::{ModelFileDeclaration, NamedElement, NamingKey};
use crate::extract::functional_model::element_kind::ElementKind;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

/// The kind of each named element, by its model and its name.
type KindByName<'a> = BTreeMap<(&'a str, &'a str), ElementKind>;

/// Every reason to refuse the file, in the order of the file's rules; empty when it is accepted.
pub(super) fn refusal_reasons(declaration: &ModelFileDeclaration) -> Vec<String> {
    let named_elements: Vec<NamedElement> = declaration.named_elements();
    let mut reasons: Vec<String> = models_declared_twice(declaration);
    reasons.extend(models_that_do_not_exist(declaration, &named_elements));
    let mut kind_by_name: KindByName = BTreeMap::new();
    for element in &named_elements {
        match kind_by_name.entry((element.model, element.name)) {
            Entry::Vacant(new_name) => {
                new_name.insert(element.kind);
            }
            Entry::Occupied(_) => reasons.push(format!(
                "two elements of the model \"{}\" are named \"{}\"",
                element.model, element.name
            )),
        }
    }
    for element in &named_elements {
        for (key, names) in &element.named_elements {
            for name in *names {
                reasons.extend(wrong_name(element, *key, name, &kind_by_name));
            }
        }
    }
    reasons
}

fn models_declared_twice(declaration: &ModelFileDeclaration) -> Vec<String> {
    let mut model_names: BTreeSet<&str> = BTreeSet::new();
    declaration
        .models
        .iter()
        .filter(|model| !model_names.insert(&model.name))
        .map(|model| format!("two models are named \"{}\"", model.name))
        .collect()
}

fn models_that_do_not_exist(
    declaration: &ModelFileDeclaration,
    named_elements: &[NamedElement],
) -> Vec<String> {
    let model_names: BTreeSet<&str> = declaration
        .models
        .iter()
        .map(|model| model.name.as_str())
        .collect();
    let of_named_elements = named_elements
        .iter()
        .map(|element| (format!("\"{}\"", element.name), element.model));
    let of_assumptions = declaration.assumptions.iter().map(|assumption| {
        (
            format!("the assumption \"{}\"", assumption.sentence),
            assumption.model.as_str(),
        )
    });
    of_named_elements
        .chain(of_assumptions)
        .filter(|(_, model)| !model_names.contains(model))
        .map(|(element, model)| {
            format!("{element} is in the model \"{model}\", which does not exist")
        })
        .collect()
}

/// Why `element` may not name `name` under `key`, if it may not.
fn wrong_name(
    element: &NamedElement,
    key: NamingKey,
    name: &str,
    kind_by_name: &KindByName,
) -> Option<String> {
    let named_kind: Option<ElementKind> = kind_by_name.get(&(element.model, name)).copied();
    let fault: String = match named_kind {
        Some(kind) if kind == key.named_kind() => return None,
        Some(kind) => format!(
            "which is {}, not {}",
            kind.with_article(),
            key.named_kind().with_article()
        ),
        None => "which does not exist".to_string(),
    };
    Some(format!(
        "`{}` of \"{}\" names \"{name}\", {fault}",
        key.written(),
        element.name
    ))
}
