//! How far each statement is verified: checked by TLC, tested, or only declared.

use super::classification::ClassifiedStatements;
use super::configured_check::ConfiguredCheck;
use super::mark::MarkKind;
use super::module_set::{ModuleSet, StatementId};
use super::named_statements::NamedStatements;
use crate::extract::functional_model::element_kind::ElementKind;
use crate::model::Cover;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CoveredStatements {
    checked_ids: BTreeSet<StatementId>,
    tested_ids: BTreeSet<StatementId>,
}

impl CoveredStatements {
    pub fn new(
        module_set: &ModuleSet,
        named_statements: &NamedStatements,
        classified_statements: &ClassifiedStatements,
        checks: &[ConfiguredCheck],
    ) -> CoveredStatements {
        let action_ids: BTreeSet<StatementId> = classified_statements
            .elements_of(ElementKind::Action)
            .into_iter()
            .collect();
        CoveredStatements {
            checked_ids: checks
                .iter()
                .flat_map(|check: &ConfiguredCheck| check.covered(named_statements, &action_ids))
                .collect(),
            tested_ids: classified_statements
                .elements_of(ElementKind::Invariant)
                .into_iter()
                .filter(|id: &StatementId| module_set.heading(*id).comment.has_mark(MarkKind::Test))
                .flat_map(|id: StatementId| named_statements.reached_from(id))
                .collect(),
        }
    }

    pub fn cover_of(&self, id: StatementId) -> Cover {
        if self.checked_ids.contains(&id) {
            Cover::Checked
        } else if self.tested_ids.contains(&id) {
            Cover::Tested
        } else {
            Cover::Declared
        }
    }
}
