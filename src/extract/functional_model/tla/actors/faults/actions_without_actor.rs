//! The actions that have no `@actor`, where actors are declared or another action of the model has
//! one.

use crate::extract::functional_model::element_kind::ElementKind;
use crate::extract::functional_model::tla::actors::declared_actors::DeclaredActors;
use crate::extract::functional_model::tla::classification::{fault_at, ClassifiedStatements};
use crate::extract::functional_model::tla::mark::MarkKind;
use crate::extract::functional_model::tla::module_set::{Heading, ModuleSet, StatementId};
use crate::model::{ModelFault, ModelFaultKind};
use std::collections::BTreeSet;

pub fn actions_without_actor(
    module_set: &ModuleSet,
    classified_statements: &ClassifiedStatements,
    declared_actors: &DeclaredActors,
) -> Vec<ModelFault> {
    let action_ids: Vec<StatementId> = classified_statements.elements_of(ElementKind::Action);
    let has_actor_mark =
        |id: StatementId| -> bool { module_set.heading(id).comment.has_mark(MarkKind::Actor) };
    let models_with_actor_mark: BTreeSet<usize> = action_ids
        .iter()
        .filter(|id: &&StatementId| has_actor_mark(**id))
        .flat_map(|id: &StatementId| classified_statements.models_of(module_set, *id))
        .collect();
    let is_asked_for_actor = |id: StatementId| -> bool {
        !declared_actors.actors.is_empty()
            || !classified_statements
                .models_of(module_set, id)
                .is_disjoint(&models_with_actor_mark)
    };
    action_ids
        .iter()
        .copied()
        .filter(|id: &StatementId| !has_actor_mark(*id) && is_asked_for_actor(*id))
        .map(|id: StatementId| {
            let heading: Heading = module_set.heading(id);
            let mut text: String = format!(
                "{} has no {} saying who does it",
                heading.name,
                MarkKind::Actor.written()
            );
            if declared_actors.has_module {
                text = format!("{text}: {}", declared_actors.known_names());
            }
            fault_at(
                module_set,
                id.module_index,
                heading.line,
                ModelFaultKind::ActionWithoutActor,
                text,
            )
        })
        .collect()
}
