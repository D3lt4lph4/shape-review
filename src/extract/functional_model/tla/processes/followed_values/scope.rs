//! The names bound around an expression, and the statuses that the conditions around it leave.

use super::possible_values::PossibleValues;
use super::written_member::WrittenMember;
use crate::extract::functional_model::tla::expression::LocalDefinition;
use crate::extract::functional_model::tla::processes::status::Statuses;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The statuses that conditions leave to the values they look at.
pub type StatusesByMember<'a> = BTreeMap<WrittenMember<'a>, Statuses>;

#[derive(Debug, Clone)]
pub struct Scope<'e, 'a> {
    /// The module the expression is written in.
    pub module_index: usize,
    meanings: BTreeMap<&'a str, Meaning<'e, 'a>>,
    left_statuses: StatusesByMember<'a>,
}

#[derive(Debug, Clone)]
enum Meaning<'e, 'a> {
    Value(PossibleValues<'a>),
    Operator(OperatorInScope<'e, 'a>),
}

/// A definition with parameters inside a `LET`, with what is bound around it.
#[derive(Debug, Clone)]
pub struct OperatorInScope<'e, 'a> {
    pub definition: &'e LocalDefinition<'a>,
    pub around: Rc<Scope<'e, 'a>>,
}

impl<'e, 'a> Scope<'e, 'a> {
    /// That of the body of a definition of this module.
    pub fn of_body(module_index: usize) -> Scope<'e, 'a> {
        Scope {
            module_index,
            meanings: BTreeMap::new(),
            left_statuses: BTreeMap::new(),
        }
    }

    pub fn binds(&self, name: &str) -> bool {
        self.meanings.contains_key(name)
    }

    pub fn value_of(&self, name: &str) -> Option<&PossibleValues<'a>> {
        match self.meanings.get(name)? {
            Meaning::Value(values) => Some(values),
            Meaning::Operator(_) => None,
        }
    }

    pub fn operator(&self, name: &str) -> Option<&OperatorInScope<'e, 'a>> {
        match self.meanings.get(name)? {
            Meaning::Value(_) => None,
            Meaning::Operator(operator) => Some(operator),
        }
    }

    pub fn bind_value(&mut self, name: &'a str, values: PossibleValues<'a>) {
        self.bind(name, Meaning::Value(values));
    }

    pub fn bind_operator(&mut self, definition: &'e LocalDefinition<'a>) {
        let around: Rc<Scope> = Rc::new(self.clone());
        self.bind(
            definition.name,
            Meaning::Operator(OperatorInScope { definition, around }),
        );
    }

    /// What was said of another value of the same name does not hold for this one.
    fn bind(&mut self, name: &'a str, meaning: Meaning<'e, 'a>) {
        self.left_statuses
            .retain(|member: &WrittenMember, _: &mut Statuses| member.name != name);
        self.meanings.insert(name, meaning);
    }

    /// The scope where these conditions hold too.
    pub fn where_holds(&self, left_statuses: StatusesByMember<'a>) -> Scope<'e, 'a> {
        let mut inside: Scope = self.clone();
        for (member, statuses) in left_statuses {
            let left: Statuses = match inside.left_statuses.get(&member) {
                Some(already_left) => already_left.common_with(&statuses),
                None => statuses,
            };
            inside.left_statuses.insert(member, left);
        }
        inside
    }

    /// The same names, where no condition is known to hold.
    pub fn without_conditions(&self) -> Scope<'e, 'a> {
        Scope {
            left_statuses: StatusesByMember::new(),
            ..self.clone()
        }
    }

    /// The statuses that the conditions leave to a value; `None` when none speaks of its status.
    pub fn statuses_left_to(&self, member: &WrittenMember<'a>) -> Option<&Statuses> {
        self.left_statuses.get(member)
    }
}
