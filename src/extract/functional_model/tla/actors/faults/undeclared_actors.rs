//! The names in the marks that are those of no declared actor.

use crate::extract::functional_model::tla::actors::declared_actors::DeclaredActors;
use crate::extract::functional_model::tla::actors::naming_mark::NamingMark;
use crate::extract::functional_model::tla::classification::fault_at;
use crate::extract::functional_model::tla::module_set::ModuleSet;
use crate::model::{ModelFault, ModelFaultKind};

pub fn undeclared_actors(
    module_set: &ModuleSet,
    declared_actors: &DeclaredActors,
    naming_marks: &[NamingMark],
) -> Vec<ModelFault> {
    let mut faults: Vec<ModelFault> = Vec::new();
    for naming_mark in naming_marks {
        for actor_name in naming_mark.actor_names() {
            if declared_actors.is_declared(actor_name) {
                continue;
            }
            let written: String = format!("{} {actor_name}", naming_mark.mark.kind.written());
            let text: String = format!(
                "{} names no declared actor: {}",
                written.trim_end(),
                declared_actors.known_names()
            );
            faults.push(fault_at(
                module_set,
                naming_mark.element_id.module_index,
                naming_mark.mark.line,
                ModelFaultKind::UndeclaredActor,
                text,
            ));
        }
    }
    faults
}
