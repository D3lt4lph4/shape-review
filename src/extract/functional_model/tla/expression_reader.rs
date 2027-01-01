//! Reads the tokens of a body into an [`Expression`], with the precedence of the operators of TLA+
//! and its lists of conditions aligned one under the other. A body written in a way that is not known
//! here gives nothing.

use super::expression::{
    Bound, Expression, Gathering, LocalDefinition, Quantifier, RecordValue, Replacement,
    ReplacementStep, SelectedMembers, COMPARISON_SIGNS,
};
use super::module::Definition;
use super::token::{closing_index, split_outside_brackets, written_on_one_line, Token, TokenKind};

/// How tightly the operators hold their sides, from the loosest. A sign that is not listed holds as
/// tightly as an addition.
const PRECEDENCES: [(&[&str], usize); 10] = [
    (&["=>", "-+->"], 1),
    (&["<=>", "\\equiv", "~>"], 2),
    (&["/\\", "\\/", "\\land", "\\lor"], 3),
    (&COMPARISON_SIGNS, 5),
    (
        &[
            "<",
            ">",
            "<=",
            ">=",
            "=<",
            "\\leq",
            "\\geq",
            "\\subset",
            "\\supset",
            "\\supseteq",
        ],
        5,
    ),
    (&["@@"], 6),
    (&[":>"], 7),
    (&["\\cup", "\\cap", "\\union", "\\intersect", "\\"], 8),
    (&["..", "..."], 9),
    (&["*", "/", "%", "\\div", "\\o", "\\circ"], 13),
];
const ADDITION_PRECEDENCE: usize = 10;
const LOOSEST_PRECEDENCE: usize = 1;
/// The operators written before their only operand.
const PREFIX_PRECEDENCES: [(&[&str], usize); 4] = [
    (
        &["~", "\\lnot", "\\neg", "ENABLED", "UNCHANGED", "[]", "<>"],
        4,
    ),
    (&["SUBSET", "UNION"], 8),
    (&["DOMAIN"], 9),
    (&["-"], 12),
];
/// The signs that stand between no two operands.
const NOT_BETWEEN_OPERANDS: [&str; 30] = [
    "(", ")", "[", "]", "{", "}", "<<", ">>", ",", ":", "->", "[]", "|->", "==", "<-", "::", "!",
    "@", "'", ".", "_", "~", "\\lnot", "\\neg", "<>", "\\A", "\\E", "\\AA", "\\EE", "WF_",
];
/// The words of the language that are no names of values.
const WORDS_OF_LANGUAGE: [&str; 6] = ["IN", "THEN", "ELSE", "EXCEPT", "RECURSIVE", "INSTANCE"];

/// The expression that these tokens write, all of them.
pub(super) fn written_expression<'a>(tokens: &[Token<'a>]) -> Option<Expression<'a>> {
    ExpressionReader::new(tokens).read_whole()
}

/// The body of a definition; that of `Name[key \in Set] == value` gives a value for each key.
pub(super) fn body_expression<'a>(definition: &Definition<'a>) -> Option<Expression<'a>> {
    let (bounds, value): (&[Token], &[Token]) =
        definition.body.split_at(definition.bound_token_count);
    let value: Expression = written_expression(value)?;
    let [_, inside @ .., _] = bounds else {
        return Some(value);
    };
    let mut bounds_reader: ExpressionReader = ExpressionReader::new(inside);
    let bounds: Vec<Bound> = bounds_reader.read_bounds()?;
    Some(Expression::ValuePerMember {
        gathering: Gathering::Function,
        bounds,
        value: Box::new(value),
    })
}

struct ExpressionReader<'t, 'a> {
    tokens: &'t [Token<'a>],
    position: usize,
    /// The column of the list of conditions being read: what stands there or before it is outside.
    column_of_list: usize,
}

impl<'t, 'a> ExpressionReader<'t, 'a> {
    fn new(tokens: &'t [Token<'a>]) -> ExpressionReader<'t, 'a> {
        ExpressionReader {
            tokens,
            position: 0,
            column_of_list: 0,
        }
    }

    fn read_whole(mut self) -> Option<Expression<'a>> {
        let expression: Expression = self.read_expression(LOOSEST_PRECEDENCE)?;
        (self.position == self.tokens.len()).then_some(expression)
    }

    fn next(&self) -> Option<Token<'a>> {
        self.tokens
            .get(self.position)
            .copied()
            .filter(|token: &Token| token.column > self.column_of_list)
    }

    fn next_is(&self, written: &str) -> bool {
        self.next().is_some_and(|token: Token| token.is(written))
    }

    /// Goes past this sign or word, if it is the next one.
    fn pass(&mut self, written: &str) -> Option<()> {
        self.next_is(written).then(|| self.position += 1)
    }

    fn read_name(&mut self) -> Option<Token<'a>> {
        let token: Token = self.next()?;
        token.name()?;
        self.position += 1;
        Some(token)
    }

    /// Reads operands and the operators between them that hold at least this tightly.
    fn read_expression(&mut self, loosest_precedence: usize) -> Option<Expression<'a>> {
        let mut left: Expression = self.read_operand()?;
        while let Some(operator) = self.next() {
            let Some(precedence) = precedence_between_operands(&operator)
                .filter(|precedence: &usize| *precedence >= loosest_precedence)
            else {
                break;
            };
            self.position += 1;
            let right: Expression = self.read_expression(precedence + 1)?;
            left = if COMPARISON_SIGNS.iter().any(|sign: &&str| operator.is(sign)) {
                Expression::Comparison {
                    left: Box::new(left),
                    sign: operator,
                    right: Box::new(right),
                }
            } else {
                Expression::Operation {
                    operator,
                    operands: vec![left, right],
                }
            };
        }
        Some(left)
    }

    /// One operand, with what is looked up on it: `value.field[key]'`.
    fn read_operand(&mut self) -> Option<Expression<'a>> {
        let mut operand: Expression = self.read_start_of_operand()?;
        loop {
            if self.pass(".").is_some() {
                operand = Expression::Field {
                    owner: Box::new(operand),
                    field_name: self.read_name()?.written,
                };
            } else if self.next_is("[") {
                let (keys, written_keys): (Vec<Expression>, String) = self.read_keys()?;
                operand = Expression::Lookup {
                    function: Box::new(operand),
                    keys,
                    written_keys,
                };
            } else if self.pass("'").is_some() {
                operand = Expression::Primed(Box::new(operand));
            } else {
                return Some(operand);
            }
        }
    }

    fn read_start_of_operand(&mut self) -> Option<Expression<'a>> {
        let token: Token = self.next()?;
        if token.is("/\\") || token.is("\\/") {
            return self.read_list_of_conditions(token);
        }
        if let Some(precedence) = precedence_before_operand(&token) {
            self.position += 1;
            return Some(Expression::Operation {
                operator: token,
                operands: vec![self.read_expression(precedence + 1)?],
            });
        }
        match (token.kind, token.written) {
            (TokenKind::Text, written) => {
                self.position += 1;
                Some(Expression::Text(written.trim_matches('"')))
            }
            (TokenKind::Number, _) => {
                self.position += 1;
                Some(Expression::Number)
            }
            (TokenKind::Operator, "@") => {
                self.position += 1;
                Some(Expression::ReplacedValue)
            }
            (TokenKind::Operator, "(") => self
                .read_in_brackets(|reader: &mut Self| reader.read_expression(LOOSEST_PRECEDENCE)),
            (TokenKind::Operator, "<<") => self
                .read_in_brackets(Self::read_list)
                .map(Expression::Tuple),
            (TokenKind::Operator, "{") => self.read_in_brackets(Self::read_inside_braces),
            (TokenKind::Operator, "[") => self.read_square_brackets(),
            (TokenKind::Operator, "\\A" | "\\AA") => self.read_condition(Quantifier::ForAll),
            (TokenKind::Operator, "\\E" | "\\EE") => self.read_condition(Quantifier::ThereIs),
            (TokenKind::Name, "LAMBDA") => self.read_condition(Quantifier::Lambda),
            (TokenKind::Name, "CHOOSE") => {
                self.position += 1;
                let bound: Bound = self.read_bound()?;
                self.pass(":")?;
                Some(Expression::Selection {
                    selected: SelectedMembers::One,
                    bound: Box::new(bound),
                    condition: Box::new(self.read_expression(LOOSEST_PRECEDENCE)?),
                })
            }
            (TokenKind::Name, "LET") => self.read_with_definitions(),
            (TokenKind::Name, "IF") => self.read_if(),
            (TokenKind::Name, "CASE") => self.read_case(),
            (TokenKind::Name, word) if !WORDS_OF_LANGUAGE.contains(&word) => self.read_named(),
            _ => None,
        }
    }

    /// `\E name \in Set : condition`, or the same with another quantifier.
    fn read_condition(&mut self, quantifier: Quantifier) -> Option<Expression<'a>> {
        self.position += 1;
        let bounds: Vec<Bound> = self.read_bounds()?;
        self.pass(":")?;
        Some(Expression::Condition {
            quantifier,
            bounds,
            condition: Box::new(self.read_expression(LOOSEST_PRECEDENCE)?),
        })
    }

    /// Conditions one under the other, each after the same sign.
    fn read_list_of_conditions(&mut self, first_sign: Token<'a>) -> Option<Expression<'a>> {
        let column_around: usize = self.column_of_list;
        let mut conditions: Vec<Expression> = Vec::new();
        while self.next().is_some_and(|token: Token| {
            token.is(first_sign.written) && token.column == first_sign.column
        }) {
            self.position += 1;
            self.column_of_list = first_sign.column;
            conditions.push(self.read_expression(LOOSEST_PRECEDENCE)?);
            self.column_of_list = column_around;
        }
        Some(Expression::Operation {
            operator: first_sign,
            operands: conditions,
        })
    }

    /// `Name`, `Name(argument, ...)` or `Module!Name(argument, ...)`.
    fn read_named(&mut self) -> Option<Expression<'a>> {
        let name: Token = self.read_name()?;
        let mut is_of_other_module: bool = false;
        while self.pass("!").is_some() {
            self.read_name()?;
            is_of_other_module = true;
        }
        let arguments: Option<Vec<Expression>> = if self.next_is("(") {
            Some(self.read_in_brackets(Self::read_list)?)
        } else {
            None
        };
        Some(match arguments {
            _ if is_of_other_module => Expression::Unfollowed(arguments.unwrap_or_default()),
            Some(arguments) => Expression::Application {
                operator: name,
                arguments,
            },
            None => Expression::Name(name),
        })
    }

    /// Reads what stands between the bracket that is next and the one that closes it, all of it.
    fn read_in_brackets<T>(
        &mut self,
        read_inside: impl FnOnce(&mut ExpressionReader<'t, 'a>) -> Option<T>,
    ) -> Option<T> {
        let closing: usize = closing_index(self.tokens, self.position);
        if closing <= self.position {
            return None;
        }
        let mut inside: ExpressionReader =
            ExpressionReader::new(&self.tokens[self.position + 1..closing]);
        let read: T = read_inside(&mut inside)?;
        if inside.position != inside.tokens.len() {
            return None;
        }
        self.position = closing + 1;
        Some(read)
    }

    /// `expression, expression`, or nothing.
    fn read_list(&mut self) -> Option<Vec<Expression<'a>>> {
        let mut expressions: Vec<Expression> = Vec::new();
        if self.next().is_none() {
            return Some(expressions);
        }
        loop {
            expressions.push(self.read_expression(LOOSEST_PRECEDENCE)?);
            if self.pass(",").is_none() {
                return Some(expressions);
            }
        }
    }

    fn read_bounds(&mut self) -> Option<Vec<Bound<'a>>> {
        let mut bounds: Vec<Bound> = vec![self.read_bound()?];
        while self.pass(",").is_some() {
            bounds.push(self.read_bound()?);
        }
        Some(bounds)
    }

    /// `name, otherName \in Set`, `<<name, otherName>> \in Set`, or names without a set.
    fn read_bound(&mut self) -> Option<Bound<'a>> {
        let is_tuple: bool = self.next_is("<<");
        let names: Vec<Token> = if is_tuple {
            self.read_in_brackets(Self::read_names)?
        } else {
            self.read_names()?
        };
        let set: Option<Expression> = if self.pass("\\in").is_some() {
            Some(self.read_expression(LOOSEST_PRECEDENCE)?)
        } else {
            None
        };
        Some(Bound {
            names,
            set,
            is_tuple,
        })
    }

    fn read_names(&mut self) -> Option<Vec<Token<'a>>> {
        let mut names: Vec<Token> = vec![self.read_name()?];
        while self.pass(",").is_some() {
            names.push(self.read_name()?);
        }
        Some(names)
    }

    /// `{value, ...}`, `{name \in Set : condition}` or `{value : name \in Set}`.
    fn read_inside_braces(&mut self) -> Option<Expression<'a>> {
        let mut values: Vec<Expression> = self.read_list()?;
        if self.pass(":").is_none() {
            return Some(Expression::Enumeration(values));
        }
        let first: Expression = values.pop().filter(|_: &Expression| values.is_empty())?;
        match first {
            Expression::Comparison { left, sign, right }
                if sign.is("\\in")
                    && matches!(*left, Expression::Name(_) | Expression::Tuple(_)) =>
            {
                let bound: Bound = bound_of_selection(*left, *right)?;
                Some(Expression::Selection {
                    selected: SelectedMembers::Several,
                    bound: Box::new(bound),
                    condition: Box::new(self.read_expression(LOOSEST_PRECEDENCE)?),
                })
            }
            value => Some(Expression::ValuePerMember {
                gathering: Gathering::Set,
                bounds: self.read_bounds()?,
                value: Box::new(value),
            }),
        }
    }

    fn read_square_brackets(&mut self) -> Option<Expression<'a>> {
        let inside: &[Token] =
            &self.tokens[self.position + 1..closing_index(self.tokens, self.position)];
        let holds = |sign: &str| -> bool { split_outside_brackets(inside, sign).len() > 1 };
        let second_is =
            |sign: &str| -> bool { inside.get(1).is_some_and(|second: &Token| second.is(sign)) };
        if second_is("|->") {
            return self
                .read_in_brackets(|reader: &mut Self| reader.read_fields("|->"))
                .map(Expression::Record);
        }
        if second_is(":") {
            return self
                .read_in_brackets(|reader: &mut Self| reader.read_fields(":"))
                .map(Expression::RecordSet);
        }
        if holds("|->") {
            return self.read_in_brackets(|reader: &mut Self| {
                let bounds: Vec<Bound> = reader.read_bounds()?;
                reader.pass("|->")?;
                Some(Expression::ValuePerMember {
                    gathering: Gathering::Function,
                    bounds,
                    value: Box::new(reader.read_expression(LOOSEST_PRECEDENCE)?),
                })
            });
        }
        let in_brackets: Expression = self.read_in_brackets(|reader: &mut Self| {
            let first: Expression = reader.read_expression(LOOSEST_PRECEDENCE)?;
            if reader.pass("EXCEPT").is_some() {
                return Some(Expression::WithReplacements {
                    changed: Box::new(first),
                    replacements: reader.read_replacements()?,
                });
            }
            let mut expressions: Vec<Expression> = vec![first];
            if reader.pass("->").is_some() {
                expressions.push(reader.read_expression(LOOSEST_PRECEDENCE)?);
            }
            Some(Expression::Unfollowed(expressions))
        })?;
        // `[Next]_vars`.
        if self.pass("_").is_some() {
            self.read_operand()?;
        }
        Some(in_brackets)
    }

    /// `field |-> value, ...`, or the same with `:`.
    fn read_fields(&mut self, sign: &str) -> Option<Vec<RecordValue<'a>>> {
        let mut fields: Vec<RecordValue> = Vec::new();
        loop {
            let field_name: &str = self.read_name()?.written;
            self.pass(sign)?;
            fields.push(RecordValue {
                field_name,
                value: self.read_expression(LOOSEST_PRECEDENCE)?,
            });
            if self.pass(",").is_none() {
                return Some(fields);
            }
        }
    }

    /// `!.field[key] = value, ...` after an `EXCEPT`.
    fn read_replacements(&mut self) -> Option<Vec<Replacement<'a>>> {
        let mut replacements: Vec<Replacement> = Vec::new();
        loop {
            self.pass("!")?;
            let mut path: Vec<ReplacementStep> = Vec::new();
            while !self.next_is("=") {
                path.push(if self.next_is("[") {
                    let (keys, written_keys): (Vec<Expression>, String) = self.read_keys()?;
                    ReplacementStep::Keys { keys, written_keys }
                } else {
                    self.pass(".")?;
                    ReplacementStep::Field(self.read_name()?.written)
                });
            }
            self.pass("=")?;
            replacements.push(Replacement {
                path,
                value: self.read_expression(LOOSEST_PRECEDENCE)?,
            });
            if self.pass(",").is_none() {
                return Some(replacements);
            }
        }
    }

    /// `[key, ...]`: the keys, and how they are written.
    fn read_keys(&mut self) -> Option<(Vec<Expression<'a>>, String)> {
        let opening: usize = self.position;
        let keys: Vec<Expression> = self.read_in_brackets(Self::read_list)?;
        let written_keys: String =
            written_on_one_line(&self.tokens[opening + 1..self.position - 1]);
        Some((keys, written_keys))
    }

    fn read_with_definitions(&mut self) -> Option<Expression<'a>> {
        self.pass("LET")?;
        let mut definitions: Vec<LocalDefinition> = Vec::new();
        while self.pass("IN").is_none() {
            definitions.push(self.read_local_definition()?);
        }
        Some(Expression::WithDefinitions {
            definitions,
            value: Box::new(self.read_expression(LOOSEST_PRECEDENCE)?),
        })
    }

    /// `name == value`, `name(parameter, ...) == value` or `name[key \in Set] == value`.
    fn read_local_definition(&mut self) -> Option<LocalDefinition<'a>> {
        let name: &str = self.read_name()?.written;
        let mut parameter_names: Vec<&str> = Vec::new();
        let mut bounds: Vec<Bound> = Vec::new();
        if self.next_is("(") {
            parameter_names = self
                .read_in_brackets(Self::read_names)?
                .into_iter()
                .map(|parameter: Token<'a>| parameter.written)
                .collect();
        } else if self.next_is("[") {
            bounds = self.read_in_brackets(Self::read_bounds)?;
        }
        self.pass("==")?;
        let value: Expression = self.read_expression(LOOSEST_PRECEDENCE)?;
        Some(LocalDefinition {
            name,
            parameter_names,
            value: if bounds.is_empty() {
                value
            } else {
                Expression::ValuePerMember {
                    gathering: Gathering::Function,
                    bounds,
                    value: Box::new(value),
                }
            },
        })
    }

    fn read_if(&mut self) -> Option<Expression<'a>> {
        self.pass("IF")?;
        let condition: Expression = self.read_expression(LOOSEST_PRECEDENCE)?;
        self.pass("THEN")?;
        let value: Expression = self.read_expression(LOOSEST_PRECEDENCE)?;
        self.pass("ELSE")?;
        let other_value: Expression = self.read_expression(LOOSEST_PRECEDENCE)?;
        Some(Expression::Alternatives {
            conditions: vec![condition],
            values: vec![value, other_value],
        })
    }

    /// `CASE condition -> value [] condition -> value [] OTHER -> value`.
    fn read_case(&mut self) -> Option<Expression<'a>> {
        self.pass("CASE")?;
        let mut conditions: Vec<Expression> = Vec::new();
        let mut values: Vec<Expression> = Vec::new();
        loop {
            conditions.push(self.read_expression(LOOSEST_PRECEDENCE)?);
            self.pass("->")?;
            values.push(self.read_expression(LOOSEST_PRECEDENCE)?);
            if self.pass("[]").is_none() {
                return Some(Expression::Alternatives { conditions, values });
            }
        }
    }
}

/// `name \in Set` or `<<name, otherName>> \in Set`, read as a comparison at first.
fn bound_of_selection<'a>(member: Expression<'a>, set: Expression<'a>) -> Option<Bound<'a>> {
    let (names, is_tuple): (Vec<Token>, bool) = match member {
        Expression::Name(name) => (vec![name], false),
        Expression::Tuple(components) => (
            components
                .into_iter()
                .map(|component: Expression<'a>| match component {
                    Expression::Name(name) => Some(name),
                    _ => None,
                })
                .collect::<Option<Vec<Token>>>()?,
            true,
        ),
        _ => return None,
    };
    Some(Bound {
        names,
        set: Some(set),
        is_tuple,
    })
}

fn precedence_between_operands(token: &Token) -> Option<usize> {
    if token.kind != TokenKind::Operator || NOT_BETWEEN_OPERANDS.contains(&token.written) {
        return None;
    }
    Some(precedence_among(&PRECEDENCES, token).unwrap_or(ADDITION_PRECEDENCE))
}

fn precedence_before_operand(token: &Token) -> Option<usize> {
    precedence_among(&PREFIX_PRECEDENCES, token)
}

fn precedence_among(precedences: &[(&[&str], usize)], token: &Token) -> Option<usize> {
    precedences
        .iter()
        .find(|(signs, _): &&(&[&str], usize)| signs.iter().any(|sign: &&str| token.is(sign)))
        .map(|(_, precedence): &(&[&str], usize)| *precedence)
}
