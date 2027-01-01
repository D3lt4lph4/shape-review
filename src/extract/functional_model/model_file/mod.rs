//! The model file of a repository, `model/model.toml`: the functional model its owner states, and
//! where each element of it is in the code. It is read at the commit it is in and becomes nodes and
//! links of the graph; a file that breaks a rule of the format is refused as a whole, with every
//! reason.

mod declaration;
mod refusal;
#[cfg(test)]
mod tests;

use self::declaration::{ModelFileDeclaration, NamedElement};
use super::code_reference::CodeAtCommit;
use super::element_kind::{assumption_id, element_id, model_id, ElementKind};
use super::model_links::ModelLinks;
use super::{FunctionalModel, StatedModel};
use crate::hosting::git::{self, TreeEntry};
use crate::model::{
    Action, Assumption, CodeReference, Invariant, Model, ModelElement, Node, StateFunction, Status,
    TestReference, Variable,
};
use anyhow::Result;
use std::path::Path;

/// Where a repository keeps its model file.
pub const MODEL_FILE_PATH: &str = "model/model.toml";

/// The only format of the model file there is.
const MODEL_FILE_FORMAT: i64 = 1;

/// Reads the model file among `files`, the files of the commit whose code is `code`.
pub(super) fn read(repo: &Path, files: &[TreeEntry], code: &CodeAtCommit) -> Result<StatedModel> {
    let Some(file) = files.iter().find(|file| file.path == MODEL_FILE_PATH) else {
        return Ok(StatedModel::Absent);
    };
    let text: String = git::read_blob(repo, &file.blob)?;
    match parse(&text) {
        Ok(declaration) => {
            let functional_model: FunctionalModel = functional_model(&declaration, code)?;
            Ok(StatedModel::Accepted(Box::new(functional_model)))
        }
        Err(reasons) => Ok(StatedModel::Refused(reasons)),
    }
}

/// The declarations of a model file, or every reason to refuse it.
fn parse(text: &str) -> Result<ModelFileDeclaration, Vec<String>> {
    // The format first: the keys of another format say nothing about what is wrong.
    let table: toml::Table = toml::from_str(text).map_err(|error| vec![reason(text, &error)])?;
    match table.get("format") {
        Some(toml::Value::Integer(MODEL_FILE_FORMAT)) => {}
        Some(format) => {
            return Err(vec![format!(
                "`format` is {format}, and only {MODEL_FILE_FORMAT} is known"
            )])
        }
        None => return Err(vec!["`format` is missing".to_string()]),
    }
    let declaration: ModelFileDeclaration =
        toml::from_str(text).map_err(|error| vec![reason(text, &error)])?;
    let reasons: Vec<String> = refusal::refusal_reasons(&declaration);
    if reasons.is_empty() {
        Ok(declaration)
    } else {
        Err(reasons)
    }
}

/// What the TOML reader found wrong, with the line it is on.
fn reason(text: &str, error: &toml::de::Error) -> String {
    let message: String = error.message().replace('\n', " ");
    match error.span() {
        Some(span) => {
            let line_number: usize = text[..span.start].matches('\n').count() + 1;
            format!("line {line_number}: {message}")
        }
        None => message,
    }
}

fn model_element(kind: ElementKind, model_name: &str, name: &str, sentence: &str) -> ModelElement {
    ModelElement {
        id: element_id(kind, model_name, name),
        name: name.to_string(),
        status: Status::Unchanged,
        models: vec![model_id(model_name)],
        sentence: sentence.to_string(),
        cover: None,
        definition: None,
        section: None,
        place: None,
    }
}

/// The nodes and links that an accepted file declares.
fn functional_model(
    declaration: &ModelFileDeclaration,
    code: &CodeAtCommit,
) -> Result<FunctionalModel> {
    let nodes: Vec<Node> = nodes(declaration, code)?;
    let mut links: ModelLinks = links_between_elements(&declaration.named_elements());
    links.add_links_to_code(&nodes);
    Ok(FunctionalModel {
        nodes,
        links: links.into_links(),
        actors: vec![],
        faults: vec![],
        matches: vec![],
        unfollowed_comparisons: vec![],
        http_contract: None,
        processes: None,
    })
}

fn nodes(declaration: &ModelFileDeclaration, code: &CodeAtCommit) -> Result<Vec<Node>> {
    let code_references = |references: &[String]| -> Result<Vec<CodeReference>> {
        references
            .iter()
            .map(|reference| code.code_reference(reference))
            .collect()
    };
    let mut nodes: Vec<Node> = Vec::new();
    for model in &declaration.models {
        nodes.push(Node::Model(Model {
            id: model_id(&model.name),
            name: model.name.clone(),
            status: Status::Unchanged,
            sentence: model.sentence.clone(),
            place: None,
        }));
    }
    for variable in &declaration.variables {
        nodes.push(Node::Variable(Variable {
            element: model_element(
                ElementKind::Variable,
                &variable.model,
                &variable.name,
                &variable.sentence,
            ),
            held_parts: vec![],
            is_served: false,
            reader_names: vec![],
            code: code_references(&variable.code)?,
        }));
    }
    for action in &declaration.actions {
        nodes.push(Node::Action(Action {
            element: model_element(
                ElementKind::Action,
                &action.model,
                &action.name,
                &action.sentence,
            ),
            precondition: action.precondition.clone(),
            area: None,
            in_steps: None,
            one_step_reason: None,
            actor_names: vec![],
            code: code_references(&action.code)?,
        }));
    }
    for state_function in &declaration.state_functions {
        nodes.push(Node::StateFunction(StateFunction {
            element: model_element(
                ElementKind::StateFunction,
                &state_function.model,
                &state_function.name,
                &state_function.sentence,
            ),
            is_served: false,
            reader_names: vec![],
            code: code_references(&state_function.code)?,
        }));
    }
    for invariant in &declaration.invariants {
        nodes.push(Node::Invariant(Invariant {
            element: model_element(
                ElementKind::Invariant,
                &invariant.model,
                &invariant.name,
                &invariant.sentence,
            ),
            stated_by: invariant
                .stated_by
                .iter()
                .map(|reference| code.test_reference(reference))
                .collect::<Result<Vec<TestReference>>>()?,
            code: vec![],
            tla: invariant.tla.clone(),
        }));
    }
    for assumption in &declaration.assumptions {
        nodes.push(Node::Assumption(Assumption {
            id: assumption_id(&assumption.model, &assumption.sentence),
            status: Status::Unchanged,
            models: vec![model_id(&assumption.model)],
            name: None,
            sentence: assumption.sentence.clone(),
            code: vec![],
            tested_by: vec![],
            section: None,
            place: None,
        }));
    }
    Ok(nodes)
}

fn links_between_elements(named_elements: &[NamedElement]) -> ModelLinks {
    let mut links: ModelLinks = ModelLinks::default();
    for element in named_elements {
        for (key, names) in &element.named_elements {
            for name in *names {
                links.add(
                    element_id(element.kind, element.model, element.name),
                    element_id(key.named_kind(), element.model, name),
                    key.link_kind(),
                );
            }
        }
    }
    links
}
