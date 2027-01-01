//! How a formula writes one value it looks at: `repair`, `repairs[id]`, `order.repair`.

use crate::extract::functional_model::tla::expression::{Expression, ReplacementStep};

/// Two values written in the same way in one scope are the same value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WrittenMember<'a> {
    pub name: &'a str,
    /// The fields and the keys after the name, as written.
    path: String,
}

impl<'a> WrittenMember<'a> {
    pub fn of_name(name: &'a str) -> WrittenMember<'a> {
        WrittenMember {
            name,
            path: String::new(),
        }
    }

    /// `None` for a value that is not written as a name with fields and keys.
    pub fn of(expression: &Expression<'a>) -> Option<WrittenMember<'a>> {
        match expression {
            Expression::Name(name) => Some(WrittenMember::of_name(name.written)),
            Expression::Field { owner, field_name } => {
                Some(WrittenMember::of(owner)?.with_field(field_name))
            }
            Expression::Lookup {
                function,
                written_keys,
                ..
            } => Some(WrittenMember::of(function)?.with_keys(written_keys)),
            _ => None,
        }
    }

    fn with_field(mut self, field_name: &str) -> WrittenMember<'a> {
        self.path.push('.');
        self.path.push_str(field_name);
        self
    }

    fn with_keys(mut self, written_keys: &str) -> WrittenMember<'a> {
        self.path.push('[');
        self.path.push_str(written_keys);
        self.path.push(']');
        self
    }

    pub fn with_step(self, step: &ReplacementStep) -> WrittenMember<'a> {
        match step {
            ReplacementStep::Field(field_name) => self.with_field(field_name),
            ReplacementStep::Keys { written_keys, .. } => self.with_keys(written_keys),
        }
    }

    /// The same value seen from a call, where `argument` is passed for the name; `None` when a key,
    /// which the definition writes in its own names, is on the way.
    pub fn seen_from_call(&self, argument: &WrittenMember<'a>) -> Option<WrittenMember<'a>> {
        (!self.path.contains('[')).then(|| WrittenMember {
            name: argument.name,
            path: format!("{}{}", argument.path, self.path),
        })
    }
}
