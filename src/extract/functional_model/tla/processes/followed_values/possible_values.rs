//! What a value of a formula may be. A set or a sequence is what its members may be.

use crate::extract::functional_model::tla::module_set::StatementId;
use crate::extract::functional_model::tla::processes::status::Statuses;
use std::collections::{BTreeMap, BTreeSet};

/// Everything a value may be.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct PossibleValues<'a> {
    pub members: BTreeMap<PartMember, StatusesOfMember>,
    /// Records written in place, by what each of their fields may be.
    pub records: BTreeSet<BTreeMap<&'a str, PossibleValues<'a>>>,
    /// What was put somewhere inside it by an `EXCEPT`.
    pub held_inside: BTreeSet<PossibleValues<'a>>,
    /// The texts that are a status of the field.
    pub statuses: Statuses,
    /// Whether it may also be something that is not followed.
    pub is_partly_unfollowed: bool,
}

/// A member of a part, as far as it is told from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PartMember {
    pub part: MemberPart,
    pub standing: Standing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemberPart {
    Told(StatementId),
    /// The member is not followed, and its status is changed: the variable it is put in says whether
    /// it can only be of the part that has the status.
    SaidByVariable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    /// It is in a variable.
    Kept,
    /// It is any member of its part.
    New,
    /// It was in a variable, and its status is changed.
    Moved,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct StatusesOfMember {
    /// Those it may have before the change, for a member that is moved.
    pub before: Statuses,
    pub now: Statuses,
}

impl<'a> PossibleValues<'a> {
    pub fn unfollowed() -> PossibleValues<'a> {
        PossibleValues {
            is_partly_unfollowed: true,
            ..PossibleValues::default()
        }
    }

    pub fn of_record(fields: BTreeMap<&'a str, PossibleValues<'a>>) -> PossibleValues<'a> {
        PossibleValues {
            records: BTreeSet::from([fields]),
            ..PossibleValues::default()
        }
    }

    pub fn of_statuses(statuses: Statuses) -> PossibleValues<'a> {
        PossibleValues {
            statuses,
            ..PossibleValues::default()
        }
    }

    /// The same, and something else that is not followed.
    pub fn and_unfollowed(self) -> PossibleValues<'a> {
        PossibleValues {
            is_partly_unfollowed: true,
            ..self
        }
    }

    pub fn add(&mut self, others: PossibleValues<'a>) {
        for (member, statuses) in others.members {
            self.add_member(member, statuses);
        }
        self.records.extend(others.records);
        self.held_inside.extend(others.held_inside);
        self.statuses.add(&others.statuses);
        self.is_partly_unfollowed |= others.is_partly_unfollowed;
    }

    pub fn add_member(&mut self, member: PartMember, statuses: StatusesOfMember) {
        let known: &mut StatusesOfMember = self.members.entry(member).or_default();
        known.before.add(&statuses.before);
        known.now.add(&statuses.now);
    }

    /// Keeps what was put inside another value, when it is more than a text.
    pub fn hold_inside(&mut self, held: PossibleValues<'a>) {
        let holds_nothing: bool =
            held.members.is_empty() && held.records.is_empty() && held.held_inside.is_empty();
        if !holds_nothing {
            self.held_inside.insert(held);
        }
    }

    /// The statuses it may be, when it can be nothing else.
    pub fn only_statuses(&self) -> Option<Statuses> {
        let may_be_else: bool =
            self.is_partly_unfollowed || !self.members.is_empty() || !self.records.is_empty();
        (!may_be_else && !self.statuses.is_empty()).then(|| self.statuses.clone())
    }
}
