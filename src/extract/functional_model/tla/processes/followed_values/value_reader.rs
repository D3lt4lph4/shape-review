//! Reads what an expression may be, through the names it binds, the definitions it names and what
//! each call passes as parameters.

use super::possible_values::{MemberPart, PartMember, PossibleValues, Standing, StatusesOfMember};
use super::scope::{OperatorInScope, Scope};
use super::written_member::WrittenMember;
use crate::extract::functional_model::element_kind::ElementKind;
use crate::extract::functional_model::tla::expression::{
    Bound, Expression, LocalDefinition, RecordValue,
};
use crate::extract::functional_model::tla::held_parts::{HeldPartStatement, HeldParts};
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId, StatementKind};
use crate::extract::functional_model::tla::processes::status::{StatusField, Statuses};
use crate::extract::functional_model::tla::token::Token;
use crate::extract::functional_model::tla::value_tracer::ReadBodies;
use std::collections::BTreeMap;

/// The operators whose value is among those of all their operands.
const JOINING_OPERATORS: [&str; 5] = ["\\cup", "\\union", "@@", "\\o", "\\circ"];
/// The operators whose value is among those of their first operand.
const KEEPING_OPERATORS: [&str; 5] = ["\\cap", "\\intersect", "\\", "SUBSET", "UNION"];
/// `key :> value`, a function of one key.
const FUNCTION_OF_ONE_KEY: &str = ":>";
/// The operators of TLA+ that add a member to a sequence.
const APPEND: &str = "Append";
/// The operators of TLA+ that give some members of the sequence that is their first argument.
const PICKING_OPERATORS: [&str; 4] = ["Head", "Tail", "SubSeq", "SelectSeq"];

/// Reads the values of the formulas for one status field.
pub struct ValueReader<'e, 's, 'a> {
    pub status_field: &'e StatusField<'a>,
    pub bodies: &'e ReadBodies<'a>,
    pub held_parts: HeldParts<'s, 'a>,
    values_by_call: BTreeMap<(StatementId, Vec<PossibleValues<'a>>), PossibleValues<'a>>,
    /// The definitions whose bodies are being followed: one that names itself is not.
    pub followed_ids: Vec<StatementId>,
}

impl<'e, 's, 'a> ValueReader<'e, 's, 'a> {
    pub fn new(
        status_field: &'e StatusField<'a>,
        bodies: &'e ReadBodies<'a>,
        held_parts: HeldParts<'s, 'a>,
    ) -> ValueReader<'e, 's, 'a> {
        ValueReader {
            status_field,
            bodies,
            held_parts,
            values_by_call: BTreeMap::new(),
            followed_ids: Vec::new(),
        }
    }

    pub fn read(
        &mut self,
        expression: &'e Expression<'a>,
        scope: &Scope<'e, 'a>,
    ) -> PossibleValues<'a> {
        match expression {
            Expression::Name(name) => {
                let values: PossibleValues = self.read_name(name.written, scope);
                self.left_by_conditions(values, WrittenMember::of(expression), scope)
            }
            Expression::Field { owner, field_name } => {
                let owner_values: PossibleValues = self.read(owner, scope);
                let values: PossibleValues = self.field_of(&owner_values, field_name);
                self.left_by_conditions(values, WrittenMember::of(expression), scope)
            }
            Expression::Lookup { function, .. } => {
                let values: PossibleValues = self.read(function, scope);
                self.left_by_conditions(values, WrittenMember::of(expression), scope)
            }
            Expression::Text(text) => {
                let statuses: Statuses = self.status_field.statuses_among(&[text]);
                if statuses.is_empty() {
                    PossibleValues::unfollowed()
                } else {
                    PossibleValues::of_statuses(statuses)
                }
            }
            Expression::ReplacedValue => scope
                .value_of(REPLACED_VALUE)
                .cloned()
                .unwrap_or_else(PossibleValues::unfollowed),
            // The conditions around speak of the state before.
            Expression::Primed(value) => self.read(value, &scope.without_conditions()),
            Expression::Application {
                operator,
                arguments,
            } => self.read_application(operator, arguments, scope),
            Expression::Operation { operator, operands } => {
                self.read_operation(operator, operands, scope)
            }
            Expression::Selection {
                bound, condition, ..
            } => self.read_selection(bound, condition, scope),
            Expression::ValuePerMember { bounds, value, .. } => {
                let inside: Scope = self.with_bounds(bounds, scope);
                self.read(value, &inside)
            }
            Expression::WithDefinitions { definitions, value } => {
                let inside: Scope = self.with_definitions(definitions, scope);
                self.read(value, &inside)
            }
            Expression::Alternatives { conditions, values } => {
                let mut alternatives: PossibleValues = PossibleValues::default();
                for (value, inside) in self.alternatives(conditions, values, scope) {
                    alternatives.add(self.read(value, &inside));
                }
                alternatives
            }
            Expression::Enumeration(members) | Expression::Tuple(members) => {
                self.read_all(members, scope)
            }
            Expression::Record(fields) | Expression::RecordSet(fields) => {
                PossibleValues::of_record(
                    fields
                        .iter()
                        .map(|field: &'e RecordValue<'a>| {
                            (field.field_name, self.read(&field.value, scope))
                        })
                        .collect(),
                )
            }
            Expression::WithReplacements {
                changed,
                replacements,
            } => self.read_with_replacements(changed, replacements, scope),
            Expression::Unfollowed(expressions) => {
                self.read_all(expressions, scope).and_unfollowed()
            }
            Expression::Number | Expression::Comparison { .. } | Expression::Condition { .. } => {
                PossibleValues::unfollowed()
            }
        }
    }

    /// What the expressions may be together.
    fn read_all(
        &mut self,
        expressions: &'e [Expression<'a>],
        scope: &Scope<'e, 'a>,
    ) -> PossibleValues<'a> {
        let mut values: PossibleValues = PossibleValues::default();
        for expression in expressions {
            values.add(self.read(expression, scope));
        }
        values
    }

    fn read_name(&mut self, name: &str, scope: &Scope<'e, 'a>) -> PossibleValues<'a> {
        if let Some(values) = scope.value_of(name) {
            return values.clone();
        }
        let id: Option<StatementId> = self
            .held_parts
            .module_set
            .find(scope.module_index, name)
            .filter(|_: &StatementId| !scope.binds(name));
        match id {
            Some(id) if id.kind == StatementKind::Variable => self.members_of_variable(id),
            Some(id) => self.call(id, vec![]),
            None => PossibleValues::unfollowed(),
        }
    }

    fn members_of_variable(&mut self, variable_id: StatementId) -> PossibleValues<'a> {
        let call: (StatementId, Vec<PossibleValues>) = (variable_id, vec![]);
        if let Some(values) = self.values_by_call.get(&call) {
            return values.clone();
        }
        let parts: Vec<HeldPartStatement> = self.held_parts.of_variable(variable_id);
        let values: PossibleValues = self.members_of_parts(parts, Standing::Kept);
        self.values_by_call.insert(call, values.clone());
        values
    }

    /// Any member of these parts; something unfollowed when there is none.
    fn members_of_parts(
        &self,
        parts: Vec<HeldPartStatement>,
        standing: Standing,
    ) -> PossibleValues<'a> {
        if parts.is_empty() {
            return PossibleValues::unfollowed();
        }
        let mut values: PossibleValues = PossibleValues::default();
        for held_part in parts {
            values.add(self.members_of_part(held_part.part_id, standing));
        }
        values
    }

    fn members_of_part(&self, part_id: StatementId, standing: Standing) -> PossibleValues<'a> {
        let mut values: PossibleValues = PossibleValues::default();
        values.add_member(
            PartMember {
                part: MemberPart::Told(part_id),
                standing,
            },
            StatusesOfMember {
                before: Statuses::default(),
                now: self.status_field.every_status(),
            },
        );
        values
    }

    /// What a definition gives for these arguments.
    fn call(&mut self, id: StatementId, arguments: Vec<PossibleValues<'a>>) -> PossibleValues<'a> {
        let element_kind: Option<ElementKind> =
            self.held_parts.classified_statements.element_kind(id);
        if element_kind == Some(ElementKind::Part) {
            return self.members_of_part(id, Standing::New);
        }
        let call: (StatementId, Vec<PossibleValues>) = (id, arguments);
        if let Some(values) = self.values_by_call.get(&call) {
            return values.clone();
        }
        let Some((body, scope)) = self.body_called_with(id, &call.1) else {
            return PossibleValues::unfollowed();
        };
        self.followed_ids.push(id);
        let values: PossibleValues = self.read(body, &scope);
        self.followed_ids.pop();
        self.values_by_call.insert(call, values.clone());
        values
    }

    /// The body of a definition with its parameters bound; `None` when it is not followed.
    pub fn body_called_with(
        &self,
        id: StatementId,
        arguments: &[PossibleValues<'a>],
    ) -> Option<(&'e Expression<'a>, Scope<'e, 'a>)> {
        let module_set: &ModuleSet = self.held_parts.module_set;
        let parameter_names: &[&str] = &module_set.definition(id)?.parameter_names;
        if parameter_names.len() != arguments.len() || self.followed_ids.contains(&id) {
            return None;
        }
        let bodies: &'e ReadBodies<'a> = self.bodies;
        let body: &Expression = bodies.of(id)?;
        let mut scope: Scope = Scope::of_body(id.module_index);
        for (parameter_name, argument) in parameter_names.iter().zip(arguments) {
            scope.bind_value(parameter_name, argument.clone());
        }
        Some((body, scope))
    }

    /// The scope inside a definition of a `LET` when it is called; `None` with a wrong number of
    /// arguments.
    pub fn scope_called_with(
        operator: &OperatorInScope<'e, 'a>,
        arguments: Vec<PossibleValues<'a>>,
    ) -> Option<Scope<'e, 'a>> {
        let parameter_names: &[&str] = &operator.definition.parameter_names;
        if parameter_names.len() != arguments.len() {
            return None;
        }
        let mut inside: Scope = (*operator.around).clone();
        for (parameter_name, argument) in parameter_names.iter().zip(arguments) {
            inside.bind_value(parameter_name, argument);
        }
        Some(inside)
    }

    pub fn read_arguments(
        &mut self,
        arguments: &'e [Expression<'a>],
        scope: &Scope<'e, 'a>,
    ) -> Vec<PossibleValues<'a>> {
        arguments
            .iter()
            .map(|argument: &'e Expression<'a>| self.read(argument, scope))
            .collect()
    }

    fn read_application(
        &mut self,
        operator: &Token<'a>,
        arguments: &'e [Expression<'a>],
        scope: &Scope<'e, 'a>,
    ) -> PossibleValues<'a> {
        let argument_values: Vec<PossibleValues> = self.read_arguments(arguments, scope);
        if let Some(operator_in_scope) = scope.operator(operator.written) {
            return match Self::scope_called_with(operator_in_scope, argument_values) {
                Some(inside) => self.read(&operator_in_scope.definition.value, &inside),
                None => PossibleValues::unfollowed(),
            };
        }
        let defined_id: Option<StatementId> = self
            .held_parts
            .module_set
            .find(scope.module_index, operator.written)
            .filter(|_: &StatementId| !scope.binds(operator.written));
        if let Some(id) = defined_id.filter(|id: &StatementId| id.kind == StatementKind::Definition)
        {
            return self.call(id, argument_values);
        }
        let is_of_language: bool = defined_id.is_none();
        let picks_members: bool = is_of_language && PICKING_OPERATORS.contains(&operator.written);
        let adds_member: bool = is_of_language && operator.is(APPEND);
        let used_argument_count: usize = if picks_members {
            1
        } else {
            argument_values.len()
        };
        let mut values: PossibleValues = PossibleValues::default();
        for argument in argument_values.into_iter().take(used_argument_count) {
            values.add(argument);
        }
        if picks_members || adds_member {
            values
        } else {
            values.and_unfollowed()
        }
    }

    fn read_operation(
        &mut self,
        operator: &Token<'a>,
        operands: &'e [Expression<'a>],
        scope: &Scope<'e, 'a>,
    ) -> PossibleValues<'a> {
        if JOINING_OPERATORS.contains(&operator.written) {
            return self.read_all(operands, scope);
        }
        let kept_operand: Option<&Expression> = if KEEPING_OPERATORS.contains(&operator.written) {
            operands.first()
        } else if operator.is(FUNCTION_OF_ONE_KEY) {
            operands.last()
        } else {
            None
        };
        kept_operand.map_or_else(PossibleValues::unfollowed, |operand: &'e Expression<'a>| {
            self.read(operand, scope)
        })
    }

    /// The members of the set that the condition keeps.
    fn read_selection(
        &mut self,
        bound: &'e Bound<'a>,
        condition: &'e Expression<'a>,
        scope: &Scope<'e, 'a>,
    ) -> PossibleValues<'a> {
        let inside: Scope = self.with_bounds(std::slice::from_ref(bound), scope);
        match (&bound.names[..], &bound.set) {
            ([name], Some(_)) if !bound.is_tuple => {
                let inside: Scope = inside.where_holds(self.left_when(condition, &inside, true));
                let values: PossibleValues = self.read_name(name.written, &inside);
                let member: WrittenMember = WrittenMember::of_name(name.written);
                self.left_by_conditions(values, Some(member), &inside)
            }
            (_, Some(set)) => self.read(set, scope),
            (_, None) => PossibleValues::unfollowed(),
        }
    }

    /// The scope inside `\E name \in Set : ...`.
    pub fn with_bounds(&mut self, bounds: &'e [Bound<'a>], scope: &Scope<'e, 'a>) -> Scope<'e, 'a> {
        let mut inside: Scope = scope.clone();
        for bound in bounds {
            // A set does not speak of the names bound beside it.
            let member: PossibleValues = match &bound.set {
                Some(set) if !bound.is_tuple => self.read(set, scope),
                _ => PossibleValues::unfollowed(),
            };
            for name in &bound.names {
                inside.bind_value(name.written, member.clone());
            }
        }
        inside
    }

    /// The scope after the `IN` of a `LET`.
    pub fn with_definitions(
        &mut self,
        definitions: &'e [LocalDefinition<'a>],
        scope: &Scope<'e, 'a>,
    ) -> Scope<'e, 'a> {
        let mut inside: Scope = scope.clone();
        for definition in definitions {
            if definition.parameter_names.is_empty() {
                let values: PossibleValues = self.read(&definition.value, &inside);
                inside.bind_value(definition.name, values);
            } else {
                inside.bind_operator(definition);
            }
        }
        inside
    }

    /// The values of an `IF` or a `CASE`, each with the scope where it is taken.
    pub fn alternatives(
        &mut self,
        conditions: &'e [Expression<'a>],
        values: &'e [Expression<'a>],
        scope: &Scope<'e, 'a>,
    ) -> Vec<(&'e Expression<'a>, Scope<'e, 'a>)> {
        values
            .iter()
            .enumerate()
            .map(|(position, value): (usize, &'e Expression<'a>)| {
                let inside: Scope = match conditions.get(position) {
                    Some(condition) => scope.where_holds(self.left_when(condition, scope, true)),
                    // After the `ELSE`, the only value without a condition of its own.
                    None => scope.where_holds(self.left_when(&conditions[0], scope, false)),
                };
                (value, inside)
            })
            .collect()
    }

    /// What `value.field` may be, for these values.
    pub(super) fn field_of(
        &self,
        owner_values: &PossibleValues<'a>,
        field_name: &str,
    ) -> PossibleValues<'a> {
        let mut values: PossibleValues = PossibleValues {
            held_inside: owner_values.held_inside.clone(),
            is_partly_unfollowed: owner_values.is_partly_unfollowed,
            ..PossibleValues::default()
        };
        for (member, statuses) in &owner_values.members {
            if self.has_status(member) && field_name == self.status_field.name {
                values.statuses.add(&statuses.now);
                continue;
            }
            let MemberPart::Told(part_id) = member.part else {
                values.is_partly_unfollowed = true;
                continue;
            };
            if let Some(parts) = self.held_parts.of_field(part_id, field_name) {
                let standing: Standing = match member.standing {
                    Standing::New => Standing::New,
                    Standing::Kept | Standing::Moved => Standing::Kept,
                };
                values.add(self.members_of_parts(parts, standing));
            }
        }
        for record in &owner_values.records {
            if let Some(field_values) = record.get(field_name) {
                values.add(field_values.clone());
            }
        }
        values
    }

    /// Whether the status field is one of the fields of the member.
    pub(super) fn has_status(&self, member: &PartMember) -> bool {
        match member.part {
            MemberPart::Told(part_id) => part_id == self.status_field.part_id,
            MemberPart::SaidByVariable => true,
        }
    }

    /// The values that the conditions around leave to a value written so.
    pub(super) fn left_by_conditions(
        &self,
        mut values: PossibleValues<'a>,
        written_member: Option<WrittenMember<'a>>,
        scope: &Scope<'e, 'a>,
    ) -> PossibleValues<'a> {
        let left_statuses: Option<&Statuses> = written_member
            .as_ref()
            .and_then(|member: &WrittenMember<'a>| scope.statuses_left_to(member));
        if let Some(left_statuses) = left_statuses {
            for (member, statuses) in &mut values.members {
                if self.has_status(member) {
                    statuses.now = statuses.now.common_with(left_statuses);
                }
            }
        }
        values
    }
}

/// The name under which the value that an `EXCEPT` replaces is bound.
pub(super) const REPLACED_VALUE: &str = "@";
