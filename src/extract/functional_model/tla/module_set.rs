//! All the modules of a repository: which of them are models, and what a name of one module stands
//! for.

use super::element_comment::{AssumptionComment, ElementComment};
use super::model_folder::{is_directly_in_model_folder, is_in_runs_folder, is_in_steps_folder};
use super::module::{Declaration, Definition, Module};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum StatementKind {
    Variable,
    Constant,
    Definition,
}

/// Where a variable, a constant or a definition is: its module, and its position in the list of its
/// kind there. The order is that of the modules, then of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct StatementId {
    pub module_index: usize,
    pub kind: StatementKind,
    pub position: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ModuleSet<'a> {
    modules: Vec<Module<'a>>,
    /// For each module, itself, then those it extends, directly or through another.
    visible_indexes: Vec<Vec<usize>>,
}

impl<'a> ModuleSet<'a> {
    pub fn new(modules: Vec<Module<'a>>) -> ModuleSet<'a> {
        let visible_indexes: Vec<Vec<usize>> = (0..modules.len())
            .map(|module_index: usize| visible_from(&modules, module_index))
            .collect();
        ModuleSet {
            modules,
            visible_indexes,
        }
    }

    pub fn modules(&self) -> &[Module<'a>] {
        &self.modules
    }

    pub fn module_of(&self, id: StatementId) -> &Module<'a> {
        &self.modules[id.module_index]
    }

    /// A module directly in the folder of the models is one when it has variables, declared in it or
    /// in a module it extends, directly or through another.
    pub fn is_model(&self, module_index: usize) -> bool {
        is_directly_in_model_folder(self.modules[module_index].path)
            && self
                .visible_from(module_index)
                .iter()
                .any(|visible_index: &usize| {
                    !self.is_beside_models(*visible_index)
                        && !self.modules[*visible_index].variables.is_empty()
                })
    }

    /// Whether the module is there only for TLC to start on, and so is in no model.
    pub fn is_of_runs(&self, module_index: usize) -> bool {
        is_in_runs_folder(self.modules[module_index].path)
    }

    /// Whether the module writes an action in steps, and so is in no model: its variables are those of
    /// the callers it tries.
    pub fn is_of_steps(&self, module_index: usize) -> bool {
        is_in_steps_folder(self.modules[module_index].path)
    }

    fn is_beside_models(&self, module_index: usize) -> bool {
        self.is_of_runs(module_index) || self.is_of_steps(module_index)
    }

    pub fn visible_from(&self, module_index: usize) -> &[usize] {
        &self.visible_indexes[module_index]
    }

    /// The models that what stands in a module belongs to: the module itself when it is a model, else
    /// every model that extends it. Nothing of the runs or of the steps is in a model.
    pub fn models_of(&self, module_index: usize) -> BTreeSet<usize> {
        if self.is_beside_models(module_index) {
            return BTreeSet::new();
        }
        if self.is_model(module_index) {
            return BTreeSet::from([module_index]);
        }
        (0..self.modules.len())
            .filter(|other_index: &usize| {
                self.is_model(*other_index)
                    && self.visible_from(*other_index).contains(&module_index)
            })
            .collect()
    }

    pub fn statements_of(&self, module_index: usize) -> Vec<StatementId> {
        let module: &Module = &self.modules[module_index];
        [
            (StatementKind::Variable, module.variables.len()),
            (StatementKind::Constant, module.constants.len()),
            (StatementKind::Definition, module.definitions.len()),
        ]
        .into_iter()
        .flat_map(|(kind, count): (StatementKind, usize)| {
            (0..count).map(move |position: usize| StatementId {
                module_index,
                kind,
                position,
            })
        })
        .collect()
    }

    pub fn statements(&self) -> Vec<StatementId> {
        (0..self.modules.len())
            .flat_map(|module_index: usize| self.statements_of(module_index))
            .collect()
    }

    pub fn definition(&self, id: StatementId) -> Option<&Definition<'a>> {
        match id.kind {
            StatementKind::Definition => self.module_of(id).definitions.get(id.position),
            StatementKind::Variable | StatementKind::Constant => None,
        }
    }

    fn declaration(&self, id: StatementId) -> Option<&Declaration<'a>> {
        match id.kind {
            StatementKind::Variable => self.module_of(id).variables.get(id.position),
            StatementKind::Constant => self.module_of(id).constants.get(id.position),
            StatementKind::Definition => None,
        }
    }

    /// The name of a statement, its line, how many parameters it takes and its comment.
    pub fn heading(&self, id: StatementId) -> Heading<'_, 'a> {
        match (self.declaration(id), self.definition(id)) {
            (Some(declaration), _) => Heading {
                name: declaration.name,
                line: declaration.line,
                parameter_count: declaration.parameter_count,
                comment: &declaration.comment,
            },
            (None, Some(definition)) => Heading {
                name: definition.name,
                line: definition.line,
                parameter_count: definition.parameter_names.len(),
                comment: &definition.comment,
            },
            (None, None) => unreachable!("an id is only made for a statement that exists"),
        }
    }

    /// What a name stands for in a module.
    pub fn find(&self, module_index: usize, name: &str) -> Option<StatementId> {
        self.visible_from(module_index)
            .iter()
            .flat_map(|visible_index: &usize| self.statements_of(*visible_index))
            .find(|id: &StatementId| self.heading(*id).name == name)
    }

    /// What a name stands for in a `.cfg` that is a run of a module. TLC starts on a module of the
    /// runs that extends it, so what those modules define can be named too.
    pub fn find_from_configuration(&self, module_index: usize, name: &str) -> Option<StatementId> {
        self.find(module_index, name).or_else(|| {
            (0..self.modules.len())
                .filter(|run_index: &usize| {
                    self.is_of_runs(*run_index)
                        && self.visible_from(*run_index).contains(&module_index)
                })
                .find_map(|run_index: usize| self.find(run_index, name))
        })
    }

    /// The assumption that has a name, seen from a module.
    pub fn find_assumption(
        &self,
        module_index: usize,
        name: &str,
    ) -> Option<PlacedAssumption<'_, 'a>> {
        self.visible_from(module_index)
            .iter()
            .map(|visible_index: &usize| &self.modules[*visible_index])
            .flat_map(|module: &Module| {
                module
                    .assumptions
                    .iter()
                    .map(move |assumption: &AssumptionComment| PlacedAssumption {
                        module,
                        assumption,
                    })
            })
            .find(|placed: &PlacedAssumption| placed.assumption.name() == Some(name))
    }

    /// What a name in a mark stands for: a mark of a shared module may also name what the models that
    /// extend the module hold.
    pub fn find_from_mark(&self, module_index: usize, name: &str) -> Option<StatementId> {
        self.find(module_index, name).or_else(|| {
            self.models_of(module_index)
                .into_iter()
                .find_map(|model_index: usize| self.find(model_index, name))
        })
    }
}

/// An assumption, with the module it stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PlacedAssumption<'s, 'a> {
    pub module: &'s Module<'a>,
    pub assumption: &'s AssumptionComment,
}

/// What a variable, a constant and a definition all have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Heading<'s, 'a> {
    pub name: &'a str,
    pub line: usize,
    pub parameter_count: usize,
    pub comment: &'s ElementComment,
}

fn visible_from(modules: &[Module], module_index: usize) -> Vec<usize> {
    let mut visible_indexes: Vec<usize> = vec![module_index];
    let mut position: usize = 0;
    while position < visible_indexes.len() {
        for extended_module in &modules[visible_indexes[position]].extended_modules {
            // A module that is not in the repository is one of those TLA+ comes with.
            let extended_index: Option<usize> = modules
                .iter()
                .position(|module: &Module| module.name == *extended_module);
            if let Some(extended_index) =
                extended_index.filter(|index: &usize| !visible_indexes.contains(index))
            {
                visible_indexes.push(extended_index);
            }
        }
        position += 1;
    }
    visible_indexes
}
