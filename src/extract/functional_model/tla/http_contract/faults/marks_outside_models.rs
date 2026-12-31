//! The marks that say who does an action or what is served, in the modules that belong to no model:
//! nothing follows from them. Those in the modules of steps are faults of the model already.

use super::http_contract_fault::{HttpContractFault, HttpContractFaultKind};
use crate::extract::functional_model::tla::mark::{Mark, MarkKind};
use crate::extract::functional_model::tla::module_set::{Heading, ModuleSet, StatementId};
use crate::model::TlaPlace;

pub fn marks_outside_models(module_set: &ModuleSet) -> Vec<HttpContractFault> {
    module_set
        .statements()
        .into_iter()
        .filter(|id: &StatementId| {
            !module_set.is_of_steps(id.module_index)
                && module_set.models_of(id.module_index).is_empty()
        })
        .flat_map(|id: StatementId| marks_of_statement(module_set, id))
        .collect()
}

fn marks_of_statement(module_set: &ModuleSet, id: StatementId) -> Vec<HttpContractFault> {
    let heading: Heading = module_set.heading(id);
    heading
        .comment
        .marks
        .iter()
        .filter(|mark: &&Mark| matches!(mark.kind, MarkKind::Served | MarkKind::Actor))
        .map(|mark: &Mark| HttpContractFault {
            kind: HttpContractFaultKind::MarkOutsideModels,
            text: format!(
                "{} does not fit {}, which is in no model",
                mark.kind.written(),
                heading.name
            ),
            place: TlaPlace {
                file: module_set.module_of(id).path.to_string(),
                line: mark.line,
            },
        })
        .collect()
}
