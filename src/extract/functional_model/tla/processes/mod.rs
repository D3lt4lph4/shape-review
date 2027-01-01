//! Finds the processes of the models: the lives of the members of a kept collection through a status.
//! No mark says them, they are read from the formulas.
//!
//! | In the model | In the process |
//! |---|---|
//! | `status : {"waiting", "repaired"}`, a field of a part | its statuses |
//! | `\E newRepair \in Repair : repairs' = repairs \cup {newRepair}` | the action creates |
//! | `[repair EXCEPT !.status = "repaired"]` put in a variable | the action moves |
//! | `repair.status = "waiting"`, or a set selected so | what the action moves from |
//!
//! A status field that no action moves is no process. What cannot be followed leaves every status
//! possible.

mod derivation;
mod followed_values;
mod status;
mod steps;

pub(super) use self::derivation::ProcessDerivation;
