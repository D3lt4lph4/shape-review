//! The passes that complete a graph once its nodes and links are made. Each adds what a reader
//! of the graph needs and the comparison does not give: the project and the module of each class,
//! what each call stack reaches, what to look at first.
//!
//! A pass implements [`GraphPass`]; [`PASSES`] lists them in the order they run, which matters:
//! the modules are made inside projects, and the findings read the modules and the stacks.

use super::findings::Findings;
use super::modules::Modules;
use super::projects::Projects;
use super::stacks::Stacks;
use crate::model::Graph;

/// One step that completes a graph in place.
pub trait GraphPass: Sync {
    /// What the pass fills in, as one word.
    fn name(&self) -> &'static str;

    /// Fills its part of `graph` in.
    fn apply(&self, graph: &mut Graph);
}

/// Every pass, in the order they run.
pub static PASSES: [&dyn GraphPass; 4] = [&Projects, &Modules, &Stacks, &Findings];

/// Runs every pass on `graph`, in order.
pub fn run(graph: &mut Graph) {
    for pass in PASSES {
        pass.apply(graph);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passes_run_in_a_fixed_order() {
        let names: Vec<&str> = PASSES.iter().map(|pass| pass.name()).collect();
        assert_eq!(names, ["projects", "modules", "stacks", "findings"]);
    }
}
