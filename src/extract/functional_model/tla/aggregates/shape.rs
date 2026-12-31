//! What a value is made of, as far as it takes to tell the aggregates a variable holds.

use super::no_aggregate::NoAggregate;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape<'a> {
    /// A text, a number, a member of a list of words: nothing that has fields.
    PlainValue,
    /// What a part is.
    RecordOfFields(Vec<ShapeOfField<'a>>),
    /// A set, a sequence or a function, with the shape of its members.
    Collection(Box<Shape<'a>>),
    /// One of several shapes that are not all plain.
    OneOfSeveralKinds,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeOfField<'a> {
    pub name: &'a str,
    pub shape: Shape<'a>,
}

impl Shape<'_> {
    fn is_collection_of_parts(&self) -> bool {
        matches!(self, Shape::Collection(member) if **member != Shape::PlainValue)
    }

    /// Why no aggregate can be told from the shape of a variable; `None` when one can.
    pub fn why_no_aggregate(&self) -> Option<NoAggregate> {
        let aggregate: &Shape = match self {
            Shape::Collection(member) => member,
            shape => shape,
        };
        match aggregate {
            Shape::OneOfSeveralKinds => Some(NoAggregate::SeveralKinds),
            Shape::Collection(_) if aggregate.is_collection_of_parts() => {
                Some(NoAggregate::CollectionOfCollections)
            }
            Shape::RecordOfFields(fields)
                if fields.len() > 1
                    && fields
                        .iter()
                        .all(|field: &ShapeOfField| field.shape.is_collection_of_parts()) =>
            {
                Some(NoAggregate::CollectionsSideBySide {
                    field_names: fields
                        .iter()
                        .map(|field: &ShapeOfField| field.name.to_string())
                        .collect(),
                })
            }
            _ => None,
        }
    }
}
