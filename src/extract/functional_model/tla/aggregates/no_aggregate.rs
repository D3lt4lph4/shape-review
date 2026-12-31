//! Why a variable is neither one aggregate nor a collection of aggregates of one kind.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoAggregate {
    /// `TypeOk` says nothing of the variable.
    NoShape,
    /// A union of several parts, or of a part and plain values.
    SeveralKinds,
    CollectionOfCollections,
    /// A record of two fields or more, each a collection of parts.
    CollectionsSideBySide {
        field_names: Vec<String>,
    },
}

/// What is wrong with the variable, in a sentence that starts with its name.
impl fmt::Display for NoAggregate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoAggregate::NoShape => write!(formatter, "is given no shape by TypeOk"),
            NoAggregate::SeveralKinds => write!(formatter, "holds things of several kinds"),
            NoAggregate::CollectionOfCollections => {
                write!(formatter, "is a collection of collections")
            }
            NoAggregate::CollectionsSideBySide { field_names } => write!(
                formatter,
                "is several collections side by side ({}): each is to be a variable",
                field_names.join(", ")
            ),
        }
    }
}
