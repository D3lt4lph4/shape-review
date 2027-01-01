//! Works the processes out from the models, once they are read.

use super::status::{status_fields, StatusField};
use super::steps::{ActionSteps, StepsReader};
use crate::extract::functional_model::element_kind::{element_id, ElementKind};
use crate::extract::functional_model::tla::held_parts::HeldParts;
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId};
use crate::extract::functional_model::tla::value_tracer::ReadBodies;
use crate::model::{Process, ProcessStep, ProcessStepKind};

/// What the processes follow from.
pub struct ProcessDerivation<'s, 'a> {
    pub held_parts: HeldParts<'s, 'a>,
}

impl ProcessDerivation<'_, '_> {
    /// The processes of all the models together, in the order of the parts, then of their fields;
    /// `None` when there is no model.
    pub fn processes(&self) -> Option<Vec<Process>> {
        let module_set: &ModuleSet = self.held_parts.module_set;
        let has_model: bool = (0..module_set.modules().len())
            .any(|module_index: usize| module_set.is_model(module_index));
        if !has_model {
            return None;
        }
        let bodies: ReadBodies = ReadBodies::new(module_set);
        let processes: Vec<Process> = status_fields(&self.held_parts)
            .iter()
            .filter_map(|status_field: &StatusField| self.process(status_field, &bodies))
            .collect();
        Some(processes)
    }

    /// The process of a status field; `None` when no action moves it.
    fn process(&self, status_field: &StatusField, bodies: &ReadBodies) -> Option<Process> {
        let mut steps_reader: StepsReader = StepsReader::new(status_field, bodies, self.held_parts);
        let mut steps: Vec<ProcessStep> = Vec::new();
        for action_id in self
            .held_parts
            .classified_statements
            .elements_of(ElementKind::Action)
        {
            let action_steps: ActionSteps = steps_reader.steps_of(action_id);
            steps.extend(self.process_steps(status_field, action_id, &action_steps));
        }
        let is_moved: bool = steps
            .iter()
            .any(|step: &ProcessStep| step.kind == ProcessStepKind::Moves);
        is_moved.then(|| Process {
            part_id: self.element_id(status_field.part_id, ElementKind::Part),
            field_name: status_field.name.to_string(),
            statuses: status_field.written(&status_field.every_status()),
            steps,
        })
    }

    /// The creation, then the move. One that no status is left for cannot happen, and is no step.
    fn process_steps(
        &self,
        status_field: &StatusField,
        action_id: StatementId,
        action_steps: &ActionSteps,
    ) -> Vec<ProcessStep> {
        let ActionSteps {
            created_with,
            moved_from,
            moved_to,
        } = action_steps;
        let step = |kind: ProcessStepKind, from_statuses: Vec<String>, to_statuses: Vec<String>| {
            ProcessStep {
                action_id: self.element_id(action_id, ElementKind::Action),
                kind,
                from_statuses,
                to_statuses,
            }
        };
        let mut steps: Vec<ProcessStep> = Vec::new();
        if !created_with.is_empty() {
            steps.push(step(
                ProcessStepKind::Creates,
                vec![],
                status_field.written(created_with),
            ));
        }
        if !moved_from.is_empty() && !moved_to.is_empty() {
            steps.push(step(
                ProcessStepKind::Moves,
                status_field.written(moved_from),
                status_field.written(moved_to),
            ));
        }
        steps
    }

    /// The id of its node in the graph.
    fn element_id(&self, id: StatementId, kind: ElementKind) -> String {
        let module_set: &ModuleSet = self.held_parts.module_set;
        element_id(
            kind,
            module_set.module_of(id).name,
            module_set.heading(id).name,
        )
    }
}
