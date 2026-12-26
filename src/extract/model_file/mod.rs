//! The model file of a repository, `model/model.toml`: the functional model its owner states, and
//! where each element of it is in the code. It is read at the commit it is in and becomes nodes and
//! links of the graph; a file that breaks a rule of the format is refused as a whole, with every
//! reason.

mod code_reference;
mod declaration;
mod refusal;
#[cfg(test)]
mod tests;

use self::code_reference::CodeAtCommit;
use self::declaration::{ElementKind, ModelFileDeclaration, NamedElement};
use crate::extract::Snapshot;
use crate::hosting::git::{self, TreeEntry};
use crate::model::{
    Action, Assumption, CodeReference, Invariant, Link, LinkKind, Model, ModelElement, Node,
    StateFunction, Status, Variable,
};
use anyhow::Result;
use std::path::Path;

/// Where a repository keeps its model file.
pub const MODEL_FILE_PATH: &str = "model/model.toml";

/// The only format of the model file there is.
const MODEL_FILE_FORMAT: i64 = 1;

/// What one commit says of its functional model.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ModelFile {
    /// The commit has no model file.
    #[default]
    Absent,
    /// The file breaks these rules of its format.
    Refused(Vec<String>),
    Accepted(FunctionalModel),
}

/// The elements of the models of one commit and the links between them and to the classes that
/// implement them. Nothing is compared yet: every status is `unchanged`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FunctionalModel {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
}

/// Reads the model file among `files`, the files of the commit whose code is `snapshot`.
pub fn read(repo: &Path, files: &[TreeEntry], snapshot: &Snapshot) -> Result<ModelFile> {
    let Some(file) = files.iter().find(|file| file.path == MODEL_FILE_PATH) else {
        return Ok(ModelFile::Absent);
    };
    let text: String = git::read_blob(repo, &file.blob)?;
    let code: CodeAtCommit = CodeAtCommit::new(repo, files, snapshot);
    match parse(&text) {
        Ok(declaration) => Ok(ModelFile::Accepted(functional_model(&declaration, &code)?)),
        Err(reasons) => Ok(ModelFile::Refused(reasons)),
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

fn model_id(model_name: &str) -> String {
    format!("model:{model_name}")
}

fn element_id(kind: ElementKind, model_name: &str, name: &str) -> String {
    format!("{}:{model_name}/{name}", kind.id_prefix())
}

fn model_element(kind: ElementKind, model_name: &str, name: &str, sentence: &str) -> ModelElement {
    ModelElement {
        id: element_id(kind, model_name, name),
        name: name.to_string(),
        status: Status::Unchanged,
        model: model_id(model_name),
        sentence: sentence.to_string(),
    }
}

/// The nodes and links that an accepted file declares.
fn functional_model(
    declaration: &ModelFileDeclaration,
    code: &CodeAtCommit,
) -> Result<FunctionalModel> {
    let nodes: Vec<Node> = nodes(declaration, code)?;
    let mut links: Vec<Link> = links_between_elements(&declaration.named_elements());
    links.extend(links_to_code(&nodes));
    Ok(FunctionalModel { nodes, links })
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
                .collect(),
            tla: invariant.tla.clone(),
        }));
    }
    for assumption in &declaration.assumptions {
        nodes.push(Node::Assumption(Assumption {
            id: format!("assumption:{}/{}", assumption.model, assumption.sentence),
            status: Status::Unchanged,
            model: model_id(&assumption.model),
            sentence: assumption.sentence.clone(),
        }));
    }
    Ok(nodes)
}

fn links_between_elements(named_elements: &[NamedElement]) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    for element in named_elements {
        for (key, names) in &element.named_elements {
            for name in *names {
                add_link(
                    &mut links,
                    element_id(element.kind, element.model, element.name),
                    element_id(key.named_kind(), element.model, name),
                    key.link_kind(),
                );
            }
        }
    }
    links
}

fn links_to_code(nodes: &[Node]) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    for node in nodes {
        for reference in node.code_references() {
            for class_id in &reference.classes {
                add_link(
                    &mut links,
                    node.id().to_string(),
                    class_id.clone(),
                    LinkKind::ImplementedBy,
                );
            }
        }
    }
    links
}

/// Adds a link unless it is there already: a name may be written twice, and two references may
/// lead to one class.
fn add_link(links: &mut Vec<Link>, from: String, to: String, kind: LinkKind) {
    let link: Link = Link {
        from,
        to,
        kind,
        relations: vec![],
        calls: vec![],
        status: Status::Unchanged,
    };
    if !links.contains(&link) {
        links.push(link);
    }
}
