//! What each statement names, directly and through what it names: the variables it reads, those it
//! changes, the definitions it is made from.

use super::body_names::{body_names, BodyNames};
use super::mark::{Mark, MarkKind};
use super::module_set::{ModuleSet, StatementId, StatementKind};
use std::collections::{BTreeMap, BTreeSet};

/// What one statement names itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct DirectlyNamed {
    read: Vec<StatementId>,
    primed: Vec<StatementId>,
    unchanged: Vec<StatementId>,
    describes_step: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NamedStatements {
    directly_named_by: BTreeMap<StatementId, DirectlyNamed>,
}

impl NamedStatements {
    pub fn new(module_set: &ModuleSet) -> NamedStatements {
        let directly_named_by: BTreeMap<StatementId, DirectlyNamed> = module_set
            .statements()
            .into_iter()
            .map(|id: StatementId| (id, directly_named(module_set, id)))
            .collect();
        NamedStatements { directly_named_by }
    }

    /// What the statement names itself, unprimed; not itself, though it may be recursive.
    pub fn directly_read(&self, id: StatementId) -> Vec<StatementId> {
        self.directly_named_by[&id]
            .read
            .iter()
            .copied()
            .filter(|named_id: &StatementId| *named_id != id)
            .collect()
    }

    /// What the statement names itself, primed or not.
    pub fn directly_named_ids(&self, id: StatementId) -> impl Iterator<Item = StatementId> + '_ {
        let named: &DirectlyNamed = &self.directly_named_by[&id];
        named.read.iter().chain(&named.primed).copied()
    }

    /// The statement and everything it names, directly or through what it names.
    pub fn reached_from(&self, id: StatementId) -> BTreeSet<StatementId> {
        let mut reached: BTreeSet<StatementId> = BTreeSet::from([id]);
        let mut waiting: Vec<StatementId> = vec![id];
        while let Some(waiting_id) = waiting.pop() {
            for named_id in self.directly_named_ids(waiting_id) {
                if reached.insert(named_id) {
                    waiting.push(named_id);
                }
            }
        }
        reached
    }

    /// The variables whose present value the statement reads.
    pub fn variables_read(&self, id: StatementId) -> BTreeSet<StatementId> {
        self.reached_unprimed(id)
            .into_iter()
            .filter(|reached_id: &StatementId| reached_id.kind == StatementKind::Variable)
            .collect()
    }

    /// The variables the statement gives a next value to.
    pub fn variables_changed(&self, id: StatementId) -> BTreeSet<StatementId> {
        self.reached_unprimed(id)
            .into_iter()
            .flat_map(|reached_id: StatementId| self.variables_changed_directly(reached_id))
            .collect()
    }

    /// The variables under a prime. A primed definition gives a next value to the variables it reads,
    /// but for those that an `UNCHANGED` beside it keeps.
    fn variables_changed_directly(&self, id: StatementId) -> BTreeSet<StatementId> {
        let named: &DirectlyNamed = &self.directly_named_by[&id];
        let kept: BTreeSet<StatementId> = named
            .unchanged
            .iter()
            .flat_map(|unchanged_id: &StatementId| self.variables_read(*unchanged_id))
            .collect();
        let (primed_variables, primed_definitions): (Vec<StatementId>, Vec<StatementId>) = named
            .primed
            .iter()
            .partition(|primed_id: &&StatementId| primed_id.kind == StatementKind::Variable);
        let read_by_definitions: BTreeSet<StatementId> = primed_definitions
            .into_iter()
            .flat_map(|definition_id: StatementId| self.variables_read(definition_id))
            .collect();
        primed_variables
            .into_iter()
            .chain(read_by_definitions.difference(&kept).copied())
            .collect()
    }

    /// Whether the statement speaks of the next state.
    pub fn describes_step(&self, id: StatementId) -> bool {
        self.reached_unprimed(id)
            .into_iter()
            .any(|reached_id: StatementId| self.directly_named_by[&reached_id].describes_step)
    }

    fn reached_unprimed(&self, id: StatementId) -> BTreeSet<StatementId> {
        let mut reached: BTreeSet<StatementId> = BTreeSet::from([id]);
        let mut waiting: Vec<StatementId> = vec![id];
        while let Some(waiting_id) = waiting.pop() {
            for named_id in &self.directly_named_by[&waiting_id].read {
                if reached.insert(*named_id) {
                    waiting.push(*named_id);
                }
            }
        }
        reached
    }
}

fn directly_named(module_set: &ModuleSet, id: StatementId) -> DirectlyNamed {
    match module_set.definition(id) {
        Some(definition) => {
            let names: BodyNames = body_names(&definition.body);
            let found = |names: Vec<&str>| -> Vec<StatementId> {
                names
                    .into_iter()
                    .filter_map(|name: &str| module_set.find(id.module_index, name))
                    .collect()
            };
            DirectlyNamed {
                read: found(names.read),
                primed: found(names.primed),
                unchanged: found(names.unchanged),
                describes_step: names.describes_step,
            }
        }
        // A declaration has no body: its marks say what it names.
        None => {
            let marked = |kind: MarkKind| -> Vec<StatementId> {
                module_set
                    .heading(id)
                    .comment
                    .marks_of(kind)
                    .flat_map(|mark: &Mark| mark.names())
                    .filter_map(|name: &str| module_set.find_from_mark(id.module_index, name))
                    .collect()
            };
            let changed: Vec<StatementId> = marked(MarkKind::Changes);
            DirectlyNamed {
                read: [marked(MarkKind::Reads), marked(MarkKind::BuiltFrom)].concat(),
                describes_step: !changed.is_empty(),
                primed: changed,
                unchanged: vec![],
            }
        }
    }
}
