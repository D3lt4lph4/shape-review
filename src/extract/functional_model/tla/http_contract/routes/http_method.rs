//! The HTTP methods that the routes of a model have.

/// In the order in which the routes of one address are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HttpMethod {
    /// Reads what is served.
    Get,
    /// Adds to a collection, or changes it in another way.
    Post,
    /// Replaces the one aggregate of a variable.
    Put,
}
