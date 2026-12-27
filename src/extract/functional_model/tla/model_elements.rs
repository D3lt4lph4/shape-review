//! The nodes and links of the graph that the classified statements become.

use super::body_names::sets_holding;
use super::classification::{fault_at, Classification, ClassifiedStatements};
use super::cover::CoveredStatements;
use super::mark::{Mark, MarkKind};
use super::module::{Definition, Module};
use super::module_set::{Heading, ModuleSet, StatementId, StatementKind};
use super::named_statements::NamedStatements;
use super::record_fields::{record_fields, RecordField};
use super::token::{written_on_one_line, Token};
use crate::extract::functional_model::code_reference::CodeAtCommit;
use crate::extract::functional_model::element_kind::{
    assumption_id, element_id, model_id, ElementKind,
};
use crate::extract::functional_model::model_links::ModelLinks;
use crate::model::{
    Action, Assumption, CodeReference, Invariant, LinkKind, Model, ModelElement, ModelFault,
    ModelFaultKind, Node, Part, PartField, StateFunction, Status, TestReference, TlaPlace,
    Variable,
};
use anyhow::Result;
use std::collections::BTreeSet;

const KINDS_IN_ORDER: [ElementKind; 5] = [
    ElementKind::Variable,
    ElementKind::Part,
    ElementKind::Action,
    ElementKind::StateFunction,
    ElementKind::Invariant,
];

pub(super) struct ModelElements<'s, 'a> {
    pub module_set: &'s ModuleSet<'a>,
    pub named_statements: &'s NamedStatements,
    pub classified_statements: &'s ClassifiedStatements,
    pub covered_statements: &'s CoveredStatements,
    pub code: &'s CodeAtCommit<'s>,
}

impl ModelElements<'_, '_> {
    /// The models, then their elements by kind, then their assumptions.
    pub fn nodes(&self) -> Result<Vec<Node>> {
        let mut nodes: Vec<Node> = Vec::new();
        for (module_index, module) in self.module_set.modules().iter().enumerate() {
            if self.module_set.is_model(module_index) {
                nodes.push(Node::Model(Model {
                    id: model_id(module.name),
                    name: module.name.to_string(),
                    status: Status::Unchanged,
                    sentence: module.sentence.clone(),
                    place: Some(place(module, module.line)),
                }));
            }
        }
        for kind in KINDS_IN_ORDER {
            for id in self.classified_statements.elements_of(kind) {
                nodes.push(self.node(id, kind)?);
            }
        }
        for (module_index, module) in self.module_set.modules().iter().enumerate() {
            let models: BTreeSet<usize> = self.module_set.models_of(module_index);
            if models.is_empty() {
                continue;
            }
            for assumption in &module.assumptions {
                nodes.push(Node::Assumption(Assumption {
                    id: assumption_id(module.name, &assumption.sentence),
                    status: Status::Unchanged,
                    models: self.model_ids(&models),
                    sentence: assumption.sentence.clone(),
                    place: Some(place(module, assumption.line)),
                }));
            }
        }
        Ok(nodes)
    }

    fn model_ids(&self, models: &BTreeSet<usize>) -> Vec<String> {
        models
            .iter()
            .map(|module_index: &usize| model_id(self.module_set.modules()[*module_index].name))
            .collect()
    }

    /// The models of an element: those of its module, and those whose `Next` names it.
    fn models(&self, id: StatementId) -> BTreeSet<usize> {
        let mut models: BTreeSet<usize> = self.module_set.models_of(id.module_index);
        if let Some(models_with_action) = self.classified_statements.models_by_action.get(&id) {
            models.extend(models_with_action);
        }
        models
    }

    /// Where the element is drawn comes first: the model that defines it.
    fn model_ids_of(&self, id: StatementId) -> Vec<String> {
        let mut model_ids: Vec<String> = self.model_ids(&self.models(id));
        let defining_model_id: String = model_id(self.module_set.module_of(id).name);
        model_ids.sort_by_key(|model_id: &String| *model_id != defining_model_id);
        model_ids
    }

    fn element_id(&self, id: StatementId, kind: ElementKind) -> String {
        element_id(
            kind,
            self.module_set.module_of(id).name,
            self.module_set.heading(id).name,
        )
    }

    fn node(&self, id: StatementId, kind: ElementKind) -> Result<Node> {
        let heading: Heading = self.module_set.heading(id);
        let body: Option<&[Token]> = self
            .module_set
            .definition(id)
            .map(|definition: &Definition| definition.body.as_slice());
        let element: ModelElement = ModelElement {
            id: self.element_id(id, kind),
            name: heading.name.to_string(),
            status: Status::Unchanged,
            models: self.model_ids_of(id),
            sentence: heading.comment.sentence.clone(),
            cover: Some(self.covered_statements.cover_of(id)),
            definition: body.map(written_on_one_line),
            place: Some(place(self.module_set.module_of(id), heading.line)),
        };
        let code: Vec<CodeReference> = heading
            .comment
            .marks_of(MarkKind::Code)
            .map(|mark: &Mark| self.code.code_reference(&mark.content))
            .collect::<Result<Vec<CodeReference>>>()?;
        Ok(match kind {
            ElementKind::Variable => Node::Variable(Variable { element, code }),
            ElementKind::Part => Node::Part(Part {
                element,
                fields: part_fields(body.unwrap_or_default()),
                code,
            }),
            ElementKind::Action => Node::Action(Action {
                element,
                precondition: heading
                    .comment
                    .marks_of(MarkKind::Precondition)
                    .next()
                    .map(|mark: &Mark| mark.content.clone()),
                code,
            }),
            ElementKind::StateFunction => Node::StateFunction(StateFunction { element, code }),
            ElementKind::Invariant => Node::Invariant(Invariant {
                element,
                stated_by: heading
                    .comment
                    .marks_of(MarkKind::Test)
                    .map(|mark: &Mark| self.code.test_reference(&mark.content))
                    .collect::<Result<Vec<TestReference>>>()?,
                code,
                tla: None,
            }),
        })
    }

    /// The links between the elements, all read from the bodies or, without a body, from the marks.
    pub fn links(&self) -> ModelLinks {
        let mut links: ModelLinks = ModelLinks::default();
        for kind in KINDS_IN_ORDER {
            for id in self.classified_statements.elements_of(kind) {
                match kind {
                    ElementKind::Variable => self.add_parts_of_variable(&mut links, id),
                    ElementKind::Part => self.add_parts_of_part(&mut links, id),
                    ElementKind::Action => {
                        let changed_ids: BTreeSet<StatementId> =
                            self.named_statements.variables_changed(id);
                        self.add_links(&mut links, id, changed_ids, LinkKind::Changes);
                        self.add_variables_read(&mut links, id);
                    }
                    ElementKind::StateFunction => {
                        self.add_variables_read(&mut links, id);
                        self.add_state_functions(&mut links, id);
                    }
                    ElementKind::Invariant => {
                        self.add_variables_read(&mut links, id);
                        self.add_state_functions(&mut links, id);
                        self.add_links(&mut links, id, self.actions_keeping(id), LinkKind::KeptBy);
                    }
                }
            }
        }
        links
    }

    /// Adds a link to each statement that is an element.
    fn add_links(
        &self,
        links: &mut ModelLinks,
        from: StatementId,
        to_ids: impl IntoIterator<Item = StatementId>,
        link_kind: LinkKind,
    ) {
        let Some(from_kind) = self.classified_statements.element_kind(from) else {
            return;
        };
        for to in to_ids {
            if let Some(to_kind) = self.classified_statements.element_kind(to) {
                links.add(
                    self.element_id(from, from_kind),
                    self.element_id(to, to_kind),
                    link_kind,
                );
            }
        }
    }

    fn add_variables_read(&self, links: &mut ModelLinks, id: StatementId) {
        self.add_links(
            links,
            id,
            self.named_statements.variables_read(id),
            LinkKind::Reads,
        );
    }

    fn add_state_functions(&self, links: &mut ModelLinks, id: StatementId) {
        let state_functions: Vec<StatementId> = self
            .named_statements
            .directly_read(id)
            .into_iter()
            .filter(|named_id: &StatementId| {
                self.classified_statements.element_kind(*named_id)
                    == Some(ElementKind::StateFunction)
            })
            .collect();
        self.add_links(links, id, state_functions, LinkKind::BuiltFrom);
    }

    /// The actions of the models of an invariant that change a variable it reads.
    fn actions_keeping(&self, invariant_id: StatementId) -> Vec<StatementId> {
        let read_ids: BTreeSet<StatementId> = self.named_statements.variables_read(invariant_id);
        let models: BTreeSet<usize> = self.models(invariant_id);
        self.classified_statements
            .elements_of(ElementKind::Action)
            .into_iter()
            .filter(|action_id: &StatementId| !self.models(*action_id).is_disjoint(&models))
            .filter(|action_id: &StatementId| {
                !self
                    .named_statements
                    .variables_changed(*action_id)
                    .is_disjoint(&read_ids)
            })
            .collect()
    }

    fn add_parts_of_part(&self, links: &mut ModelLinks, id: StatementId) {
        let Some(definition) = self.module_set.definition(id) else {
            return;
        };
        for field in record_fields(&definition.body).unwrap_or_default() {
            self.add_links(
                links,
                id,
                self.parts_named(id.module_index, field.set),
                LinkKind::Holds,
            );
        }
    }

    /// A variable holds the parts named by a set it is said to be in: `variable \in [Ids -> Part]`,
    /// at the start, in a step or in an invariant.
    fn add_parts_of_variable(&self, links: &mut ModelLinks, variable_id: StatementId) {
        let variable_name: &str = self.module_set.heading(variable_id).name;
        for id in self.classified_statements.classification_by_id.keys() {
            let Some(definition) = self.module_set.definition(*id) else {
                continue;
            };
            let speaks_of_variable: bool =
                self.module_set.find(id.module_index, variable_name) == Some(variable_id);
            if !speaks_of_variable
                || !self.classified_statements.states_a_fact(
                    self.module_set,
                    self.named_statements,
                    *id,
                )
            {
                continue;
            }
            for set in sets_holding(&definition.body, variable_name) {
                self.add_links(
                    links,
                    variable_id,
                    self.parts_named(id.module_index, set),
                    LinkKind::Holds,
                );
            }
        }
    }

    fn parts_named(&self, module_index: usize, set: &[Token]) -> Vec<StatementId> {
        super::body_names::body_names(set)
            .read
            .into_iter()
            .filter_map(|name: &str| self.module_set.find(module_index, name))
            .filter(|named_id: &StatementId| {
                self.classified_statements.element_kind(*named_id) == Some(ElementKind::Part)
            })
            .collect()
    }

    /// The code named above what is not shown, where it does not exist: no node says so.
    pub fn missing_code_of_unclassified(&self) -> Result<Vec<ModelFault>> {
        let mut faults: Vec<ModelFault> = Vec::new();
        for (id, classification) in &self.classified_statements.classification_by_id {
            if *classification != Classification::Unclassified
                || id.kind != StatementKind::Definition
            {
                continue;
            }
            let heading: Heading = self.module_set.heading(*id);
            let code_marks: Vec<&Mark> = heading.comment.marks_of(MarkKind::Code).collect();
            for mark in code_marks {
                let reference: CodeReference = self.code.code_reference(&mark.content)?;
                if !reference.code_match.exists() {
                    let missing: String =
                        reference.code_match.what_is_missing(&reference.reference);
                    let text: String = format!("{}: {missing}", heading.name);
                    faults.push(fault_at(
                        self.module_set,
                        id.module_index,
                        mark.line,
                        ModelFaultKind::MissingCode,
                        text,
                    ));
                }
            }
        }
        Ok(faults)
    }
}

fn place(module: &Module, line: usize) -> TlaPlace {
    TlaPlace {
        file: module.path.to_string(),
        line,
    }
}

fn part_fields(body: &[Token]) -> Vec<PartField> {
    record_fields(body)
        .unwrap_or_default()
        .into_iter()
        .map(|field: RecordField| PartField {
            name: field.name.to_string(),
            set: written_on_one_line(field.set),
        })
        .collect()
}
