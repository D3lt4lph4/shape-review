//! The actors of the models: their declarations in the module `actors/Actors.tla`, and who does each
//! action.
//!
//! Models without that module and without any `@actor` say nothing of who does their actions, and
//! nothing is asked of them.

mod actor_declaration;
mod actors_of_actions;
mod declared_actors;

pub(super) use self::actor_declaration::{take_actor_declarations, ActorDeclaration};
pub(super) use self::actors_of_actions::{actors_of, faults_of_actors};
pub(super) use self::declared_actors::DeclaredActors;
