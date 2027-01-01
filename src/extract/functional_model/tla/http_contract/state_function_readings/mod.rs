//! What a served state function gives a reader, as far as its route goes: a selection of one variable,
//! one record per member of a collection, or something of its own. It is read from the way its body is
//! written, and only these forms are known:
//!
//! ```text
//! {member \in members : condition}                 CHOOSE member \in members : condition
//! IF condition THEN selection ELSE None            IF condition THEN variable ELSE None
//! {[field |-> value, ...] : member \in collection}
//! ```
//!
//! where `members` is a collection or itself a selection of some members of one. The name of a
//! definition without parameters that is itself a selection is one too, and `None` may be in either
//! branch.

mod record_per_member;
mod selection_reader;
mod state_function_reading;

pub(super) use self::state_function_reading::{reading_of_state_function, StateFunctionReading};
