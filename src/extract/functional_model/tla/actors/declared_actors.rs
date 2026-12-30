//! The actors that the module `actors/Actors.tla` declares, for every model of the repository.

use super::actor_declaration::ActorDeclaration;
use crate::extract::functional_model::tla::classification::fault_at;
use crate::extract::functional_model::tla::model_folder::ACTORS_MODULE_PATH;
use crate::extract::functional_model::tla::module::Module;
use crate::extract::functional_model::tla::module_set::ModuleSet;
use crate::model::{Actor, ModelFault, ModelFaultKind, TlaPlace};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeclaredActors {
    /// In the order they are declared, each once.
    pub actors: Vec<Actor>,
    /// Whether the module that declares them exists, even if it declares none.
    pub has_module: bool,
}

impl DeclaredActors {
    /// Reads the declarations of all the modules; those outside the module of the actors declare
    /// nothing, and are reported.
    pub fn new(module_set: &ModuleSet, faults: &mut Vec<ModelFault>) -> DeclaredActors {
        let mut declared_actors: DeclaredActors = DeclaredActors::default();
        for (module_index, module) in module_set.modules().iter().enumerate() {
            let is_module_of_actors: bool = module.path == ACTORS_MODULE_PATH;
            declared_actors.has_module |= is_module_of_actors;
            for declaration in &module.actor_declarations {
                let declared: Result<(), (ModelFaultKind, String)> = if is_module_of_actors {
                    declared_actors.add(module, declaration)
                } else {
                    Err((
                        ModelFaultKind::MisplacedMark,
                        format!(
                            "{} declares an actor, which only {ACTORS_MODULE_PATH} does",
                            declaration.mark.kind.written()
                        ),
                    ))
                };
                if let Err((kind, text)) = declared {
                    let line: usize = declaration.mark.line;
                    faults.push(fault_at(module_set, module_index, line, kind, text));
                }
            }
        }
        declared_actors
    }

    /// Adds the actor of a declaration; the error says what is wrong with the declaration. An actor
    /// without a sentence is added all the same: its name is known.
    fn add(
        &mut self,
        module: &Module,
        declaration: &ActorDeclaration,
    ) -> Result<(), (ModelFaultKind, String)> {
        let Some(name) = declaration.name() else {
            return Err((
                ModelFaultKind::UnknownMark,
                format!(
                    "{} is not followed by the name of an actor, one word of letters, digits and _",
                    declaration.mark.kind.written()
                ),
            ));
        };
        if self.is_declared(name) {
            return Err((
                ModelFaultKind::ActorDeclaredTwice,
                format!("the actor {name} is declared twice; the first one is kept"),
            ));
        }
        let sentence: &str = declaration.sentence();
        self.actors.push(Actor {
            name: name.to_string(),
            kind: declaration.kind,
            sentence: sentence.to_string(),
            place: TlaPlace {
                file: module.path.to_string(),
                line: declaration.mark.line,
            },
        });
        if sentence.is_empty() {
            return Err((
                ModelFaultKind::ActorWithoutSentence,
                format!("the actor {name} is declared without a sentence saying what it is"),
            ));
        }
        Ok(())
    }

    pub fn is_declared(&self, name: &str) -> bool {
        self.actors.iter().any(|actor: &Actor| actor.name == name)
    }

    /// The names there are to choose from, in a sentence.
    pub fn known_names(&self) -> String {
        if self.actors.is_empty() {
            return format!("{ACTORS_MODULE_PATH} declares no actor");
        }
        let names: Vec<&str> = self
            .actors
            .iter()
            .map(|actor: &Actor| actor.name.as_str())
            .collect();
        format!("the declared actors are {}", names.join(", "))
    }
}
