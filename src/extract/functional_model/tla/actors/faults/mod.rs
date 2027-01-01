//! What does not agree between the declared actors and the marks that name them.

mod actions_without_actor;
mod actors_without_action;
mod missing_module_of_actors;
mod undeclared_actors;
mod wrong_readers;

use self::actions_without_actor::actions_without_actor;
use self::actors_without_action::actors_without_action;
use self::missing_module_of_actors::missing_module_of_actors;
use self::undeclared_actors::undeclared_actors;
use self::wrong_readers::wrong_readers;
use super::declared_actors::DeclaredActors;
use super::naming_mark::{naming_marks, NamingMark};
use crate::extract::functional_model::tla::classification::ClassifiedStatements;
use crate::extract::functional_model::tla::module_set::ModuleSet;
use crate::model::ModelFault;

pub fn faults_of_actors(
    module_set: &ModuleSet,
    classified_statements: &ClassifiedStatements,
    declared_actors: &DeclaredActors,
) -> Vec<ModelFault> {
    let naming_marks: Vec<NamingMark> = naming_marks(module_set, classified_statements);
    let mut faults: Vec<ModelFault> =
        actions_without_actor(module_set, classified_statements, declared_actors);
    faults.extend(wrong_readers(module_set, declared_actors, &naming_marks));
    if declared_actors.has_module {
        faults.extend(undeclared_actors(
            module_set,
            declared_actors,
            &naming_marks,
        ));
        faults.extend(actors_without_action(declared_actors, &naming_marks));
    } else {
        faults.extend(missing_module_of_actors(module_set, &naming_marks));
    }
    faults
}
