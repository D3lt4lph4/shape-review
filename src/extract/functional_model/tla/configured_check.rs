//! What a `.cfg` file makes TLC check, once its names are found in the modules.

use super::configuration::{Configuration, ConfiguredName};
use super::module_set::{ModuleSet, StatementId};
use super::named_statements::NamedStatements;
use crate::model::{ModelFault, ModelFaultKind, TlaPlace};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ConfiguredCheck {
    pub invariant_ids: Vec<StatementId>,
    /// The definitions that say which steps are taken.
    step_ids: Vec<StatementId>,
}

impl ConfiguredCheck {
    pub fn new(
        module_set: &ModuleSet,
        configuration: &Configuration,
        faults: &mut Vec<ModelFault>,
    ) -> Option<ConfiguredCheck> {
        let mut report = |kind: ModelFaultKind, line: usize, text: String| {
            faults.push(ModelFault {
                kind,
                text,
                place: TlaPlace {
                    file: configuration.path.to_string(),
                    line,
                },
            });
        };
        let Some(module_index) = module_checked(module_set, configuration) else {
            report(
                ModelFaultKind::NoModel,
                1,
                "no module has the name of this file, or the part of it before a `_`".to_string(),
            );
            return None;
        };
        let mut invariant_ids: Vec<StatementId> = Vec::new();
        for invariant in &configuration.invariants {
            match module_set.find_from_configuration(module_index, invariant.name) {
                Some(id) if module_set.definition(id).is_some() => invariant_ids.push(id),
                _ => report(
                    ModelFaultKind::UndefinedInvariant,
                    invariant.line,
                    format!(
                        "{} is to be checked, and no module defines it",
                        invariant.name
                    ),
                ),
            }
        }
        let step_ids: Vec<StatementId> = configuration
            .steps
            .iter()
            .filter_map(|step: &ConfiguredName| {
                module_set.find_from_configuration(module_index, step.name)
            })
            .collect();
        Some(ConfiguredCheck {
            invariant_ids,
            step_ids,
        })
    }

    /// Everything the check covers: the invariants with all they are built from, and the actions
    /// among the steps it takes. Without an invariant it checks nothing.
    pub fn covered(
        &self,
        named_statements: &NamedStatements,
        action_ids: &BTreeSet<StatementId>,
    ) -> BTreeSet<StatementId> {
        if self.invariant_ids.is_empty() {
            return BTreeSet::new();
        }
        let of_invariants: BTreeSet<StatementId> = self
            .invariant_ids
            .iter()
            .flat_map(|invariant_id: &StatementId| named_statements.reached_from(*invariant_id))
            .collect();
        let of_steps: BTreeSet<StatementId> = self
            .step_ids
            .iter()
            .flat_map(|step_id: &StatementId| named_statements.reached_from(*step_id))
            .filter(|reached_id: &StatementId| action_ids.contains(reached_id))
            .collect();
        of_invariants.union(&of_steps).copied().collect()
    }
}

/// The module a configuration is for: `Floor.cfg` and `Floor_two_lines.cfg` are for `Floor`. Of
/// several, the one with the longest name.
fn module_checked(module_set: &ModuleSet, configuration: &Configuration) -> Option<usize> {
    let file_name: &str = configuration.file_name();
    (0..module_set.modules().len())
        .filter(|module_index: &usize| {
            let after_name: Option<&str> =
                file_name.strip_prefix(module_set.modules()[*module_index].name);
            after_name.is_some_and(|rest: &str| rest.is_empty() || rest.starts_with('_'))
        })
        .max_by_key(|module_index: &usize| module_set.modules()[*module_index].name.len())
}
