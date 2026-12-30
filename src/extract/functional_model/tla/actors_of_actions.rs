//! Who does each action: the `@actor` marks above it, one for each actor.
//!
//! A model that has no `@actor` at all says nothing of who does its actions, and nothing is asked of
//! it. In a model that has one, every action says who does it.

use super::classification::{fault_at, ClassifiedStatements};
use super::element_comment::ElementComment;
use super::mark::{Mark, MarkKind};
use super::module_set::{Heading, ModuleSet, StatementId};
use crate::extract::functional_model::element_kind::ElementKind;
use crate::model::{Actor, ModelFault, ModelFaultKind};
use std::collections::BTreeSet;

/// The actor that a word after `@actor` stands for.
fn actor_written(word: &str) -> Option<Actor> {
    Actor::ALL
        .into_iter()
        .find(|actor: &Actor| actor.written() == word)
}

/// The actors that the marks of an action name, each once.
pub(super) fn actors_of(comment: &ElementComment) -> Vec<Actor> {
    let actors: BTreeSet<Actor> = comment
        .marks_of(MarkKind::Actor)
        .filter_map(|mark: &Mark| actor_written(&mark.content))
        .collect();
    actors.into_iter().collect()
}

/// What is wrong with an `@actor` mark that names no actor there is.
pub(super) fn unknown_actor(mark: &Mark) -> Option<String> {
    if mark.kind != MarkKind::Actor || actor_written(&mark.content).is_some() {
        return None;
    }
    Some(format!(
        "{} {} names no actor: {}",
        mark.kind.written(),
        mark.content,
        known_actors()
    ))
}

/// The actions without `@actor` in the models where another action has one.
pub(super) fn actions_without_actor(
    module_set: &ModuleSet,
    classified_statements: &ClassifiedStatements,
) -> Vec<ModelFault> {
    let action_ids: Vec<StatementId> = classified_statements.elements_of(ElementKind::Action);
    let has_actor_mark =
        |id: StatementId| -> bool { module_set.heading(id).comment.has_mark(MarkKind::Actor) };
    let models_with_actors: BTreeSet<usize> = action_ids
        .iter()
        .filter(|id: &&StatementId| has_actor_mark(**id))
        .flat_map(|id: &StatementId| classified_statements.models_of(module_set, *id))
        .collect();
    action_ids
        .into_iter()
        .filter(|id: &StatementId| !has_actor_mark(*id))
        .filter(|id: &StatementId| {
            !classified_statements
                .models_of(module_set, *id)
                .is_disjoint(&models_with_actors)
        })
        .map(|id: StatementId| {
            let heading: Heading = module_set.heading(id);
            let text: String = format!(
                "{} has no {} saying who does it: {}",
                heading.name,
                MarkKind::Actor.written(),
                known_actors()
            );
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

/// The marks that name an actor, as they are written.
fn known_actors() -> String {
    Actor::ALL
        .map(|actor: Actor| format!("`{} {}`", MarkKind::Actor.written(), actor.written()))
        .join(" or ")
}
