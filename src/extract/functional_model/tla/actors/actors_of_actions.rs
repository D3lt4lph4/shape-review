//! Who does each action: the `@actor` marks above it, one for each actor, each with the name of a
//! declared actor.

use super::declared_actors::DeclaredActors;
use crate::extract::functional_model::element_kind::ElementKind;
use crate::extract::functional_model::tla::classification::{fault_at, ClassifiedStatements};
use crate::extract::functional_model::tla::element_comment::ElementComment;
use crate::extract::functional_model::tla::mark::{Mark, MarkKind};
use crate::extract::functional_model::tla::model_folder::ACTORS_MODULE_PATH;
use crate::extract::functional_model::tla::module_set::{Heading, ModuleSet, StatementId};
use crate::model::{Actor, ModelFault, ModelFaultKind};
use std::collections::BTreeSet;

/// The names of the declared actors that the marks of an action name, each once, in the order they
/// are declared.
pub fn actors_of(comment: &ElementComment, declared_actors: &DeclaredActors) -> Vec<String> {
    declared_actors
        .actors
        .iter()
        .filter(|actor: &&Actor| names_actor(comment, actor))
        .map(|actor: &Actor| actor.name.clone())
        .collect()
}

fn names_actor(comment: &ElementComment, actor: &Actor) -> bool {
    comment
        .marks_of(MarkKind::Actor)
        .any(|mark: &Mark| mark.content == actor.name)
}

/// What does not agree between the actions and the declared actors.
pub fn faults_of_actors(
    module_set: &ModuleSet,
    classified_statements: &ClassifiedStatements,
    declared_actors: &DeclaredActors,
) -> Vec<ModelFault> {
    let actions: Actions = Actions {
        module_set,
        classified_statements,
        declared_actors,
        action_ids: classified_statements.elements_of(ElementKind::Action),
    };
    let mut faults: Vec<ModelFault> = actions.without_actor();
    if declared_actors.has_module {
        faults.extend(actions.undeclared_actors());
        faults.extend(actions.actors_without_action());
    } else {
        faults.extend(actions.missing_module_of_actors());
    }
    faults
}

/// The actions of all the models, beside the actors that may do them.
struct Actions<'s, 'a> {
    module_set: &'s ModuleSet<'a>,
    classified_statements: &'s ClassifiedStatements,
    declared_actors: &'s DeclaredActors,
    action_ids: Vec<StatementId>,
}

impl Actions<'_, '_> {
    fn comment(&self, id: StatementId) -> &ElementComment {
        self.module_set.heading(id).comment
    }

    fn has_actor_mark(&self, id: StatementId) -> bool {
        self.comment(id).has_mark(MarkKind::Actor)
    }

    /// The actions that have no `@actor`, where actors are declared or another action of the model
    /// has one.
    fn without_actor(&self) -> Vec<ModelFault> {
        let models_with_actor_mark: BTreeSet<usize> = self
            .action_ids
            .iter()
            .filter(|id: &&StatementId| self.has_actor_mark(**id))
            .flat_map(|id: &StatementId| self.classified_statements.models_of(self.module_set, *id))
            .collect();
        let is_asked_for_actor = |id: StatementId| -> bool {
            !self.declared_actors.actors.is_empty()
                || !self
                    .classified_statements
                    .models_of(self.module_set, id)
                    .is_disjoint(&models_with_actor_mark)
        };
        self.action_ids
            .iter()
            .copied()
            .filter(|id: &StatementId| !self.has_actor_mark(*id) && is_asked_for_actor(*id))
            .map(|id: StatementId| {
                let heading: Heading = self.module_set.heading(id);
                let mut text: String = format!(
                    "{} has no {} saying who does it",
                    heading.name,
                    MarkKind::Actor.written()
                );
                if self.declared_actors.has_module {
                    text = format!("{text}: {}", self.declared_actors.known_names());
                }
                fault_at(
                    self.module_set,
                    id.module_index,
                    heading.line,
                    ModelFaultKind::ActionWithoutActor,
                    text,
                )
            })
            .collect()
    }

    /// The marks that name an actor that is not declared.
    fn undeclared_actors(&self) -> Vec<ModelFault> {
        let mut faults: Vec<ModelFault> = Vec::new();
        for id in &self.action_ids {
            for mark in self.comment(*id).marks_of(MarkKind::Actor) {
                if self.declared_actors.is_declared(&mark.content) {
                    continue;
                }
                let written: String = format!("{} {}", mark.kind.written(), mark.content);
                let text: String = format!(
                    "{} names no declared actor: {}",
                    written.trim_end(),
                    self.declared_actors.known_names()
                );
                faults.push(fault_at(
                    self.module_set,
                    id.module_index,
                    mark.line,
                    ModelFaultKind::UndeclaredActor,
                    text,
                ));
            }
        }
        faults
    }

    fn actors_without_action(&self) -> Vec<ModelFault> {
        self.declared_actors
            .actors
            .iter()
            .filter(|actor: &&Actor| {
                !self
                    .action_ids
                    .iter()
                    .any(|id: &StatementId| names_actor(self.comment(*id), actor))
            })
            .map(|actor: &Actor| ModelFault {
                kind: ModelFaultKind::ActorWithoutAction,
                text: format!("the actor {} does no action", actor.name),
                place: actor.place.clone(),
            })
            .collect()
    }

    /// One fault for all the marks, where the first of them is: what is missing is one module.
    fn missing_module_of_actors(&self) -> Option<ModelFault> {
        let (id, mark): (StatementId, &Mark) =
            self.action_ids.iter().find_map(|id: &StatementId| {
                let mark: &Mark = self.comment(*id).marks_of(MarkKind::Actor).next()?;
                Some((*id, mark))
            })?;
        let text: String = format!(
            "{} names an actor, and there is no module {ACTORS_MODULE_PATH} to declare it",
            mark.kind.written()
        );
        Some(fault_at(
            self.module_set,
            id.module_index,
            mark.line,
            ModelFaultKind::NoActorsModule,
            text,
        ))
    }
}
