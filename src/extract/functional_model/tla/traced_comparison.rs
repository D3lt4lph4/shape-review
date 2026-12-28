//! A comparison of two values in the body of a definition, with where each side comes from under one
//! way of calling that definition.

use super::module_set::StatementId;
use super::value_origin::{FieldOfInstance, ValueOrigins};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct TracedComparison<'a> {
    pub written_at: ComparisonPlace,
    pub left: ComparedSide<'a>,
    pub right: ComparedSide<'a>,
    /// The state function closest around it: the definition it is written in, or the first caller
    /// that is one.
    pub state_function_id: Option<StatementId>,
    /// The state function furthest out, from which the calls came to it.
    pub outermost_state_function_id: Option<StatementId>,
}

/// Where a comparison is written: the definition, and its sign there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ComparisonPlace {
    pub definition_id: StatementId,
    pub sign_offset: usize,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ComparedSide<'a> {
    pub fields: BTreeSet<FieldOfInstance<'a>>,
    pub is_untraced: bool,
}

impl<'a> ComparedSide<'a> {
    pub fn new(origins: &ValueOrigins<'a>) -> ComparedSide<'a> {
        ComparedSide {
            fields: origins.fields().into_iter().cloned().collect(),
            is_untraced: origins.is_untraced(),
        }
    }

    /// Whether it is neither a field nor something that is not followed: a constant, a number, a
    /// whole part.
    fn is_own_value(&self) -> bool {
        self.fields.is_empty() && !self.is_untraced
    }

    /// Whether nothing is known of where it comes from.
    fn is_lost(&self) -> bool {
        self.fields.is_empty() && self.is_untraced
    }
}

impl TracedComparison<'_> {
    /// Whether both sides are known, be it as values that are of no field.
    pub fn is_followed(&self) -> bool {
        !self.left.is_lost() && !self.right.is_lost()
    }

    /// Whether a side is lost that may be a field to match the other with.
    pub fn may_hide_match(&self) -> bool {
        !self.is_followed() && !self.left.is_own_value() && !self.right.is_own_value()
    }
}
