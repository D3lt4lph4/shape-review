//! How far each statement is verified: checked or only computed by TLC, tested, or only declared.

use super::check_reach::{CheckReach, CheckedModel};
use super::configured_check::ConfiguredCheck;
use super::mark::MarkKind;
use super::module_set::StatementId;
use crate::extract::functional_model::element_kind::ElementKind;
use crate::model::Cover;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CoveredStatements {
    checked_ids: BTreeSet<StatementId>,
    computed_ids: BTreeSet<StatementId>,
    tested_ids: BTreeSet<StatementId>,
}

impl CoveredStatements {
    pub fn new(checked_model: CheckedModel, checks: &[ConfiguredCheck]) -> CoveredStatements {
        let reaches: Vec<CheckReach> = checks
            .iter()
            .filter(|check: &&ConfiguredCheck| check.gives_cover())
            .map(|check: &ConfiguredCheck| checked_model.reach_of(check))
            .collect();
        CoveredStatements {
            checked_ids: reaches
                .iter()
                .flat_map(|reach: &CheckReach| reach.checked_ids.iter().copied())
                .collect(),
            computed_ids: reaches
                .iter()
                .flat_map(|reach: &CheckReach| reach.evaluated_ids.iter().copied())
                .collect(),
            tested_ids: tested_elements_of(&checked_model, ElementKind::Invariant)
                .flat_map(|id: StatementId| checked_model.named_statements.reached_from(id))
                .chain(tested_elements_of(&checked_model, ElementKind::Eventually))
                .collect(),
        }
    }

    pub fn cover_of(&self, id: StatementId) -> Cover {
        if self.checked_ids.contains(&id) {
            Cover::Checked
        } else if self.computed_ids.contains(&id) {
            Cover::Computed
        } else if self.tested_ids.contains(&id) {
            Cover::Tested
        } else {
            Cover::Declared
        }
    }
}

/// The elements of a kind that a test is named for.
fn tested_elements_of<'m>(
    checked_model: &'m CheckedModel,
    kind: ElementKind,
) -> impl Iterator<Item = StatementId> + 'm {
    checked_model
        .classified_statements
        .elements_of(kind)
        .into_iter()
        .filter(|id: &StatementId| {
            checked_model
                .module_set
                .heading(*id)
                .comment
                .has_mark(MarkKind::Test)
        })
}
