//! The nodes and links of the graph that the classified statements become.

use super::actions_in_steps::{ActionsInSteps, StepsModule};
use super::actors::{actors_of, readers_of, DeclaredActors};
use super::classification::{fault_at, Classification, ClassifiedStatements};
use super::configured_check::ConfiguredCheck;
use super::cover::CoveredStatements;
use super::element_comment::{AssumptionComment, ElementComment};
use super::held_parts::{HeldPartStatement, HeldParts};
use super::mark::{Mark, MarkKind};
use super::match_between_parts::{
    MatchBetweenParts, MatchEnd, MatchesBetweenParts, MatchingComparison,
};
use super::model_folder::{area_of, section_of};
use super::module::{Definition, Module};
use super::module_set::{Heading, ModuleSet, PlacedAssumption, StatementId, StatementKind};
use super::named_statements::NamedStatements;
use super::record_fields::RecordField;
use super::reference_between_parts::ReferenceBetweenParts;
use super::run_expectation::RunExpectation;
use super::token::{written_on_one_line, Token};
use super::traced_comparison::ComparisonPlace;
use crate::extract::functional_model::code_reference::CodeAtCommit;
use crate::extract::functional_model::element_kind::{
    assumption_id, element_id, model_id, ElementKind,
};
use crate::extract::functional_model::model_links::ModelLinks;
use crate::model::{
    Action, ActionInSteps, Assumption, CodeMatch, CodeReference, CoveringAssumption, Eventually,
    FieldComparison, Guard, GuardRealisation, HeldPart, Invariant, LinkKind, Model, ModelElement,
    ModelFault, ModelFaultKind, Node, Part, PartField, PartMatch, PartMatchEnd, PartReference,
    StateFunction, Status, TestReference, TlaPlace, UnfollowedComparison, UnfollowedKind, Variable,
};
use anyhow::Result;
use std::collections::BTreeSet;

const KINDS_IN_ORDER: [ElementKind; 6] = [
    ElementKind::Variable,
    ElementKind::Part,
    ElementKind::Action,
    ElementKind::StateFunction,
    ElementKind::Invariant,
    ElementKind::Eventually,
];

pub(super) struct ModelElements<'s, 'a> {
    pub module_set: &'s ModuleSet<'a>,
    pub named_statements: &'s NamedStatements,
    pub classified_statements: &'s ClassifiedStatements,
    pub covered_statements: &'s CoveredStatements,
    pub declared_actors: &'s DeclaredActors,
    pub actions_in_steps: &'s ActionsInSteps,
    pub checks: &'s [ConfiguredCheck],
    pub held_parts: HeldParts<'s, 'a>,
    pub references: &'s [ReferenceBetweenParts<'a>],
    pub matches: &'s MatchesBetweenParts<'a>,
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
                    id: id_of_assumption(module, assumption),
                    status: Status::Unchanged,
                    models: self.model_ids(&models),
                    name: assumption.name().map(str::to_string),
                    sentence: assumption.comment.sentence.clone(),
                    code: self.code_named_in(&assumption.comment)?,
                    tested_by: self.tests_named_in(&assumption.comment)?,
                    section: Some(section_of(module.path)),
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

    /// Where the element is drawn comes first: the model that defines it.
    fn model_ids_of(&self, id: StatementId) -> Vec<String> {
        let models: BTreeSet<usize> = self.classified_statements.models_of(self.module_set, id);
        let mut model_ids: Vec<String> = self.model_ids(&models);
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
        let module: &Module = self.module_set.module_of(id);
        let element: ModelElement = ModelElement {
            id: self.element_id(id, kind),
            name: heading.name.to_string(),
            status: Status::Unchanged,
            models: self.model_ids_of(id),
            sentence: heading.comment.sentence.clone(),
            cover: Some(self.covered_statements.cover_of(id)),
            definition: body.map(written_on_one_line),
            section: Some(section_of(module.path)),
            place: Some(place(module, heading.line)),
        };
        let code: Vec<CodeReference> = self.code_named_in(heading.comment)?;
        Ok(match kind {
            ElementKind::Variable => Node::Variable(Variable {
                element,
                held_parts: self.parts_held_by_variable(id),
                is_served: heading.comment.has_mark(MarkKind::Served),
                reader_names: readers_of(heading.comment, self.declared_actors),
                code,
            }),
            ElementKind::Part => Node::Part(Part {
                element,
                fields: self.part_fields(id),
                code,
            }),
            ElementKind::Action => Node::Action(Action {
                element,
                precondition: heading
                    .comment
                    .marks_of(MarkKind::Precondition)
                    .next()
                    .map(|mark: &Mark| mark.content.clone()),
                area: area_of(module.path).map(str::to_string),
                in_steps: self.action_in_steps(id)?,
                one_step_reason: heading
                    .comment
                    .marks_of(MarkKind::OneStep)
                    .next()
                    .map(|mark: &Mark| mark.content.clone()),
                actor_names: actors_of(heading.comment, self.declared_actors),
                code,
            }),
            ElementKind::StateFunction => Node::StateFunction(StateFunction {
                element,
                is_served: heading.comment.has_mark(MarkKind::Served),
                reader_names: readers_of(heading.comment, self.declared_actors),
                code,
            }),
            ElementKind::Invariant => Node::Invariant(Invariant {
                element,
                stated_by: self.tests_named_in(heading.comment)?,
                code,
                tla: None,
            }),
            ElementKind::Eventually => Node::Eventually(Eventually {
                element,
                stated_by: self.tests_named_in(heading.comment)?,
                code,
                kept_by_runs: self.runs_judging(id, RunExpectation::Passes),
                broken_by_runs: self.runs_judging(id, RunExpectation::Fails),
            }),
        })
    }

    fn code_named_in(&self, comment: &ElementComment) -> Result<Vec<CodeReference>> {
        comment
            .marks_of(MarkKind::Code)
            .map(|mark: &Mark| self.code.code_reference(&mark.content))
            .collect()
    }

    fn tests_named_in(&self, comment: &ElementComment) -> Result<Vec<TestReference>> {
        comment
            .marks_of(MarkKind::Test)
            .map(|mark: &Mark| self.code.test_reference(&mark.content))
            .collect()
    }

    /// The `.cfg` files of the runs that judge a definition and are expected to end so.
    fn runs_judging(&self, id: StatementId, expectation: RunExpectation) -> Vec<String> {
        self.checks
            .iter()
            .filter(|check: &&ConfiguredCheck| check.expectation == expectation && check.judges(id))
            .map(|check: &ConfiguredCheck| check.path.clone())
            .collect()
    }

    fn action_in_steps(&self, action_id: StatementId) -> Result<Option<ActionInSteps>> {
        let Some(steps_module) = self.actions_in_steps.steps_module_by_action.get(&action_id)
        else {
            return Ok(None);
        };
        let StepsModule {
            module_index,
            guard_ids,
        } = steps_module;
        let module: &Module = &self.module_set.modules()[*module_index];
        Ok(Some(ActionInSteps {
            guards: guard_ids
                .iter()
                .map(|guard_id: &StatementId| self.guard(*guard_id))
                .collect::<Result<Vec<Guard>>>()?,
            place: Some(place(module, module.line)),
        }))
    }

    fn guard(&self, id: StatementId) -> Result<Guard> {
        let heading: Heading = self.module_set.heading(id);
        let covering_mark: Option<(&str, &str)> = heading
            .comment
            .marks_of(MarkKind::CoveredBy)
            .next()
            .and_then(Mark::name_and_reason);
        let mut covered_by: Option<CoveringAssumption> = None;
        let mut is_enforced: bool = false;
        // A name that no assumption has is reported, and covers nothing.
        if let Some((assumption_name, reason)) = covering_mark {
            if let Some(PlacedAssumption { module, assumption }) = self
                .module_set
                .find_assumption(id.module_index, assumption_name)
            {
                is_enforced = assumption.comment.has_mark(MarkKind::Code);
                covered_by = Some(CoveringAssumption {
                    assumption_id: id_of_assumption(module, assumption),
                    reason: reason.trim().to_string(),
                });
            }
        }
        let realisation: GuardRealisation = if heading.comment.has_mark(MarkKind::Code) {
            GuardRealisation::OwnMechanism
        } else if is_enforced {
            GuardRealisation::CoveredByAssumption
        } else {
            GuardRealisation::Nothing
        };
        Ok(Guard {
            name: heading.name.to_string(),
            sentence: heading.comment.sentence.clone(),
            definition: self
                .module_set
                .definition(id)
                .map(|definition: &Definition| written_on_one_line(&definition.body))
                .unwrap_or_default(),
            realisation,
            code: self.code_named_in(heading.comment)?,
            tested_by: self.tests_named_in(heading.comment)?,
            covered_by,
            place: Some(place(self.module_set.module_of(id), heading.line)),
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
                    ElementKind::StateFunction | ElementKind::Eventually => {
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
        let models: BTreeSet<usize> = self
            .classified_statements
            .models_of(self.module_set, invariant_id);
        self.classified_statements
            .elements_of(ElementKind::Action)
            .into_iter()
            .filter(|action_id: &StatementId| {
                !self
                    .classified_statements
                    .models_of(self.module_set, *action_id)
                    .is_disjoint(&models)
            })
            .filter(|action_id: &StatementId| {
                !self
                    .named_statements
                    .variables_changed(*action_id)
                    .is_disjoint(&read_ids)
            })
            .collect()
    }

    fn add_parts_of_part(&self, links: &mut ModelLinks, id: StatementId) {
        let held_parts: Vec<HeldPart> = self
            .part_fields(id)
            .into_iter()
            .flat_map(|field: PartField| field.held_parts)
            .collect();
        self.add_held_parts(links, self.element_id(id, ElementKind::Part), held_parts);
    }

    fn add_parts_of_variable(&self, links: &mut ModelLinks, id: StatementId) {
        self.add_held_parts(
            links,
            self.element_id(id, ElementKind::Variable),
            self.parts_held_by_variable(id),
        );
    }

    fn add_held_parts(&self, links: &mut ModelLinks, holder_id: String, held_parts: Vec<HeldPart>) {
        for held_part in held_parts {
            links.add(holder_id.clone(), held_part.part_id, LinkKind::Holds);
        }
    }

    fn part_fields(&self, id: StatementId) -> Vec<PartField> {
        self.held_parts
            .fields_of(id)
            .into_iter()
            .map(|field: RecordField| PartField {
                name: field.name.to_string(),
                set: written_on_one_line(field.set),
                held_parts: self
                    .with_element_ids(self.held_parts.named_in(id.module_index, field.set)),
                references: self.references_held(id, field.name),
            })
            .collect()
    }

    fn parts_held_by_variable(&self, variable_id: StatementId) -> Vec<HeldPart> {
        self.with_element_ids(self.held_parts.of_variable(variable_id))
    }

    fn with_element_ids(&self, held_parts: Vec<HeldPartStatement>) -> Vec<HeldPart> {
        held_parts
            .into_iter()
            .map(|held_part: HeldPartStatement| HeldPart {
                part_id: self.element_id(held_part.part_id, ElementKind::Part),
                multiplicity: held_part.multiplicity,
            })
            .collect()
    }

    fn references_held(&self, part_id: StatementId, field_name: &str) -> Vec<PartReference> {
        self.references
            .iter()
            .filter(|reference: &&ReferenceBetweenParts| {
                reference.holder.part_id == part_id && reference.holder.name == field_name
            })
            .map(|reference: &ReferenceBetweenParts| PartReference {
                part_id: self.element_id(reference.target.part_id, ElementKind::Part),
                field_name: reference.target.name.to_string(),
                is_optional: reference.is_optional,
                other_allowed_value: reference.other_allowed_value.map(str::to_string),
                uses_every_target: reference.uses_every_target,
                invariant_id: self.element_id(reference.invariant_id, ElementKind::Invariant),
            })
            .collect()
    }

    pub fn part_matches(&self) -> Vec<PartMatch> {
        self.matches
            .matches
            .iter()
            .map(|part_match: &MatchBetweenParts| PartMatch {
                ends: part_match.ends.map(|end: MatchEnd| PartMatchEnd {
                    variable_id: self.element_id(end.variable_id, ElementKind::Variable),
                    part_id: self.element_id(end.field.part_id, ElementKind::Part),
                    field_name: end.field.name.to_string(),
                }),
                comparisons: part_match
                    .comparisons
                    .iter()
                    .map(|comparison: &MatchingComparison| self.field_comparison(comparison))
                    .collect(),
            })
            .collect()
    }

    fn field_comparison(&self, comparison: &MatchingComparison) -> FieldComparison {
        let state_function_id =
            |id: StatementId| -> String { self.element_id(id, ElementKind::StateFunction) };
        let ComparisonPlace {
            definition_id,
            line,
            ..
        } = comparison.written_at;
        FieldComparison {
            definition_name: self.module_set.heading(definition_id).name.to_string(),
            place: place(self.module_set.module_of(definition_id), line),
            state_function_id: state_function_id(comparison.state_function_id),
            outermost_state_function_ids: comparison
                .outermost_state_function_ids
                .iter()
                .copied()
                .map(state_function_id)
                .collect(),
        }
    }

    /// The comparisons of the state functions with a side that is not followed, then the
    /// definitions that are not read.
    pub fn unfollowed_comparisons(&self) -> Vec<UnfollowedComparison> {
        let unfollowed = |kind: UnfollowedKind, id: StatementId, line: usize| -> _ {
            UnfollowedComparison {
                kind,
                definition_name: self.module_set.heading(id).name.to_string(),
                place: place(self.module_set.module_of(id), line),
            }
        };
        let untraced_sides = self.matches.skipped_comparisons.iter().map(
            |written_at: &ComparisonPlace| -> UnfollowedComparison {
                unfollowed(
                    UnfollowedKind::UntracedSide,
                    written_at.definition_id,
                    written_at.line,
                )
            },
        );
        let unread_definitions = self.matches.unread_definition_ids.iter().map(
            |id: &StatementId| -> UnfollowedComparison {
                unfollowed(
                    UnfollowedKind::UnreadDefinition,
                    *id,
                    self.module_set.heading(*id).line,
                )
            },
        );
        untraced_sides.chain(unread_definitions).collect()
    }

    /// The code and the tests named above what is not shown, where they do not exist: no node says so.
    pub fn missing_code_of_unshown(&self) -> Result<Vec<ModelFault>> {
        let unclassified_ids = self
            .classified_statements
            .classification_by_id
            .iter()
            .filter(|(_, classification): &(&StatementId, &Classification)| {
                **classification == Classification::Unclassified
            })
            .map(|(id, _): (&StatementId, &Classification)| *id);
        let unshown_ids: Vec<StatementId> = unclassified_ids
            .chain(self.actions_in_steps.unshown_ids(self.module_set))
            .filter(|id: &StatementId| id.kind == StatementKind::Definition)
            .collect();
        let mut faults: Vec<ModelFault> = Vec::new();
        for id in unshown_ids {
            let heading: Heading = self.module_set.heading(id);
            for mark in &heading.comment.marks {
                let code_match: CodeMatch = match mark.kind {
                    MarkKind::Code => self.code.code_reference(&mark.content)?.code_match,
                    MarkKind::Test => self.code.test_reference(&mark.content)?.test_match,
                    _ => continue,
                };
                if !code_match.exists() {
                    let missing: String = code_match.what_is_missing(&mark.content);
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

fn id_of_assumption(module: &Module, assumption: &AssumptionComment) -> String {
    let name_or_sentence: &str = assumption.name().unwrap_or(&assumption.comment.sentence);
    assumption_id(module.name, name_or_sentence)
}

fn place(module: &Module, line: usize) -> TlaPlace {
    TlaPlace {
        file: module.path.to_string(),
        line,
    }
}
