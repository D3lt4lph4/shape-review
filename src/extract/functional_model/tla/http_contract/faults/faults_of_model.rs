//! The faults of the models that leave open who does an action or what is served: no HTTP contract
//! follows from a model that has one. The others say nothing of the routes.

use crate::extract::functional_model::tla::mark::MarkKind;
use crate::extract::functional_model::tla::module::Module;
use crate::extract::functional_model::tla::module_set::ModuleSet;
use crate::model::{
    HttpContractFault, HttpContractFaultKind, ModelFault, ModelFaultKind, TlaPlace,
};

pub fn faults_of_model(
    module_set: &ModuleSet,
    model_faults: &[ModelFault],
) -> Vec<HttpContractFault> {
    model_faults
        .iter()
        .filter(|model_fault: &&ModelFault| prevents_http_contract(module_set, model_fault))
        .map(|model_fault: &ModelFault| HttpContractFault {
            kind: HttpContractFaultKind::FaultOfModel(model_fault.kind),
            text: model_fault.text.clone(),
            place: model_fault.place.clone(),
        })
        .collect()
}

fn prevents_http_contract(module_set: &ModuleSet, model_fault: &ModelFault) -> bool {
    match model_fault.kind {
        ModelFaultKind::ServedWithoutReader
        | ModelFaultKind::ProgramAsReader
        | ModelFaultKind::ReaderNamedTwice
        | ModelFaultKind::UndeclaredActor
        | ModelFaultKind::ActorWithoutAction
        | ModelFaultKind::ActorDeclaredTwice
        | ModelFaultKind::ActorWithoutSentence
        | ModelFaultKind::NoActorsModule => true,
        ModelFaultKind::UnknownMark | ModelFaultKind::MisplacedMark => {
            mark_kind_at(module_set, &model_fault.place).is_some_and(is_mark_of_http_contract)
        }
        // `ActionWithoutActor` is told for every action, by the contract itself.
        _ => false,
    }
}

fn mark_kind_at(module_set: &ModuleSet, place: &TlaPlace) -> Option<MarkKind> {
    module_set
        .modules()
        .iter()
        .find(|module: &&Module| module.path == place.file)?
        .mark_kind_by_line
        .get(&place.line)
        .copied()
}

/// Whether the mark says who does an action, who there is to do it, or what is served.
fn is_mark_of_http_contract(mark_kind: MarkKind) -> bool {
    matches!(
        mark_kind,
        MarkKind::Actor
            | MarkKind::Person
            | MarkKind::Service
            | MarkKind::Program
            | MarkKind::Served
    )
}
