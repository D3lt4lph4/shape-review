//! Follows the values of the definitions back to the fields of the parts they come from, through the
//! names a body binds, the definitions it names and what each call passes as parameters. On the way
//! it keeps the comparisons of the bodies, with where both sides come from.

use super::classification::ClassifiedStatements;
use super::expression::{
    Bound, Expression, LocalDefinition, RecordValue, Replacement, ReplacementStep,
};
use super::expression_reader::body_expression;
use super::held_parts::HeldParts;
use super::module::Definition;
use super::module_set::{ModuleSet, StatementId, StatementKind};
use super::token::Token;
use super::traced_comparison::{ComparedSide, ComparisonPlace, TracedComparison};
use super::value_origin::{InstanceChoice, ValueOrigins};
use crate::extract::functional_model::element_kind::ElementKind;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// The operator of TLA+ that keeps the members of a sequence for which a test holds.
const SELECT_SEQUENCE: &str = "SelectSeq";
/// The operators of TLA+ that count: a number they give is no value of a part.
const COUNTING_OPERATORS: [&str; 2] = ["Len", "Cardinality"];
/// The operators whose value is among those of all their operands.
const JOINING_OPERATORS: [&str; 5] = ["\\cup", "\\union", "@@", "\\o", "\\circ"];
/// The operators whose value is among those of their first operand.
const KEEPING_OPERATORS: [&str; 5] = ["\\cap", "\\intersect", "\\", "SUBSET", "UNION"];

/// The bodies of the definitions, read once. `None` for one written in a way that is not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadBodies<'a>(BTreeMap<StatementId, Option<Expression<'a>>>);

impl<'a> ReadBodies<'a> {
    pub fn new(module_set: &ModuleSet<'a>) -> ReadBodies<'a> {
        ReadBodies(
            module_set
                .statements()
                .into_iter()
                .filter_map(|id: StatementId| {
                    let definition: &Definition = module_set.definition(id)?;
                    Some((id, body_expression(definition)))
                })
                .collect(),
        )
    }

    pub fn unread_ids(&self) -> BTreeSet<StatementId> {
        self.0
            .iter()
            .filter(|(_, body): &(&StatementId, &Option<Expression>)| body.is_none())
            .map(|(id, _): (&StatementId, &Option<Expression>)| *id)
            .collect()
    }

    pub fn of(&self, id: StatementId) -> Option<&Expression<'a>> {
        self.0.get(&id)?.as_ref()
    }
}

/// What one call of a definition gives, and the comparisons made on the way to it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct TracedCall<'a> {
    pub origins: ValueOrigins<'a>,
    pub comparisons: BTreeSet<TracedComparison<'a>>,
}

/// The names bound around an expression, the closest first.
#[derive(Debug, Clone)]
enum Scope<'e, 'a> {
    Definition(StatementId),
    Name {
        name: &'a str,
        meaning: BoundMeaning<'e, 'a>,
        around: Rc<Scope<'e, 'a>>,
    },
}

#[derive(Debug, Clone)]
enum BoundMeaning<'e, 'a> {
    Value(ValueOrigins<'a>),
    /// A definition inside `LET` that has parameters, with the names bound around it.
    Operator {
        definition: &'e LocalDefinition<'a>,
        around: Rc<Scope<'e, 'a>>,
    },
}

impl<'e, 'a> Scope<'e, 'a> {
    fn definition_id(&self) -> StatementId {
        match self {
            Scope::Definition(id) => *id,
            Scope::Name { around, .. } => around.definition_id(),
        }
    }

    fn meaning_of(&self, wanted_name: &str) -> Option<&BoundMeaning<'e, 'a>> {
        match self {
            Scope::Definition(_) => None,
            Scope::Name { name, meaning, .. } if *name == wanted_name => Some(meaning),
            Scope::Name { around, .. } => around.meaning_of(wanted_name),
        }
    }

    fn with_value(self: &Rc<Self>, name: &'a str, origins: ValueOrigins<'a>) -> Rc<Scope<'e, 'a>> {
        self.with(name, BoundMeaning::Value(origins))
    }

    fn with(self: &Rc<Self>, name: &'a str, meaning: BoundMeaning<'e, 'a>) -> Rc<Scope<'e, 'a>> {
        Rc::new(Scope::Name {
            name,
            meaning,
            around: Rc::clone(self),
        })
    }
}

type ScopeOf<'e, 'a> = Rc<Scope<'e, 'a>>;

/// What an operator given by its name stands for where it is applied.
enum AppliedOperator<'e, 'a> {
    Local {
        definition: &'e LocalDefinition<'a>,
        around: ScopeOf<'e, 'a>,
    },
    Defined(StatementId),
    /// It stands in the modules without a body, or is itself a parameter.
    WithoutBody,
    /// No module defines it.
    Undefined,
}

pub(super) struct ValueTracer<'e, 's, 'a> {
    bodies: &'e ReadBodies<'a>,
    held_parts: HeldParts<'s, 'a>,
    calls: BTreeMap<(StatementId, Vec<ValueOrigins<'a>>), TracedCall<'a>>,
    origins_by_variable: BTreeMap<StatementId, ValueOrigins<'a>>,
    /// The definitions whose bodies are being followed.
    followed_ids: Vec<StatementId>,
    /// The comparisons met so far in the body being followed.
    comparisons: BTreeSet<TracedComparison<'a>>,
}

impl<'e, 's, 'a> ValueTracer<'e, 's, 'a> {
    pub fn new(bodies: &'e ReadBodies<'a>, held_parts: HeldParts<'s, 'a>) -> Self {
        ValueTracer {
            bodies,
            held_parts,
            calls: BTreeMap::new(),
            origins_by_variable: BTreeMap::new(),
            followed_ids: Vec::new(),
            comparisons: BTreeSet::new(),
        }
    }

    /// Follows a definition by itself: nothing is known of its parameters.
    pub fn trace_alone(&mut self, id: StatementId) -> TracedCall<'a> {
        let parameter_count: usize = self.held_parts.module_set.heading(id).parameter_count;
        self.trace_call(id, vec![ValueOrigins::untraced(); parameter_count])
    }

    fn trace_call(&mut self, id: StatementId, arguments: Vec<ValueOrigins<'a>>) -> TracedCall<'a> {
        let untraced: TracedCall = TracedCall {
            origins: ValueOrigins::untraced(),
            comparisons: BTreeSet::new(),
        };
        let module_set: &'s ModuleSet<'a> = self.held_parts.module_set;
        let (Some(definition), Some(body)) = (module_set.definition(id), self.bodies.of(id)) else {
            return untraced;
        };
        if self.followed_ids.contains(&id) || definition.parameter_names.len() != arguments.len() {
            return untraced;
        }
        let call: (StatementId, Vec<ValueOrigins>) = (id, arguments);
        if let Some(traced_call) = self.calls.get(&call) {
            return traced_call.clone();
        }
        let mut scope: ScopeOf = Rc::new(Scope::Definition(id));
        for (parameter_name, argument) in definition.parameter_names.iter().zip(&call.1) {
            scope = scope.with_value(parameter_name, argument.clone());
        }
        let comparisons_of_caller: BTreeSet<TracedComparison> =
            std::mem::take(&mut self.comparisons);
        self.followed_ids.push(id);
        let origins: ValueOrigins = self.trace(body, &scope);
        self.followed_ids.pop();
        let comparisons: BTreeSet<TracedComparison> =
            std::mem::replace(&mut self.comparisons, comparisons_of_caller);
        let traced_call: TracedCall = TracedCall {
            origins,
            comparisons: called_from(self.held_parts.classified_statements, id, comparisons),
        };
        self.calls.insert(call, traced_call.clone());
        traced_call
    }

    fn call(&mut self, id: StatementId, arguments: Vec<ValueOrigins<'a>>) -> ValueOrigins<'a> {
        let traced_call: TracedCall = self.trace_call(id, arguments);
        self.comparisons.extend(traced_call.comparisons);
        traced_call.origins
    }

    fn trace(
        &mut self,
        expression: &'e Expression<'a>,
        scope: &ScopeOf<'e, 'a>,
    ) -> ValueOrigins<'a> {
        match expression {
            Expression::Name(name) => self.trace_name(name, scope),
            Expression::Text(_) | Expression::Number | Expression::ReplacedValue => {
                ValueOrigins::default()
            }
            Expression::Primed(value) => self.trace(value, scope),
            Expression::Field { owner, field_name } => {
                let owner_origins: ValueOrigins = self.trace(owner, scope);
                owner_origins.of_field(&self.held_parts, field_name)
            }
            Expression::Lookup {
                function,
                keys,
                written_keys,
            } => {
                let choice: InstanceChoice = InstanceChoice::Key {
                    module_index: scope.definition_id().module_index,
                    key: written_keys.clone(),
                };
                self.trace_all(keys, scope);
                self.trace(function, scope).taken_by(&choice)
            }
            Expression::Application {
                operator,
                arguments,
            } => self.trace_application(operator, arguments, scope),
            Expression::Comparison { left, sign, right } => {
                self.trace_comparison(left, sign, right, scope);
                ValueOrigins::default()
            }
            Expression::Operation { operator, operands } => {
                self.trace_operation(operator, operands, scope)
            }
            Expression::Condition {
                bounds, condition, ..
            } => {
                let inside: ScopeOf = self.scope_with_members(bounds, scope);
                self.trace(condition, &inside);
                ValueOrigins::default()
            }
            Expression::Selection {
                bound, condition, ..
            } => {
                let inside: ScopeOf = self.scope_with_members(std::slice::from_ref(bound), scope);
                self.trace(condition, &inside);
                match (&bound.names[..], &bound.set) {
                    ([name], Some(_)) if !bound.is_tuple => self.trace_name(name, &inside),
                    _ => ValueOrigins::untraced(),
                }
            }
            Expression::ValuePerMember { bounds, value, .. } => {
                let inside: ScopeOf = self.scope_with_members(bounds, scope);
                self.trace(value, &inside)
            }
            Expression::WithDefinitions { definitions, value } => {
                let mut inside: ScopeOf = Rc::clone(scope);
                for definition in definitions {
                    inside = self.scope_with_definition(definition, &inside);
                }
                self.trace(value, &inside)
            }
            Expression::Alternatives { conditions, values } => {
                self.trace_all(conditions, scope);
                self.trace_all(values, scope)
            }
            Expression::Enumeration(values) => self.trace_all(values, scope),
            Expression::Record(fields) => ValueOrigins::of_record(
                fields
                    .iter()
                    .map(|field: &RecordValue<'a>| {
                        (field.field_name, self.trace(&field.value, scope))
                    })
                    .collect(),
            ),
            Expression::Tuple(components) => {
                let origins: ValueOrigins = self.trace_all(components, scope);
                untraced_when(!origins.is_empty(), origins)
            }
            Expression::RecordSet(fields) => {
                for field in fields {
                    self.trace(&field.value, scope);
                }
                ValueOrigins::untraced()
            }
            Expression::WithReplacements {
                changed,
                replacements,
            } => {
                self.trace(changed, scope);
                for replacement in replacements {
                    self.trace_replacement(replacement, scope);
                }
                ValueOrigins::untraced()
            }
            Expression::Unfollowed(expressions) => {
                self.trace_all(expressions, scope);
                ValueOrigins::untraced()
            }
        }
    }

    fn trace_replacement(&mut self, replacement: &'e Replacement<'a>, scope: &ScopeOf<'e, 'a>) {
        for step in &replacement.path {
            if let ReplacementStep::Keys { keys, .. } = step {
                self.trace_all(keys, scope);
            }
        }
        self.trace(&replacement.value, scope);
    }

    /// Follows each expression; what they give together.
    fn trace_all(
        &mut self,
        expressions: &'e [Expression<'a>],
        scope: &ScopeOf<'e, 'a>,
    ) -> ValueOrigins<'a> {
        let mut origins: ValueOrigins = ValueOrigins::default();
        for expression in expressions {
            origins.add(self.trace(expression, scope));
        }
        origins
    }

    fn trace_name(&mut self, name: &Token<'a>, scope: &ScopeOf<'e, 'a>) -> ValueOrigins<'a> {
        if let Some(BoundMeaning::Value(origins)) = scope.meaning_of(name.written) {
            return origins.clone();
        }
        let module_set: &ModuleSet = self.held_parts.module_set;
        match self.applied_operator(name, scope) {
            AppliedOperator::Local { definition, around } => {
                let parameters: Vec<ValueOrigins> =
                    vec![ValueOrigins::untraced(); definition.parameter_names.len()];
                self.call_local(definition, &around, parameters)
            }
            AppliedOperator::Defined(id) => {
                let parameter_count: usize = module_set.heading(id).parameter_count;
                self.call(id, vec![ValueOrigins::untraced(); parameter_count])
            }
            AppliedOperator::WithoutBody => self.trace_declared(name, scope),
            AppliedOperator::Undefined => ValueOrigins::default(),
        }
    }

    /// A variable, or a constant: a value of its own.
    fn trace_declared(&mut self, name: &Token<'a>, scope: &ScopeOf<'e, 'a>) -> ValueOrigins<'a> {
        let held_parts: HeldParts = self.held_parts;
        held_parts
            .module_set
            .find(scope.definition_id().module_index, name.written)
            .filter(|id: &StatementId| id.kind == StatementKind::Variable)
            .map_or_else(ValueOrigins::default, |variable_id: StatementId| {
                self.origins_by_variable
                    .entry(variable_id)
                    .or_insert_with(|| ValueOrigins::of_variable(&held_parts, variable_id))
                    .clone()
            })
    }

    fn applied_operator(
        &self,
        name: &Token<'a>,
        scope: &ScopeOf<'e, 'a>,
    ) -> AppliedOperator<'e, 'a> {
        match scope.meaning_of(name.written) {
            Some(BoundMeaning::Operator { definition, around }) => AppliedOperator::Local {
                definition,
                around: Rc::clone(around),
            },
            Some(BoundMeaning::Value(_)) => AppliedOperator::WithoutBody,
            None => {
                let module_index: usize = scope.definition_id().module_index;
                match self.held_parts.module_set.find(module_index, name.written) {
                    Some(id) if id.kind == StatementKind::Definition => {
                        AppliedOperator::Defined(id)
                    }
                    Some(_) => AppliedOperator::WithoutBody,
                    None => AppliedOperator::Undefined,
                }
            }
        }
    }

    fn call_local(
        &mut self,
        definition: &'e LocalDefinition<'a>,
        around: &ScopeOf<'e, 'a>,
        arguments: Vec<ValueOrigins<'a>>,
    ) -> ValueOrigins<'a> {
        if definition.parameter_names.len() != arguments.len() {
            return ValueOrigins::untraced();
        }
        let mut inside: ScopeOf = Rc::clone(around);
        for (parameter_name, argument) in definition.parameter_names.iter().zip(arguments) {
            inside = inside.with_value(parameter_name, argument);
        }
        self.trace(&definition.value, &inside)
    }

    fn trace_application(
        &mut self,
        operator: &Token<'a>,
        arguments: &'e [Expression<'a>],
        scope: &ScopeOf<'e, 'a>,
    ) -> ValueOrigins<'a> {
        let applied_operator: AppliedOperator = self.applied_operator(operator, scope);
        if let (AppliedOperator::Undefined, [sequence, Expression::Name(test)]) =
            (&applied_operator, arguments)
        {
            if operator.is(SELECT_SEQUENCE) {
                return self.trace_selected_members(sequence, test, scope);
            }
        }
        let argument_origins: Vec<ValueOrigins> = arguments
            .iter()
            .map(|argument: &'e Expression<'a>| self.trace(argument, scope))
            .collect();
        match applied_operator {
            AppliedOperator::Local { definition, around } => {
                self.call_local(definition, &around, argument_origins)
            }
            AppliedOperator::Defined(id) => self.call(id, argument_origins),
            AppliedOperator::WithoutBody => ValueOrigins::untraced(),
            AppliedOperator::Undefined => {
                let is_own_value: bool = COUNTING_OPERATORS.contains(&operator.written)
                    || argument_origins.iter().all(ValueOrigins::is_empty);
                untraced_when(!is_own_value, ValueOrigins::default())
            }
        }
    }

    /// `SelectSeq(sequence, Test)`: the members of the sequence, each passed to `Test`.
    fn trace_selected_members(
        &mut self,
        sequence: &'e Expression<'a>,
        test: &Token<'a>,
        scope: &ScopeOf<'e, 'a>,
    ) -> ValueOrigins<'a> {
        let choice: InstanceChoice = chosen_by_name(test, scope);
        let members: ValueOrigins = self.trace(sequence, scope).taken_by(&choice);
        match self.applied_operator(test, scope) {
            AppliedOperator::Local { definition, around } => {
                self.call_local(definition, &around, vec![members.clone()]);
            }
            AppliedOperator::Defined(id) => {
                self.call(id, vec![members.clone()]);
            }
            AppliedOperator::WithoutBody | AppliedOperator::Undefined => {}
        }
        members
    }

    fn trace_operation(
        &mut self,
        operator: &Token<'a>,
        operands: &'e [Expression<'a>],
        scope: &ScopeOf<'e, 'a>,
    ) -> ValueOrigins<'a> {
        let operand_origins: Vec<ValueOrigins> = operands
            .iter()
            .map(|operand: &'e Expression<'a>| self.trace(operand, scope))
            .collect();
        let is_among = |operators: &[&str]| -> bool { operators.contains(&operator.written) };
        let kept_operand_count: usize = if is_among(&JOINING_OPERATORS) {
            operand_origins.len()
        } else {
            usize::from(is_among(&KEEPING_OPERATORS))
        };
        let mut origins: ValueOrigins = ValueOrigins::default();
        for kept_origins in operand_origins.into_iter().take(kept_operand_count) {
            origins.add(kept_origins);
        }
        origins
    }

    fn trace_comparison(
        &mut self,
        left: &'e Expression<'a>,
        sign: &Token<'a>,
        right: &'e Expression<'a>,
        scope: &ScopeOf<'e, 'a>,
    ) {
        let left_side: ComparedSide = ComparedSide::new(&self.trace(left, scope));
        let right_side: ComparedSide = ComparedSide::new(&self.trace(right, scope));
        self.comparisons.insert(TracedComparison {
            written_at: ComparisonPlace {
                definition_id: scope.definition_id(),
                sign_offset: sign.offset,
                line: sign.line,
            },
            left: left_side,
            right: right_side,
            state_function_id: None,
            outermost_state_function_id: None,
        });
    }

    fn scope_with_members(
        &mut self,
        bounds: &'e [Bound<'a>],
        scope: &ScopeOf<'e, 'a>,
    ) -> ScopeOf<'e, 'a> {
        let mut inside: ScopeOf = Rc::clone(scope);
        for bound in bounds {
            // A set does not speak of the names bound beside it.
            let set_origins: ValueOrigins = match &bound.set {
                Some(set) => {
                    let origins: ValueOrigins = self.trace(set, scope);
                    untraced_when(bound.is_tuple, origins)
                }
                None => ValueOrigins::untraced(),
            };
            for name in &bound.names {
                let member: ValueOrigins = set_origins.taken_by(&chosen_by_name(name, scope));
                inside = inside.with_value(name.written, member);
            }
        }
        inside
    }

    /// A definition without parameters is followed once, one with parameters at each call.
    fn scope_with_definition(
        &mut self,
        definition: &'e LocalDefinition<'a>,
        scope: &ScopeOf<'e, 'a>,
    ) -> ScopeOf<'e, 'a> {
        let meaning: BoundMeaning = if definition.parameter_names.is_empty() {
            BoundMeaning::Value(self.trace(&definition.value, scope))
        } else {
            BoundMeaning::Operator {
                definition,
                around: Rc::clone(scope),
            }
        };
        scope.with(definition.name, meaning)
    }
}

fn chosen_by_name(name: &Token, scope: &Scope) -> InstanceChoice {
    InstanceChoice::BoundName {
        module_index: scope.definition_id().module_index,
        offset: name.offset,
    }
}

fn untraced_when(is_untraced: bool, origins: ValueOrigins) -> ValueOrigins {
    if is_untraced {
        ValueOrigins::untraced()
    } else {
        origins
    }
}

/// The comparisons as the caller of a definition sees them: a state function is the closest one to
/// those that had none, and the outermost one of all.
fn called_from<'a>(
    classified_statements: &ClassifiedStatements,
    id: StatementId,
    comparisons: BTreeSet<TracedComparison<'a>>,
) -> BTreeSet<TracedComparison<'a>> {
    if classified_statements.element_kind(id) != Some(ElementKind::StateFunction) {
        return comparisons;
    }
    comparisons
        .into_iter()
        .map(|comparison: TracedComparison<'a>| TracedComparison {
            state_function_id: comparison.state_function_id.or(Some(id)),
            outermost_state_function_id: Some(id),
            ..comparison
        })
        .collect()
}
