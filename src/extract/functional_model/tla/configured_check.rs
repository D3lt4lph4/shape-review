//! What a `.cfg` file makes TLC check, once its names are found in the modules.

use super::configuration::{Configuration, ConfiguredName};
use super::module_set::{ModuleSet, StatementId};
use super::run_expectation::RunExpectation;
use super::stand_in::StandIn;
use crate::model::{ModelFault, ModelFaultKind, TlaPlace};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ConfiguredCheck {
    pub path: String,
    /// The module the file is a run of.
    pub module_index: usize,
    /// Everything it lists: invariants, and what must happen sooner or later.
    pub invariant_ids: Vec<StatementId>,
    /// The definitions that say which steps are taken.
    pub step_ids: Vec<StatementId>,
    /// What the run puts in the place of what.
    pub replacement_by_replaced_id: BTreeMap<StatementId, StatementId>,
    pub expectation: RunExpectation,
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
        for wrong_mark in &configuration.wrong_marks {
            report(wrong_mark.kind, wrong_mark.line, wrong_mark.text.clone());
        }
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
        let replacement_by_replaced_id: BTreeMap<StatementId, StatementId> = configuration
            .stand_ins
            .iter()
            .filter_map(|stand_in: &StandIn| {
                let replaced_id: StatementId =
                    module_set.find_from_configuration(module_index, stand_in.name)?;
                let replacement_id: StatementId =
                    module_set.find_from_configuration(module_index, stand_in.replacement_name)?;
                Some((replaced_id, replacement_id))
            })
            .collect();
        Some(ConfiguredCheck {
            path: configuration.path.to_string(),
            module_index,
            invariant_ids,
            step_ids,
            replacement_by_replaced_id,
            expectation: configuration.expectation,
        })
    }

    /// Whether TLC judges this very definition in the run: it is listed, and nothing stands in its
    /// place.
    pub fn judges(&self, id: StatementId) -> bool {
        self.invariant_ids.contains(&id) && !self.replacement_by_replaced_id.contains_key(&id)
    }

    /// Whether the run says something of the model: it is expected to pass, and it judges
    /// something.
    pub fn gives_cover(&self) -> bool {
        self.expectation == RunExpectation::Passes && !self.invariant_ids.is_empty()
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
