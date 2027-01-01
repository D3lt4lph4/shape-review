//! Some of the statuses of one status field.

use std::collections::BTreeSet;

/// Each by its position in the list the model writes, which is also their order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Statuses(BTreeSet<usize>);

impl Statuses {
    pub fn at(positions: impl IntoIterator<Item = usize>) -> Statuses {
        Statuses(positions.into_iter().collect())
    }

    pub fn positions(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn add(&mut self, others: &Statuses) {
        self.0.extend(&others.0);
    }

    /// Those that are also among the others.
    pub fn common_with(&self, others: &Statuses) -> Statuses {
        Statuses(self.0.intersection(&others.0).copied().collect())
    }

    /// Those that are not among the others.
    pub fn without(&self, others: &Statuses) -> Statuses {
        Statuses(self.0.difference(&others.0).copied().collect())
    }
}
