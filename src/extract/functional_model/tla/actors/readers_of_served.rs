//! Who reads each variable and state function that is served: the names after `@served`, between
//! spaces, each that of a declared person or service.

use super::declared_actors::DeclaredActors;
use crate::extract::functional_model::tla::element_comment::ElementComment;
use crate::extract::functional_model::tla::mark::{Mark, MarkKind};
use crate::model::{Actor, ActorKind};

/// The names of the declared actors that the `@served` marks of an element name, each once, in the
/// order they are declared. The program is left out: it reads its own state without a route, and
/// naming it is a fault.
pub fn readers_of(comment: &ElementComment, declared_actors: &DeclaredActors) -> Vec<String> {
    declared_actors
        .actors
        .iter()
        .filter(|actor: &&Actor| actor.kind != ActorKind::Program)
        .filter(|actor: &&Actor| {
            comment.marks_of(MarkKind::Served).any(|mark: &Mark| {
                mark.content
                    .split_whitespace()
                    .any(|name: &str| name == actor.name)
            })
        })
        .map(|actor: &Actor| actor.name.clone())
        .collect()
}
