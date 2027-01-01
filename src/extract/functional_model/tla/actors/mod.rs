//! The actors of the models: their declarations in the module `actors/Actors.tla`, who does each
//! action, and who reads what is served.
//!
//! Models without that module, without any `@actor` and without any `@served` say nothing of their
//! actors, and nothing is asked of them.

mod actor_declaration;
mod actors_of_actions;
mod declared_actors;
mod faults;
mod naming_mark;
mod readers_of_served;

pub(super) use self::actor_declaration::{take_actor_declarations, ActorDeclaration};
pub(super) use self::actors_of_actions::actors_of;
pub(super) use self::declared_actors::DeclaredActors;
pub(super) use self::faults::faults_of_actors;
pub(super) use self::readers_of_served::readers_of;
