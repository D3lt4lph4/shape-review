//! The declared actors that no mark names: they do no action and read nothing. One that only reads is
//! an actor all the same.

use crate::extract::functional_model::tla::actors::declared_actors::DeclaredActors;
use crate::extract::functional_model::tla::actors::naming_mark::NamingMark;
use crate::model::{Actor, ModelFault, ModelFaultKind};
use std::collections::BTreeSet;

pub fn actors_without_action(
    declared_actors: &DeclaredActors,
    naming_marks: &[NamingMark],
) -> Vec<ModelFault> {
    let named_actors: BTreeSet<&str> = naming_marks
        .iter()
        .flat_map(|naming_mark: &NamingMark| naming_mark.actor_names())
        .collect();
    declared_actors
        .actors
        .iter()
        .filter(|actor: &&Actor| !named_actors.contains(actor.name.as_str()))
        .map(|actor: &Actor| ModelFault {
            kind: ModelFaultKind::ActorWithoutAction,
            text: format!("the actor {} does no action and reads nothing", actor.name),
            place: actor.place.clone(),
        })
        .collect()
}
