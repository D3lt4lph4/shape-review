//! The `@served` marks that name nobody, one actor several times or the program. Each mark is looked
//! at alone: two of them on one element may name the same actor.

use crate::extract::functional_model::tla::actors::declared_actors::DeclaredActors;
use crate::extract::functional_model::tla::actors::naming_mark::NamingMark;
use crate::extract::functional_model::tla::classification::fault_at;
use crate::extract::functional_model::tla::mark::MarkKind;
use crate::extract::functional_model::tla::module_set::ModuleSet;
use crate::model::{Actor, ActorKind, ModelFault, ModelFaultKind};

pub fn wrong_readers(
    module_set: &ModuleSet,
    declared_actors: &DeclaredActors,
    naming_marks: &[NamingMark],
) -> Vec<ModelFault> {
    naming_marks
        .iter()
        .filter(|naming_mark: &&NamingMark| naming_mark.mark.kind == MarkKind::Served)
        .flat_map(|served_mark: &NamingMark| {
            wrong_readers_of_mark(module_set, declared_actors, served_mark)
        })
        .collect()
}

fn wrong_readers_of_mark(
    module_set: &ModuleSet,
    declared_actors: &DeclaredActors,
    served_mark: &NamingMark,
) -> Vec<ModelFault> {
    let fault = |kind: ModelFaultKind, text: String| -> ModelFault {
        fault_at(
            module_set,
            served_mark.element_id.module_index,
            served_mark.mark.line,
            kind,
            text,
        )
    };
    let written_mark: &str = served_mark.mark.kind.written();
    let reader_names: Vec<&str> = served_mark.actor_names();
    if reader_names.is_empty() {
        let mut text: String = format!(
            "{} has a {written_mark} that does not say who reads it",
            module_set.heading(served_mark.element_id).name
        );
        if declared_actors.has_module {
            text = format!("{text}: {}", declared_actors.known_names());
        }
        return vec![fault(ModelFaultKind::ServedWithoutReader, text)];
    }
    let mut faults: Vec<ModelFault> = Vec::new();
    for reader_name in reader_names {
        let times_named: usize = served_mark
            .mark
            .content
            .split_whitespace()
            .filter(|name: &&str| *name == reader_name)
            .count();
        if times_named > 1 {
            faults.push(fault(
                ModelFaultKind::ReaderNamedTwice,
                format!("{written_mark} names the actor {reader_name} {times_named} times"),
            ));
        }
        let is_program: bool = declared_actors
            .actors
            .iter()
            .any(|actor: &Actor| actor.name == reader_name && actor.kind == ActorKind::Program);
        if is_program {
            faults.push(fault(
                ModelFaultKind::ProgramAsReader,
                format!("{written_mark} names the program actor {reader_name}: the program reads its own state without a route"),
            ));
        }
    }
    faults
}
