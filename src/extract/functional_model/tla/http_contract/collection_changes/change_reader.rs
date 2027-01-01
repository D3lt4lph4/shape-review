//! Reads what an action does to one collection: it goes through its body, and through the definitions
//! it names, to each next value that the collection is given.

use super::collection_change::CollectionChange;
use crate::extract::functional_model::tla::body_names::body_names;
use crate::extract::functional_model::tla::expression::{
    Bound, Expression, LocalDefinition, Quantifier, Replacement, ReplacementStep,
};
use crate::extract::functional_model::tla::module::Definition;
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId};
use crate::extract::functional_model::tla::named_statements::NamedStatements;
use crate::extract::functional_model::tla::value_tracer::ReadBodies;
use std::collections::BTreeSet;

const WITHOUT: &str = "\\";
const UNION_OPERATORS: [&str; 2] = ["\\cup", "\\union"];

/// The names that a `\E` binds around a formula, in the definition it stands in.
type ChosenNames<'a> = BTreeSet<&'a str>;

pub struct ChangeReader<'s, 'a> {
    pub module_set: &'s ModuleSet<'a>,
    pub named_statements: &'s NamedStatements,
    pub bodies: &'s ReadBodies<'a>,
    pub collection_id: StatementId,
}

impl<'a> ChangeReader<'_, 'a> {
    /// What the action does to the collection. One that does different things in different cases, or
    /// that speaks of the next value in another way, does none of them alone.
    pub fn change_by(&self, action_id: StatementId) -> CollectionChange {
        let changes: BTreeSet<CollectionChange> = self
            .named_statements
            .reached_from(action_id)
            .into_iter()
            .flat_map(|id: StatementId| self.changes_in_definition(id))
            .collect();
        match changes.first() {
            Some(only_change) if changes.len() == 1 => *only_change,
            _ => CollectionChange::Other,
        }
    }

    /// One change for each place where the definition primes the collection. What `\E` binds where it
    /// is named is not followed into it.
    fn changes_in_definition(&self, id: StatementId) -> Vec<CollectionChange> {
        let collection_name: &str = self.module_set.heading(self.collection_id).name;
        let speaks_of_collection: bool =
            self.module_set.find(id.module_index, collection_name) == Some(self.collection_id);
        let primed_count: usize = self
            .module_set
            .definition(id)
            .filter(|_: &&Definition| speaks_of_collection)
            .map_or(0, |definition: &Definition| {
                body_names(&definition.body)
                    .primed
                    .iter()
                    .filter(|name: &&&str| **name == collection_name)
                    .count()
            });
        let mut changes: Vec<CollectionChange> = Vec::new();
        if let Some(body) = self
            .bodies
            .of(id)
            .filter(|_: &&Expression| primed_count > 0)
        {
            self.add_changes(id.module_index, body, &ChosenNames::new(), &mut changes);
        }
        if changes.len() != primed_count {
            changes.push(CollectionChange::Other);
        }
        changes
    }

    /// Adds what each `collection' = value` of a formula does.
    fn add_changes(
        &self,
        module_index: usize,
        formula: &Expression<'a>,
        chosen_names: &ChosenNames<'a>,
        changes: &mut Vec<CollectionChange>,
    ) {
        match formula {
            Expression::Operation { operands, .. } => {
                for operand in operands {
                    self.add_changes(module_index, operand, chosen_names, changes);
                }
            }
            Expression::Condition {
                quantifier,
                bounds,
                condition,
            } => {
                let inside: ChosenNames = with_bounds(*quantifier, bounds, chosen_names);
                self.add_changes(module_index, condition, &inside, changes);
            }
            Expression::WithDefinitions { definitions, value } => {
                for definition in definitions {
                    let inside: ChosenNames = inside_local_definition(definition, chosen_names);
                    self.add_changes(module_index, &definition.value, &inside, changes);
                }
                self.add_changes(module_index, value, chosen_names, changes);
            }
            Expression::Alternatives { values, .. } => {
                for value in values {
                    self.add_changes(module_index, value, chosen_names, changes);
                }
            }
            Expression::Comparison { left, sign, right } => {
                let gives_next_value: bool = matches!(
                    &**left,
                    Expression::Primed(changed) if self.is_collection(module_index, changed)
                );
                if gives_next_value {
                    let change: CollectionChange = if sign.is("=") {
                        self.change_to(module_index, right, chosen_names)
                    } else {
                        CollectionChange::Other
                    };
                    changes.push(change);
                }
            }
            _ => {}
        }
    }

    /// What is done to the collection when it becomes this value.
    fn change_to(
        &self,
        module_index: usize,
        next_value: &Expression<'a>,
        chosen_names: &ChosenNames<'a>,
    ) -> CollectionChange {
        let is_chosen = |name: &str| -> bool { chosen_names.contains(name) };
        if self
            .member_left_out(module_index, next_value)
            .is_some_and(is_chosen)
        {
            CollectionChange::RemovesOneMember
        } else if self
            .member_put_back(module_index, next_value)
            .or_else(|| self.only_replaced_key(module_index, next_value))
            .is_some_and(is_chosen)
        {
            CollectionChange::ChangesOneMember
        } else {
            CollectionChange::Other
        }
    }

    /// The `member` of `collection \ {member}`.
    fn member_left_out(&self, module_index: usize, value: &Expression<'a>) -> Option<&'a str> {
        let Expression::Operation { operator, operands } = value else {
            return None;
        };
        let [whole, Expression::Enumeration(left_out)] = &operands[..] else {
            return None;
        };
        let [Expression::Name(member)] = &left_out[..] else {
            return None;
        };
        (operator.is(WITHOUT) && self.is_collection(module_index, whole)).then_some(member.written)
    }

    /// The `member` of `(collection \ {member}) \cup {[member EXCEPT ...]}`.
    fn member_put_back(&self, module_index: usize, value: &Expression<'a>) -> Option<&'a str> {
        let Expression::Operation { operator, operands } = value else {
            return None;
        };
        let [others, Expression::Enumeration(put_back)] = &operands[..] else {
            return None;
        };
        let [Expression::WithReplacements { changed, .. }] = &put_back[..] else {
            return None;
        };
        self.member_left_out(module_index, others)
            .filter(|member_name: &&str| {
                UNION_OPERATORS.contains(&operator.written)
                    && matches!(&**changed, Expression::Name(name) if name.is(member_name))
            })
    }

    /// The `key` of `[collection EXCEPT ![key]...]`, when every replacement is at the same one.
    fn only_replaced_key(&self, module_index: usize, value: &Expression<'a>) -> Option<&'a str> {
        let Expression::WithReplacements {
            changed,
            replacements,
        } = value
        else {
            return None;
        };
        if !self.is_collection(module_index, changed) {
            return None;
        }
        let (first, others): (&Replacement, &[Replacement]) = replacements.split_first()?;
        let key_name: &str = replaced_key(first)?;
        others
            .iter()
            .all(|other: &Replacement<'a>| replaced_key(other) == Some(key_name))
            .then_some(key_name)
    }

    fn is_collection(&self, module_index: usize, expression: &Expression<'a>) -> bool {
        matches!(
            expression,
            Expression::Name(name)
                if self.module_set.find(module_index, name.written) == Some(self.collection_id)
        )
    }
}

/// The names that `\E` binds inside these bounds: those of another quantifier hide them.
fn with_bounds<'a>(
    quantifier: Quantifier,
    bounds: &[Bound<'a>],
    chosen_names: &ChosenNames<'a>,
) -> ChosenNames<'a> {
    let mut inside: ChosenNames = chosen_names.clone();
    for name in bounds.iter().flat_map(|bound: &Bound<'a>| &bound.names) {
        if quantifier == Quantifier::ThereIs {
            inside.insert(name.written);
        } else {
            inside.remove(name.written);
        }
    }
    inside
}

/// The same inside a definition of a `LET`, whose parameters hide them.
fn inside_local_definition<'a>(
    definition: &LocalDefinition<'a>,
    chosen_names: &ChosenNames<'a>,
) -> ChosenNames<'a> {
    chosen_names
        .iter()
        .copied()
        .filter(|name: &&str| !definition.parameter_names.contains(name))
        .collect()
}

/// The `key` of `![key].field = value`, when it is a name alone.
fn replaced_key<'a>(replacement: &Replacement<'a>) -> Option<&'a str> {
    match replacement.path.first()? {
        ReplacementStep::Keys { keys, .. } => match &keys[..] {
            [Expression::Name(name)] => Some(name.written),
            _ => None,
        },
        ReplacementStep::Field(_) => None,
    }
}
