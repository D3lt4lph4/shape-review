//! What an action does to the collection it changes, as far as its route goes: whether it changes one
//! member, removes one, or does anything else. It is read from the formulas, and only these forms are
//! known, `member` and `key` each being a name that a `\E` around binds in the same definition:
//!
//! ```text
//! collection' = (collection \ {member}) \cup {[member EXCEPT ...]}
//! collection' = [collection EXCEPT ![key]...]
//! collection' = collection \ {member}
//! ```

mod change_reader;
mod collection_change;

pub(super) use self::change_reader::ChangeReader;
pub(super) use self::collection_change::CollectionChange;
