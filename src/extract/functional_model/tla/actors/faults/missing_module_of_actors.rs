//! Marks that name actors, without the module that declares them.

use crate::extract::functional_model::tla::actors::naming_mark::NamingMark;
use crate::extract::functional_model::tla::classification::fault_at;
use crate::extract::functional_model::tla::model_folder::ACTORS_MODULE_PATH;
use crate::extract::functional_model::tla::module_set::ModuleSet;
use crate::model::{ModelFault, ModelFaultKind};

/// One fault for all the marks, where the first of them is: what is missing is one module.
pub fn missing_module_of_actors(
    module_set: &ModuleSet,
    naming_marks: &[NamingMark],
) -> Option<ModelFault> {
    let first_mark: &NamingMark = naming_marks
        .iter()
        .find(|naming_mark: &&NamingMark| !naming_mark.actor_names().is_empty())?;
    let text: String = format!(
        "{} names an actor, and there is no module {ACTORS_MODULE_PATH} to declare it",
        first_mark.mark.kind.written()
    );
    Some(fault_at(
        module_set,
        first_mark.element_id.module_index,
        first_mark.mark.line,
        ModelFaultKind::NoActorsModule,
        text,
    ))
}
