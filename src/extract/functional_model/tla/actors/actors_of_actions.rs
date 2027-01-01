//! Who does each action: the `@actor` marks above it, one for each actor, each with the name of a
//! declared actor.

use super::declared_actors::DeclaredActors;
use crate::extract::functional_model::tla::element_comment::ElementComment;
use crate::extract::functional_model::tla::mark::{Mark, MarkKind};
use crate::model::Actor;

/// The names of the declared actors that the marks of an action name, each once, in the order they
/// are declared.
pub fn actors_of(comment: &ElementComment, declared_actors: &DeclaredActors) -> Vec<String> {
    declared_actors
        .actors
        .iter()
        .filter(|actor: &&Actor| {
            comment
                .marks_of(MarkKind::Actor)
                .any(|mark: &Mark| mark.content == actor.name)
        })
        .map(|actor: &Actor| actor.name.clone())
        .collect()
}
