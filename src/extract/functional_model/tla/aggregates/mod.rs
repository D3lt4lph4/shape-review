//! The aggregates that the variables hold. A variable is one aggregate or a collection of aggregates
//! of one kind; an aggregate is what is loaded and saved as one. Which of the two is read from the
//! shape of the variable: the set that the definition `TypeOk` says its value is in.

mod held_aggregates;
mod no_aggregate;
mod shape;
mod shape_reader;

pub(super) use self::held_aggregates::{held_aggregates, HeldAggregates};
pub(super) use self::no_aggregate::NoAggregate;
