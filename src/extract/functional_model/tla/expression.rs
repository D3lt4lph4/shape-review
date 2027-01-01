//! What a body of a definition says, as far as it takes to follow the values in it.

use super::token::Token;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Expression<'a> {
    Name(Token<'a>),
    /// A text, without its quotes.
    Text(&'a str),
    Number,
    /// The `@` of an `EXCEPT`: the value that is replaced.
    ReplacedValue,
    /// `value'`: the value in the next state.
    Primed(Box<Expression<'a>>),
    /// `owner.field`.
    Field {
        owner: Box<Expression<'a>>,
        field_name: &'a str,
    },
    /// `function[key, ...]`.
    Lookup {
        function: Box<Expression<'a>>,
        keys: Vec<Expression<'a>>,
        written_keys: String,
    },
    /// `Operator(argument, ...)`.
    Application {
        operator: Token<'a>,
        arguments: Vec<Expression<'a>>,
    },
    /// Two sides around one of the [`COMPARISON_SIGNS`].
    Comparison {
        left: Box<Expression<'a>>,
        sign: Token<'a>,
        right: Box<Expression<'a>>,
    },
    /// Any other operator written with a sign or a word, before, between or in front of each of its
    /// operands.
    Operation {
        operator: Token<'a>,
        operands: Vec<Expression<'a>>,
    },
    /// `\A`, `\E` and `LAMBDA`.
    Condition {
        quantifier: Quantifier,
        bounds: Vec<Bound<'a>>,
        condition: Box<Expression<'a>>,
    },
    /// `CHOOSE name \in Set : condition` and `{name \in Set : condition}`: a member, or some, of the
    /// set.
    Selection {
        selected: SelectedMembers,
        bound: Box<Bound<'a>>,
        condition: Box<Expression<'a>>,
    },
    /// `{value : name \in Set}` and `[name \in Set |-> value]`.
    ValuePerMember {
        gathering: Gathering,
        bounds: Vec<Bound<'a>>,
        value: Box<Expression<'a>>,
    },
    /// `LET definitions IN value`.
    WithDefinitions {
        definitions: Vec<LocalDefinition<'a>>,
        value: Box<Expression<'a>>,
    },
    /// `IF` and `CASE`.
    Alternatives {
        conditions: Vec<Expression<'a>>,
        values: Vec<Expression<'a>>,
    },
    /// `{value, ...}`.
    Enumeration(Vec<Expression<'a>>),
    /// `<<value, ...>>`.
    Tuple(Vec<Expression<'a>>),
    /// `[field |-> value, ...]`.
    Record(Vec<RecordValue<'a>>),
    /// `[field : Set, ...]`: each record whose fields are from these sets.
    RecordSet(Vec<RecordValue<'a>>),
    /// `[value EXCEPT !.field = other, ...]`.
    WithReplacements {
        changed: Box<Expression<'a>>,
        replacements: Vec<Replacement<'a>>,
    },
    /// What gives a value that is not followed, with the expressions inside it.
    Unfollowed(Vec<Expression<'a>>),
}

/// What says for which values of the names it binds a condition is to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Quantifier {
    /// `\A` and `\AA`.
    ForAll,
    /// `\E` and `\EE`.
    ThereIs,
    /// `LAMBDA`: for the values it is called with.
    Lambda,
}

/// How many members of its set a selection gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SelectedMembers {
    /// `CHOOSE name \in Set : condition`.
    One,
    /// `{name \in Set : condition}`.
    Several,
}

/// What the values made from the members of a set stand together in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gathering {
    /// `{value : name \in Set}`.
    Set,
    /// `[name \in Set |-> value]`, or `Name[name \in Set] == value`.
    Function,
}

/// The signs that compare a value to another, or to those of a set.
pub(super) const COMPARISON_SIGNS: [&str; 7] =
    ["=", "#", "/=", "\\neq", "\\in", "\\notin", "\\subseteq"];

/// `name, otherName \in Set`; without a set in `CHOOSE name : condition`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bound<'a> {
    pub names: Vec<Token<'a>>,
    pub set: Option<Expression<'a>>,
    /// Whether the names are those of `<<name, otherName>>`, each a component of a member.
    pub is_tuple: bool,
}

/// `name == value` or `name(parameter, ...) == value` after a `LET`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LocalDefinition<'a> {
    pub name: &'a str,
    pub parameter_names: Vec<&'a str>,
    pub value: Expression<'a>,
}

/// `field |-> value`, or `field : Set`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RecordValue<'a> {
    pub field_name: &'a str,
    pub value: Expression<'a>,
}

/// `!.field[key] = value` after an `EXCEPT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Replacement<'a> {
    /// What leads from the changed value to the one that is replaced, at least one.
    pub path: Vec<ReplacementStep<'a>>,
    pub value: Expression<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReplacementStep<'a> {
    /// `.field`.
    Field(&'a str),
    /// `[key, ...]`.
    Keys {
        keys: Vec<Expression<'a>>,
        written_keys: String,
    },
}
