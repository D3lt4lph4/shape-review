//! Which element of a model each statement is, by the conventions; what fits none is reported.

use super::body_names::{is_temporal, says_sooner_or_later};
use super::configured_check::ConfiguredCheck;
use super::element_comment::ElementComment;
use super::mark::{Mark, MarkKind};
use super::module::{Definition, Module};
use super::module_set::{Heading, ModuleSet, StatementId, StatementKind};
use super::named_statements::NamedStatements;
use super::next_alternatives::{next_alternatives, NextAlternative};
use super::record_fields::record_fields;
use crate::extract::functional_model::element_kind::ElementKind;
use crate::model::{ModelFault, ModelFaultKind, TlaPlace};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const NEXT: &str = "Next";
const INIT: &str = "Init";
/// The definitions that TLA+ needs and that say nothing of the model themselves.
const LEFT_OUT_NAMES: [&str; 3] = [INIT, NEXT, "vars"];

/// What a statement is in the picture of the models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Classification {
    Element(ElementKind),
    /// Never shown, by the conventions.
    LeftOut,
    /// Fits none of the conventions, and is reported.
    Unclassified,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ClassifiedStatements {
    pub classification_by_id: BTreeMap<StatementId, Classification>,
    /// The models whose `Next` names each action.
    pub models_by_action: BTreeMap<StatementId, BTreeSet<usize>>,
}

impl ClassifiedStatements {
    pub fn new(
        module_set: &ModuleSet,
        named_statements: &NamedStatements,
        checks: &[ConfiguredCheck],
        faults: &mut Vec<ModelFault>,
    ) -> ClassifiedStatements {
        let models_by_action: BTreeMap<StatementId, BTreeSet<usize>> =
            models_by_action(module_set, faults);
        let mut classifier: Classifier = Classifier {
            module_set,
            named_statements,
            checked_invariant_ids: checks
                .iter()
                .flat_map(|check: &ConfiguredCheck| check.invariant_ids.clone())
                .collect(),
            action_ids: models_by_action.keys().copied().collect(),
            faults,
        };
        let mut classification_by_id: BTreeMap<StatementId, Classification> = BTreeMap::new();
        for module_index in 0..module_set.modules().len() {
            // Read with the actions, by `actions_in_steps`.
            if module_set.is_of_steps(module_index) {
                continue;
            }
            if module_set.models_of(module_index).is_empty() {
                classifier.report_module_without_model(module_index);
                continue;
            }
            for id in module_set.statements_of(module_index) {
                if let Some(classification) = classifier.classification(id) {
                    classifier.report_misplaced_marks(id, classification);
                    classification_by_id.insert(id, classification);
                }
            }
        }
        ClassifiedStatements {
            classification_by_id,
            models_by_action,
        }
    }

    /// The models of a statement: those of its module, and those whose `Next` names it.
    pub fn models_of(&self, module_set: &ModuleSet, id: StatementId) -> BTreeSet<usize> {
        let mut models: BTreeSet<usize> = module_set.models_of(id.module_index);
        if let Some(models_with_action) = self.models_by_action.get(&id) {
            models.extend(models_with_action);
        }
        models
    }

    pub fn element_kind(&self, id: StatementId) -> Option<ElementKind> {
        match self.classification_by_id.get(&id) {
            Some(Classification::Element(kind)) => Some(*kind),
            _ => None,
        }
    }

    /// The statements that are elements of this kind.
    pub fn elements_of(&self, wanted_kind: ElementKind) -> Vec<StatementId> {
        self.classification_by_id
            .keys()
            .copied()
            .filter(|id: &StatementId| self.element_kind(*id) == Some(wanted_kind))
            .collect()
    }

    /// Whether what a definition says of a variable holds in a state or a step of the model: the
    /// start, a step or an invariant.
    pub fn states_a_fact(
        &self,
        module_set: &ModuleSet,
        named_statements: &NamedStatements,
        id: StatementId,
    ) -> bool {
        self.element_kind(id) == Some(ElementKind::Invariant)
            || module_set.heading(id).name == INIT
            || (self.classification_by_id.contains_key(&id) && named_statements.describes_step(id))
    }
}

pub(super) fn fault_at(
    module_set: &ModuleSet,
    module_index: usize,
    line: usize,
    kind: ModelFaultKind,
    text: String,
) -> ModelFault {
    ModelFault {
        kind,
        text,
        place: TlaPlace {
            file: module_set.modules()[module_index].path.to_string(),
            line,
        },
    }
}

/// The definitions that the `Next` of each model names, with the models.
fn models_by_action(
    module_set: &ModuleSet,
    faults: &mut Vec<ModelFault>,
) -> BTreeMap<StatementId, BTreeSet<usize>> {
    let mut models_by_action: BTreeMap<StatementId, BTreeSet<usize>> = BTreeMap::new();
    for (next_id, models) in models_by_next(module_set) {
        let module_index: usize = next_id.module_index;
        let next: Option<&Definition> = module_set.definition(next_id);
        for alternative in next.map_or(vec![], |next: &Definition| next_alternatives(&next.body)) {
            let (written, line): (String, usize) = match alternative {
                NextAlternative::Named { name, line } => {
                    match module_set.find(module_index, name) {
                        Some(id) if id.kind == StatementKind::Definition => {
                            models_by_action.entry(id).or_default().extend(&models);
                            continue;
                        }
                        _ => (name.to_string(), line),
                    }
                }
                NextAlternative::Unfollowed { written, line } => (written, line),
            };
            let text: String =
                format!("the alternative `{written}` of {NEXT} is not a definition named alone");
            faults.push(fault_at(
                module_set,
                module_index,
                line,
                ModelFaultKind::UnfollowedNext,
                text,
            ));
        }
    }
    models_by_action
}

/// Each `Next`, in whatever module it is, with the models that reach it.
fn models_by_next(module_set: &ModuleSet) -> BTreeMap<StatementId, BTreeSet<usize>> {
    let mut models_by_next: BTreeMap<StatementId, BTreeSet<usize>> = BTreeMap::new();
    for model_index in 0..module_set.modules().len() {
        if !module_set.is_model(model_index) {
            continue;
        }
        if let Some(next_id) = module_set.find(model_index, NEXT) {
            models_by_next
                .entry(next_id)
                .or_default()
                .insert(model_index);
        }
    }
    models_by_next
}

struct Classifier<'s, 'a> {
    module_set: &'s ModuleSet<'a>,
    named_statements: &'s NamedStatements,
    checked_invariant_ids: BTreeSet<StatementId>,
    action_ids: BTreeSet<StatementId>,
    faults: &'s mut Vec<ModelFault>,
}

impl Classifier<'_, '_> {
    fn report(&mut self, id: StatementId, line: usize, kind: ModelFaultKind, text: String) {
        self.faults
            .push(fault_at(self.module_set, id.module_index, line, kind, text));
    }

    fn report_module_without_model(&mut self, module_index: usize) {
        let unshown_count: usize = self
            .module_set
            .statements_of(module_index)
            .into_iter()
            .filter(|id: &StatementId| {
                let comment: &ElementComment = self.module_set.heading(*id).comment;
                match id.kind {
                    StatementKind::Definition => !comment.has_mark(MarkKind::Checking),
                    StatementKind::Constant => !comment.marks.is_empty(),
                    StatementKind::Variable => true,
                }
            })
            .count();
        if unshown_count == 0 {
            return;
        }
        let module: &Module = &self.module_set.modules()[module_index];
        let text: String = if self.module_set.is_of_runs(module_index) {
            format!(
                "{} is in the folder of the runs, which is in no model: what it defines without {} ({unshown_count}) is not shown",
                module.name,
                MarkKind::Checking.written()
            )
        } else {
            format!(
                "no model extends {}: what it defines ({unshown_count}) is in no model",
                module.name
            )
        };
        self.faults.push(fault_at(
            self.module_set,
            module_index,
            module.line,
            ModelFaultKind::NoModel,
            text,
        ));
    }

    /// What a statement is; nothing for an ordinary constant, which is a size of what TLC checks.
    fn classification(&mut self, id: StatementId) -> Option<Classification> {
        match self.module_set.definition(id) {
            Some(definition) => Some(self.classification_of_definition(id, &definition.clone())),
            None if id.kind == StatementKind::Variable => {
                Some(Classification::Element(ElementKind::Variable))
            }
            None => self.classification_of_constant(id),
        }
    }

    fn classification_of_constant(&mut self, id: StatementId) -> Option<Classification> {
        let heading: Heading = self.module_set.heading(id);
        let kind_mark: Option<&Mark> = heading
            .comment
            .marks
            .iter()
            .find(|mark: &&Mark| kind_said_by(mark.kind).is_some());
        if let Some(kind) = kind_mark.and_then(|mark: &Mark| kind_said_by(mark.kind)) {
            return Some(Classification::Element(kind));
        }
        if heading.parameter_count == 0 {
            // Its marks, if it has any, are reported as misplaced.
            return (!heading.comment.marks.is_empty()).then_some(Classification::Unclassified);
        }
        let text: String = format!(
            "{} is declared without a mark that says its kind: {}, {} or {}",
            heading.name,
            MarkKind::StateFunction.written(),
            MarkKind::Action.written(),
            MarkKind::Invariant.written()
        );
        self.report(id, heading.line, ModelFaultKind::ConstantWithoutKind, text);
        Some(Classification::Unclassified)
    }

    fn classification_of_definition(
        &mut self,
        id: StatementId,
        definition: &Definition,
    ) -> Classification {
        if definition.comment.has_mark(MarkKind::Checking)
            || LEFT_OUT_NAMES.contains(&definition.name)
        {
            return Classification::LeftOut;
        }
        // Before the invariants: a run lists it as it lists them.
        if let Some(mark) = definition.comment.marks_of(MarkKind::Eventually).next() {
            if !says_sooner_or_later(&definition.body) {
                let text: String = format!(
                    "{} does not fit {}, which has neither `~>` nor `<>`",
                    mark.kind.written(),
                    definition.name
                );
                self.report(id, mark.line, ModelFaultKind::MisplacedMark, text);
            }
            return Classification::Element(ElementKind::Eventually);
        }
        // Before the temporal formulas: what stands under PROPERTIES is one more often than not.
        if self.checked_invariant_ids.contains(&id)
            || definition.comment.has_mark(MarkKind::Invariant)
        {
            return Classification::Element(ElementKind::Invariant);
        }
        if self.action_ids.contains(&id) {
            return Classification::Element(ElementKind::Action);
        }
        if self.names_temporal_formula(id) {
            return Classification::LeftOut;
        }
        if record_fields(&definition.body).is_some() {
            return Classification::Element(ElementKind::Part);
        }
        if self.named_statements.describes_step(id) {
            let variable_names: Vec<&str> = self
                .named_statements
                .variables_changed(id)
                .into_iter()
                .map(|variable_id: StatementId| self.module_set.heading(variable_id).name)
                .collect();
            let what_it_does: String = if variable_names.is_empty() {
                "speaks of the next state".to_string()
            } else {
                format!("changes {}", variable_names.join(", "))
            };
            let text: String = format!(
                "{} {what_it_does} and is not an alternative of {NEXT}",
                definition.name
            );
            self.report(id, definition.line, ModelFaultKind::ChangeOutsideNext, text);
            return Classification::Unclassified;
        }
        Classification::Element(ElementKind::StateFunction)
    }

    fn names_temporal_formula(&self, id: StatementId) -> bool {
        self.named_statements
            .reached_from(id)
            .into_iter()
            .any(|reached_id: StatementId| {
                self.module_set
                    .definition(reached_id)
                    .is_some_and(|definition: &Definition| is_temporal(&definition.body))
            })
    }

    /// Reports the marks that say nothing of what the statement is, and the names in marks that
    /// stand for nothing or for something of another kind.
    fn report_misplaced_marks(&mut self, id: StatementId, classification: Classification) {
        let heading: Heading = self.module_set.heading(id);
        let mut kind_mark_count: usize = 0;
        for mark in &heading.comment.marks {
            let says_kind: bool = kind_said_by(mark.kind).is_some();
            kind_mark_count += usize::from(says_kind);
            let is_second_kind: bool = says_kind && kind_mark_count > 1;
            if is_second_kind || !mark_fits(mark.kind, id.kind, classification) {
                let what_it_is: String = match classification {
                    Classification::Element(kind) => {
                        let how: &str = if id.kind == StatementKind::Constant {
                            " without a body"
                        } else {
                            ""
                        };
                        format!("{}{how}", kind.with_article())
                    }
                    Classification::LeftOut => "not shown".to_string(),
                    Classification::Unclassified => "no element of the model".to_string(),
                };
                let text: String = format!(
                    "{} does not fit {}, which is {what_it_is}",
                    mark.kind.written(),
                    heading.name
                );
                self.report(id, mark.line, ModelFaultKind::MisplacedMark, text);
            } else {
                self.report_wrong_names(id, mark);
            }
        }
    }

    fn report_wrong_names(&mut self, id: StatementId, mark: &Mark) {
        let Some(named_kind) = kind_named_by(mark.kind) else {
            return;
        };
        for name in mark.names() {
            let named_id: Option<StatementId> =
                self.module_set.find_from_mark(id.module_index, name);
            let fault: String = match named_id {
                None => "which no module declares".to_string(),
                Some(named_id) if self.could_be(named_id, named_kind) => continue,
                Some(_) => format!("which is not {}", named_kind.with_article()),
            };
            let text: String = format!("{} names {name}, {fault}", mark.kind.written());
            self.report(id, mark.line, ModelFaultKind::WrongNameInMark, text);
        }
    }

    /// Whether what a mark names can be of the kind it must be. Only a variable is a variable, and a
    /// variable is nothing else.
    fn could_be(&self, id: StatementId, kind: ElementKind) -> bool {
        (id.kind == StatementKind::Variable) == (kind == ElementKind::Variable)
    }
}

/// The kind that a mark gives to a constant.
fn kind_said_by(mark_kind: MarkKind) -> Option<ElementKind> {
    match mark_kind {
        MarkKind::StateFunction => Some(ElementKind::StateFunction),
        MarkKind::Action => Some(ElementKind::Action),
        MarkKind::Invariant => Some(ElementKind::Invariant),
        _ => None,
    }
}

/// The only kind of element that the names after a mark may stand for.
fn kind_named_by(mark_kind: MarkKind) -> Option<ElementKind> {
    match mark_kind {
        MarkKind::Reads | MarkKind::Changes => Some(ElementKind::Variable),
        MarkKind::BuiltFrom => Some(ElementKind::StateFunction),
        _ => None,
    }
}

fn mark_fits(
    mark_kind: MarkKind,
    statement_kind: StatementKind,
    classification: Classification,
) -> bool {
    let is_constant: bool = statement_kind == StatementKind::Constant;
    match classification {
        Classification::LeftOut => mark_kind == MarkKind::Checking,
        // What is wrong with it is reported already.
        Classification::Unclassified => mark_kind == MarkKind::Code && !is_constant,
        Classification::Element(element_kind) => match mark_kind {
            MarkKind::Code => true,
            MarkKind::Test => {
                matches!(
                    element_kind,
                    ElementKind::Invariant | ElementKind::Eventually
                )
            }
            MarkKind::Eventually => element_kind == ElementKind::Eventually,
            MarkKind::OneStep | MarkKind::Actor => element_kind == ElementKind::Action,
            MarkKind::Served => {
                matches!(
                    element_kind,
                    ElementKind::Variable | ElementKind::StateFunction
                )
            }
            MarkKind::Invariant => element_kind == ElementKind::Invariant,
            MarkKind::StateFunction | MarkKind::Reads => {
                is_constant && element_kind == ElementKind::StateFunction
            }
            MarkKind::Action | MarkKind::Changes | MarkKind::Precondition => {
                is_constant && element_kind == ElementKind::Action
            }
            MarkKind::BuiltFrom => is_constant && element_kind == ElementKind::Invariant,
            MarkKind::ComputedOnly => element_kind == ElementKind::StateFunction,
            // `@expected_to_fail` is a mark of a `.cfg` file alone, a guard stands with the steps, and
            // the declarations of actors are taken out of the comments before.
            MarkKind::Assumption
            | MarkKind::Checking
            | MarkKind::ExpectedToFail
            | MarkKind::Guard
            | MarkKind::CoveredBy
            | MarkKind::Person
            | MarkKind::Service
            | MarkKind::Program => false,
        },
    }
}
