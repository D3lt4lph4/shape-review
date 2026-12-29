//! The actions that are also written in steps, each in a module of its own (`<Action>InSteps`) with
//! the guards that keep the acting step right. Such a module is no model: of what it defines, only its
//! guards are told, with the action.

use super::classification::{fault_at, ClassifiedStatements};
use super::element_comment::ElementComment;
use super::mark::{Mark, MarkKind};
use super::module::Module;
use super::module_set::{Heading, ModuleSet, StatementId, StatementKind};
use crate::extract::functional_model::element_kind::ElementKind;
use crate::model::{ModelFault, ModelFaultKind};
use std::collections::{BTreeMap, BTreeSet};

/// What the name of a module adds to the name of the action it writes in steps.
const STEPS_MODULE_SUFFIX: &str = "InSteps";

/// The module that writes one action in steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepsModule {
    pub module_index: usize,
    pub guard_ids: Vec<StatementId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ActionsInSteps {
    pub steps_module_by_action: BTreeMap<StatementId, StepsModule>,
}

impl ActionsInSteps {
    pub fn new(
        module_set: &ModuleSet,
        classified_statements: &ClassifiedStatements,
        faults: &mut Vec<ModelFault>,
    ) -> ActionsInSteps {
        let mut steps_module_by_action: BTreeMap<StatementId, StepsModule> = BTreeMap::new();
        for (module_index, module) in module_set.modules().iter().enumerate() {
            if !module_set.is_of_steps(module_index) {
                continue;
            }
            faults.extend(misplaced_marks(module_set, module_index));
            faults.extend(wrong_covering_names(module_set, module_index));
            let mut report_module = |kind: ModelFaultKind, text: String| {
                faults.push(fault_at(module_set, module_index, module.line, kind, text));
            };
            let guard_ids: Vec<StatementId> = guards_of(module_set, module_index);
            if guard_ids.is_empty() {
                report_module(
                    ModelFaultKind::StepsWithoutGuard,
                    format!(
                        "{} marks no definition {}",
                        module.name,
                        MarkKind::Guard.written()
                    ),
                );
            }
            let Some(action_id) = action_in(module_set, classified_statements, module) else {
                report_module(
                    ModelFaultKind::StepsWithoutAction,
                    format!(
                        "{} is not named <Action>{STEPS_MODULE_SUFFIX} after an action: its guards are not shown",
                        module.name
                    ),
                );
                continue;
            };
            faults.extend(one_step_beside_steps(module_set, action_id, module.name));
            steps_module_by_action.insert(
                action_id,
                StepsModule {
                    module_index,
                    guard_ids,
                },
            );
        }
        ActionsInSteps {
            steps_module_by_action,
        }
    }

    /// Everything the modules of steps hold that no action tells.
    pub fn unshown_ids(&self, module_set: &ModuleSet) -> Vec<StatementId> {
        let shown_ids: BTreeSet<StatementId> = self
            .steps_module_by_action
            .values()
            .flat_map(|steps_module: &StepsModule| steps_module.guard_ids.iter().copied())
            .collect();
        module_set
            .statements()
            .into_iter()
            .filter(|id: &StatementId| {
                module_set.is_of_steps(id.module_index) && !shown_ids.contains(id)
            })
            .collect()
    }
}

fn action_in(
    module_set: &ModuleSet,
    classified_statements: &ClassifiedStatements,
    steps_module: &Module,
) -> Option<StatementId> {
    let action_name: &str = steps_module.name.strip_suffix(STEPS_MODULE_SUFFIX)?;
    classified_statements
        .elements_of(ElementKind::Action)
        .into_iter()
        .find(|id: &StatementId| module_set.heading(*id).name == action_name)
}

fn is_guard(module_set: &ModuleSet, id: StatementId) -> bool {
    id.kind == StatementKind::Definition && module_set.heading(id).comment.has_mark(MarkKind::Guard)
}

fn guards_of(module_set: &ModuleSet, module_index: usize) -> Vec<StatementId> {
    module_set
        .statements_of(module_index)
        .into_iter()
        .filter(|id: &StatementId| is_guard(module_set, *id))
        .collect()
}

fn misplaced_marks(module_set: &ModuleSet, module_index: usize) -> Vec<ModelFault> {
    let mut faults: Vec<ModelFault> = Vec::new();
    for id in module_set.statements_of(module_index) {
        let heading: Heading = module_set.heading(id);
        for mark in &heading.comment.marks {
            if !fits_in_steps(mark, id, heading.comment) {
                let text: String = format!(
                    "{} does not fit {}, in a module of steps",
                    mark.kind.written(),
                    heading.name
                );
                faults.push(fault_at(
                    module_set,
                    module_index,
                    mark.line,
                    ModelFaultKind::MisplacedMark,
                    text,
                ));
            }
        }
    }
    faults
}

fn fits_in_steps(mark: &Mark, id: StatementId, comment: &ElementComment) -> bool {
    if id.kind != StatementKind::Definition {
        return false;
    }
    let is_guard: bool = comment.has_mark(MarkKind::Guard);
    match mark.kind {
        MarkKind::Guard | MarkKind::Code | MarkKind::Invariant | MarkKind::Checking => true,
        MarkKind::Test => is_guard || comment.has_mark(MarkKind::Invariant),
        // A guard with code has a mechanism of its own, and is covered by one assumption at most.
        MarkKind::CoveredBy => {
            is_guard
                && !comment.has_mark(MarkKind::Code)
                && comment.marks_of(MarkKind::CoveredBy).next() == Some(mark)
        }
        _ => false,
    }
}

/// The names after `@covered_by` that no assumption has.
fn wrong_covering_names(module_set: &ModuleSet, module_index: usize) -> Vec<ModelFault> {
    let mut faults: Vec<ModelFault> = Vec::new();
    for guard_id in guards_of(module_set, module_index) {
        let covering_marks = module_set
            .heading(guard_id)
            .comment
            .marks_of(MarkKind::CoveredBy);
        for mark in covering_marks {
            let Some((assumption_name, _)) = mark.name_and_reason() else {
                continue;
            };
            if module_set
                .find_assumption(module_index, assumption_name)
                .is_none()
            {
                let text: String = format!(
                    "{} names {assumption_name}, which is the name of no assumption",
                    mark.kind.written()
                );
                faults.push(fault_at(
                    module_set,
                    module_index,
                    mark.line,
                    ModelFaultKind::WrongNameInMark,
                    text,
                ));
            }
        }
    }
    faults
}

/// The mark that says why an action is not written in steps, when it is.
fn one_step_beside_steps(
    module_set: &ModuleSet,
    action_id: StatementId,
    steps_module_name: &str,
) -> Option<ModelFault> {
    let heading: Heading = module_set.heading(action_id);
    let mark: &Mark = heading.comment.marks_of(MarkKind::OneStep).next()?;
    let text: String = format!(
        "{} says why {} is not written in steps, and {steps_module_name} writes it",
        mark.kind.written(),
        heading.name
    );
    Some(fault_at(
        module_set,
        action_id.module_index,
        mark.line,
        ModelFaultKind::MisplacedMark,
        text,
    ))
}
