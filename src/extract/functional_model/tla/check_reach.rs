//! What one run of TLC judges, and what it only works out.

use super::classification::{Classification, ClassifiedStatements};
use super::configured_check::ConfiguredCheck;
use super::held_parts::{HeldPartStatement, HeldParts};
use super::mark::MarkKind;
use super::module_set::{ModuleSet, StatementId, StatementKind};
use super::named_statements::NamedStatements;
use super::record_fields::RecordField;
use crate::extract::functional_model::element_kind::ElementKind;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CheckReach {
    /// The listed invariants with what they judge, what must happen sooner or later, the actions of the steps with what they use,
    /// the variables and their parts.
    pub checked_ids: BTreeSet<StatementId>,
    /// Everything TLC evaluates, judged or not.
    pub evaluated_ids: BTreeSet<StatementId>,
}

/// What is needed to say what a run reaches.
#[derive(Debug, Clone, Copy)]
pub(super) struct CheckedModel<'s, 'a> {
    pub module_set: &'s ModuleSet<'a>,
    pub named_statements: &'s NamedStatements,
    pub classified_statements: &'s ClassifiedStatements,
    pub held_parts: HeldParts<'s, 'a>,
}

impl CheckedModel<'_, '_> {
    pub fn reach_of(&self, check: &ConfiguredCheck) -> CheckReach {
        let eventually_ids: BTreeSet<StatementId> = check
            .invariant_ids
            .iter()
            .copied()
            .filter(|id: &StatementId| {
                self.is_element(*id, ElementKind::Eventually) && check.judges(*id)
            })
            .collect();
        // Not a run of the model: only what must happen sooner or later may be left to it.
        if self.module_set.is_of_steps(check.module_index) {
            return CheckReach {
                checked_ids: eventually_ids,
                evaluated_ids: BTreeSet::new(),
            };
        }
        let evaluated_ids: BTreeSet<StatementId> = self.walk(
            check
                .invariant_ids
                .iter()
                .chain(&check.step_ids)
                .map(|id: &StatementId| replaced_or_itself(check, *id))
                .collect(),
            |named_id: StatementId| Some(replaced_or_itself(check, named_id)),
        );
        let is_run_as_written =
            |id: &StatementId| -> bool { !check.replacement_by_replaced_id.contains_key(id) };
        let listed_ids: BTreeSet<StatementId> = check
            .invariant_ids
            .iter()
            .copied()
            .filter(|id: &StatementId| self.is_element(*id, ElementKind::Invariant))
            .filter(is_run_as_written)
            .collect();
        let action_ids: BTreeSet<StatementId> = self
            .walk(check.step_ids.clone(), |named_id: StatementId| {
                Some(replaced_or_itself(check, named_id))
            })
            .into_iter()
            .filter(|id: &StatementId| self.is_element(*id, ElementKind::Action))
            .collect();
        // A stand-in, a helper of the checker and what is marked as only computed end the walk.
        let judged_ids: BTreeSet<StatementId> = self.walk(
            listed_ids.iter().chain(&action_ids).copied().collect(),
            |named_id: StatementId| {
                (is_run_as_written(&named_id)
                    && !self.has_mark(named_id, MarkKind::Checking)
                    && !self.has_mark(named_id, MarkKind::ComputedOnly))
                .then_some(named_id)
            },
        );
        let variable_ids: Vec<StatementId> = self
            .module_set
            .visible_from(check.module_index)
            .iter()
            .flat_map(|module_index: &usize| self.module_set.statements_of(*module_index))
            .filter(|id: &StatementId| self.is_element(*id, ElementKind::Variable))
            .collect();
        let part_ids: BTreeSet<StatementId> = self.parts_in_shapes(check, &variable_ids);
        let checked_ids: BTreeSet<StatementId> = judged_ids
            .into_iter()
            // An invariant is checked when it is listed, and an action when a step takes it.
            .filter(|id: &StatementId| {
                !self.is_element(*id, ElementKind::Invariant)
                    && !self.is_element(*id, ElementKind::Action)
            })
            .chain(listed_ids)
            .chain(eventually_ids)
            .chain(action_ids)
            .chain(variable_ids)
            .chain(part_ids)
            .filter(is_run_as_written)
            .collect();
        CheckReach {
            checked_ids,
            evaluated_ids,
        }
    }

    /// The roots and everything they name, directly or through what they name. `followed` says for
    /// each name what is walked into in its place, if anything.
    fn walk(
        &self,
        root_ids: Vec<StatementId>,
        followed: impl Fn(StatementId) -> Option<StatementId>,
    ) -> BTreeSet<StatementId> {
        let mut reached_ids: BTreeSet<StatementId> = root_ids.iter().copied().collect();
        let mut waiting_ids: Vec<StatementId> = root_ids;
        while let Some(waiting_id) = waiting_ids.pop() {
            for named_id in self.named_statements.directly_named_ids(waiting_id) {
                let Some(followed_id) = followed(named_id) else {
                    continue;
                };
                if reached_ids.insert(followed_id) {
                    waiting_ids.push(followed_id);
                }
            }
        }
        reached_ids
    }

    /// The parts that the variables hold, and those that the fields of these hold.
    fn parts_in_shapes(
        &self,
        check: &ConfiguredCheck,
        variable_ids: &[StatementId],
    ) -> BTreeSet<StatementId> {
        let mut part_ids: BTreeSet<StatementId> = BTreeSet::new();
        let mut waiting: Vec<HeldPartStatement> = variable_ids
            .iter()
            .flat_map(|variable_id: &StatementId| self.held_parts.of_variable(*variable_id))
            .collect();
        while let Some(held_part) = waiting.pop() {
            let part_id: StatementId = held_part.part_id;
            if check.replacement_by_replaced_id.contains_key(&part_id) || !part_ids.insert(part_id)
            {
                continue;
            }
            waiting.extend(self.held_parts.fields_of(part_id).into_iter().flat_map(
                |field: RecordField| self.held_parts.named_in(part_id.module_index, field.set),
            ));
        }
        part_ids
    }

    fn is_element(&self, id: StatementId, kind: ElementKind) -> bool {
        self.classified_statements.classification_by_id.get(&id)
            == Some(&Classification::Element(kind))
    }

    fn has_mark(&self, id: StatementId, mark_kind: MarkKind) -> bool {
        id.kind != StatementKind::Variable
            && self.module_set.heading(id).comment.has_mark(mark_kind)
    }
}

fn replaced_or_itself(check: &ConfiguredCheck, id: StatementId) -> StatementId {
    check
        .replacement_by_replaced_id
        .get(&id)
        .copied()
        .unwrap_or(id)
}
