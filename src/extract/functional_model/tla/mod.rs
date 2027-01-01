//! The functional model written in TLA+, in the `.tla` files of `model/tla/` and of the folders below
//! it, with the `.cfg` files that TLC runs.
//!
//! The reader works on the text and does not evaluate TLA+. A module directly in `model/tla/` that has
//! variables, its own or those of a module it extends, is a model. The definitions it reaches are
//! actions, state functions, invariants or parts by the way they are written, and marks in the comments
//! (`@code`, `@test`, ...) say what TLA+ cannot. What it cannot classify it reports as a fault, and the
//! rest of the model stays.

mod actions_in_steps;
mod actors;
mod aggregates;
mod body_names;
mod check_reach;
mod classification;
mod configuration;
mod configured_check;
mod cover;
mod element_comment;
mod expression;
mod expression_reader;
mod held_names;
mod held_parts;
mod http_contract;
mod mark;
mod match_between_parts;
mod model_elements;
mod model_folder;
mod module;
mod module_set;
mod named_statements;
mod next_alternatives;
mod processes;
mod record_fields;
mod reference_between_parts;
mod reference_shape;
mod relation_between_parts;
mod run_expectation;
mod set_members;
mod stand_in;
mod stated_conditions;
#[cfg(test)]
mod tests;
mod token;
mod traced_comparison;
mod value_origin;
mod value_tracer;

use self::actions_in_steps::ActionsInSteps;
use self::actors::{faults_of_actors, DeclaredActors};
use self::check_reach::CheckedModel;
use self::classification::{fault_at, ClassifiedStatements};
use self::configuration::Configuration;
use self::configured_check::ConfiguredCheck;
use self::cover::CoveredStatements;
use self::held_parts::HeldParts;
use self::http_contract::HttpContractDerivation;
use self::match_between_parts::{matches_between_parts, MatchesBetweenParts};
use self::model_elements::ModelElements;
use self::model_folder::is_in_model_folder;
use self::module::{read_module, Module, ModuleFault};
use self::module_set::ModuleSet;
use self::named_statements::NamedStatements;
use self::processes::ProcessDerivation;
use self::reference_between_parts::{references_between_parts, ReferenceBetweenParts};
use super::code_reference::CodeAtCommit;
use super::model_links::ModelLinks;
use super::FunctionalModel;
use crate::hosting::git::{self, TreeEntry};
use crate::model::{HttpContract, ModelFault, ModelFaultKind, Node, TlaPlace};
use anyhow::Result;
use std::collections::BTreeMap;
use std::path::Path;

/// A `.tla` or `.cfg` file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TlaFile {
    path: String,
    text: String,
}

/// Reads the TLA+ files among `files`; `None` when there is none.
pub(super) fn read(
    repo: &Path,
    files: &[TreeEntry],
    code: &CodeAtCommit,
) -> Result<Option<FunctionalModel>> {
    let read_files = |extension: &str| -> Result<Vec<TlaFile>> {
        files
            .iter()
            .filter(|file: &&TreeEntry| {
                is_in_model_folder(&file.path) && file.path.ends_with(extension)
            })
            .map(|file: &TreeEntry| {
                Ok(TlaFile {
                    path: file.path.clone(),
                    text: git::read_blob(repo, &file.blob)?,
                })
            })
            .collect()
    };
    let module_files: Vec<TlaFile> = read_files(".tla")?;
    if module_files.is_empty() {
        return Ok(None);
    }
    let configuration_files: Vec<TlaFile> = read_files(".cfg")?;
    functional_model(&module_files, &configuration_files, code).map(Some)
}

fn functional_model(
    module_files: &[TlaFile],
    configuration_files: &[TlaFile],
    code: &CodeAtCommit,
) -> Result<FunctionalModel> {
    let mut faults: Vec<ModelFault> = Vec::new();
    let module_set: ModuleSet = ModuleSet::new(read_modules(module_files, &mut faults));
    let named_statements: NamedStatements = NamedStatements::new(&module_set);
    let checks: Vec<ConfiguredCheck> = configuration_files
        .iter()
        .map(|file: &TlaFile| Configuration::read(&file.path, &file.text))
        .filter_map(|configuration: Configuration| {
            ConfiguredCheck::new(&module_set, &configuration, &mut faults)
        })
        .collect();
    let classified_statements: ClassifiedStatements =
        ClassifiedStatements::new(&module_set, &named_statements, &checks, &mut faults);
    faults.extend(names_defined_twice(&module_set));
    let declared_actors: DeclaredActors = DeclaredActors::new(&module_set, &mut faults);
    faults.extend(faults_of_actors(
        &module_set,
        &classified_statements,
        &declared_actors,
    ));
    let actions_in_steps: ActionsInSteps =
        ActionsInSteps::new(&module_set, &classified_statements, &mut faults);
    let held_parts: HeldParts = HeldParts {
        module_set: &module_set,
        named_statements: &named_statements,
        classified_statements: &classified_statements,
    };
    let covered_statements: CoveredStatements = CoveredStatements::new(
        CheckedModel {
            module_set: &module_set,
            named_statements: &named_statements,
            classified_statements: &classified_statements,
            held_parts,
        },
        &checks,
    );
    let references: Vec<ReferenceBetweenParts> = references_between_parts(&held_parts, &mut faults);
    let matches: MatchesBetweenParts = matches_between_parts(&held_parts, &references);
    let model_elements: ModelElements = ModelElements {
        module_set: &module_set,
        named_statements: &named_statements,
        classified_statements: &classified_statements,
        covered_statements: &covered_statements,
        declared_actors: &declared_actors,
        actions_in_steps: &actions_in_steps,
        checks: &checks,
        held_parts,
        references: &references,
        matches: &matches,
        code,
    };
    let nodes: Vec<Node> = model_elements.nodes()?;
    let mut links: ModelLinks = model_elements.links();
    links.add_links_to_code(&nodes);
    faults.extend(model_elements.missing_code_of_unshown()?);
    faults.sort_by(|one: &ModelFault, other: &ModelFault| {
        (&one.place.file, one.place.line).cmp(&(&other.place.file, other.place.line))
    });
    let http_contract: Option<HttpContract> = HttpContractDerivation {
        module_set: &module_set,
        named_statements: &named_statements,
        classified_statements: &classified_statements,
        declared_actors: &declared_actors,
        model_faults: &faults,
    }
    .http_contract();
    Ok(FunctionalModel {
        nodes,
        links: links.into_links(),
        faults,
        matches: model_elements.part_matches(),
        unfollowed_comparisons: model_elements.unfollowed_comparisons(),
        actors: declared_actors.actors,
        http_contract,
        processes: ProcessDerivation { held_parts }.processes(),
    })
}

/// The modules of the files. A file without a module is reported, and so is a second module of the
/// same name.
fn read_modules<'a>(module_files: &'a [TlaFile], faults: &mut Vec<ModelFault>) -> Vec<Module<'a>> {
    let mut modules: Vec<Module> = Vec::new();
    for file in module_files {
        let mut report = |fault: ModuleFault| {
            faults.push(ModelFault {
                kind: fault.kind,
                text: fault.text,
                place: TlaPlace {
                    file: file.path.clone(),
                    line: fault.line,
                },
            });
        };
        match read_module(&file.path, &file.text) {
            Err(fault) => report(fault),
            Ok(module)
                if modules
                    .iter()
                    .any(|other: &Module| other.name == module.name) =>
            {
                report(ModuleFault {
                    kind: ModelFaultKind::UnreadText,
                    line: module.line,
                    text: format!(
                        "another file holds a module {}: this one is not read",
                        module.name
                    ),
                })
            }
            Ok(mut module) => {
                std::mem::take(&mut module.faults)
                    .into_iter()
                    .for_each(report);
                modules.push(module);
            }
        }
    }
    modules
}

/// The definitions of one name in two modules of one model.
fn names_defined_twice(module_set: &ModuleSet) -> Vec<ModelFault> {
    let mut faults: Vec<ModelFault> = Vec::new();
    let models: Vec<usize> = (0..module_set.modules().len())
        .filter(|module_index: &usize| module_set.is_model(*module_index))
        .collect();
    for model_index in models {
        let mut module_by_name: BTreeMap<&str, &str> = BTreeMap::new();
        for module_index in module_set.visible_from(model_index) {
            let module: &Module = &module_set.modules()[*module_index];
            for definition in &module.definitions {
                let Some(other_module) = module_by_name.insert(definition.name, module.name) else {
                    continue;
                };
                let text: String = format!(
                    "{} is defined in {} and in {other_module}, which the model {} holds both",
                    definition.name,
                    module.name,
                    module_set.modules()[model_index].name
                );
                faults.push(fault_at(
                    module_set,
                    *module_index,
                    definition.line,
                    ModelFaultKind::NameDefinedTwice,
                    text,
                ));
            }
        }
    }
    faults
}
