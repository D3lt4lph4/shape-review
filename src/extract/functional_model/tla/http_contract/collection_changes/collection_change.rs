//! What one action does to a collection.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CollectionChange {
    ChangesOneMember,
    RemovesOneMember,
    /// It adds a member, touches several at once, or is written in a way that is not followed.
    Other,
}
