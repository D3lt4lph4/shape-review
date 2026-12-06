//! What the page reads: the graph of every branch not yet merged, with the index that lists
//! them ([`mrs`]), and the following of several repositories ([`sync`]); adding, changing and
//! listing the repositories and platforms followed ([`manage`]), kept in the database
//! ([`state`]); any two commits compared on request ([`compare`]).

pub mod compare;
pub mod manage;
pub mod mrs;
pub mod state;
pub mod sync;
