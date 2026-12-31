//! One module of the TLA+ files: what it declares and defines at the top level, each with its
//! comment.

use super::actors::{take_actor_declarations, ActorDeclaration};
use super::element_comment::{take_assumptions, AssumptionComment, ElementComment, WrongLine};
use super::mark::{Mark, MarkKind};
use super::token::{
    closing_index, split_outside_brackets, tokenize, CommentKind, CommentLine, Token, TokenKind,
    TokenizedFile,
};
use crate::model::ModelFaultKind;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// `Name(parameter, ...) == body`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Definition<'a> {
    pub name: &'a str,
    pub parameter_names: Vec<&'a str>,
    pub line: usize,
    pub body: Vec<Token<'a>>,
    /// How many of the first tokens of `body` are the `[key \in Set]` of `Name[key \in Set] ==`.
    pub bound_token_count: usize,
    pub comment: ElementComment,
}

/// A name after `VARIABLES`, or after `CONSTANTS` with how many parameters it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Declaration<'a> {
    pub name: &'a str,
    pub parameter_count: usize,
    pub line: usize,
    pub comment: ElementComment,
}

/// Something of a module that its reader does not read or does not understand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ModuleFault {
    pub kind: ModelFaultKind,
    pub line: usize,
    pub text: String,
}

impl ModuleFault {
    /// A mark that does not exist or is not written as it must be.
    fn unknown_mark(wrong_line: WrongLine) -> ModuleFault {
        ModuleFault {
            kind: ModelFaultKind::UnknownMark,
            line: wrong_line.line,
            text: wrong_line.text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Module<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub line: usize,
    pub sentence: String,
    pub extended_modules: Vec<&'a str>,
    pub variables: Vec<Declaration<'a>>,
    pub constants: Vec<Declaration<'a>>,
    pub definitions: Vec<Definition<'a>>,
    pub assumptions: Vec<AssumptionComment>,
    /// In the order of the lines, whatever the module: only one is to hold some.
    pub actor_declarations: Vec<ActorDeclaration>,
    /// Every mark that exists, wherever it stands and even if it is written wrong: a fault about a
    /// mark is told by its line.
    pub mark_kind_by_line: BTreeMap<usize, MarkKind>,
    pub faults: Vec<ModuleFault>,
}

/// The words that start a statement of a module, other than a definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatementKind {
    Extends,
    Variables,
    Constants,
    Recursive,
    Instance,
    /// `ASSUME`, `THEOREM` and the rest: nothing of the model is read from them.
    Other,
}

fn statement_kind(token: &Token) -> Option<StatementKind> {
    let kind: StatementKind = match token.name()? {
        "EXTENDS" => StatementKind::Extends,
        "VARIABLE" | "VARIABLES" => StatementKind::Variables,
        "CONSTANT" | "CONSTANTS" => StatementKind::Constants,
        "RECURSIVE" => StatementKind::Recursive,
        "INSTANCE" if token.column == 1 => StatementKind::Instance,
        "ASSUME" | "ASSUMPTION" | "AXIOM" | "THEOREM" | "LEMMA" | "PROPOSITION" | "COROLLARY"
        | "PROOF" => StatementKind::Other,
        _ => return None,
    };
    Some(kind)
}

/// The start of a definition: `Name ==`, `Name(...) ==` or `Name[...] ==`.
struct DefinitionHead<'a> {
    name: &'a str,
    parameter_names: Vec<&'a str>,
    /// What `Name[x \in S] ==` holds between its brackets: the sets named there are read like the
    /// body. Empty for the two other forms.
    bounds: Range<usize>,
    /// The index of the first token of the body.
    body_index: usize,
}

fn definition_head<'a>(tokens: &[Token<'a>], index: usize) -> Option<DefinitionHead<'a>> {
    let name: &str = tokens[index].name()?;
    let next: &Token = tokens.get(index + 1)?;
    if next.is("==") {
        return Some(DefinitionHead {
            name,
            parameter_names: vec![],
            bounds: 0..0,
            body_index: index + 2,
        });
    }
    if !next.is("(") && !next.is("[") {
        return None;
    }
    let closing: usize = closing_index(tokens, index + 1);
    if !tokens.get(closing + 1)?.is("==") {
        return None;
    }
    if next.is("[") {
        return Some(DefinitionHead {
            name,
            parameter_names: vec![],
            bounds: index + 1..closing + 1,
            body_index: closing + 2,
        });
    }
    Some(DefinitionHead {
        name,
        parameter_names: split_outside_brackets(&tokens[index + 2..closing], ",")
            .into_iter()
            .filter_map(|parameter: &[Token<'a>]| parameter.first()?.name())
            .collect(),
        bounds: 0..0,
        body_index: closing + 2,
    })
}

/// Reads the module of a file, or says why there is none.
pub(super) fn read_module<'a>(path: &'a str, text: &'a str) -> Result<Module<'a>, ModuleFault> {
    let file: TokenizedFile = tokenize(text);
    let header_index: Option<usize> =
        (0..file.tokens.len()).find(|index: &usize| is_module_header(&file.tokens[*index..]));
    let Some(header_index) = header_index else {
        return Err(ModuleFault {
            kind: ModelFaultKind::UnreadText,
            line: 1,
            text: "the file has no module".to_string(),
        });
    };
    let name: Token = file.tokens[header_index + 2];
    let mut module: Module = Module {
        path,
        name: name.written,
        line: name.line,
        ..Module::default()
    };
    let tokens: Vec<Token> = tokens_of_module(&file.tokens[header_index + 4..], &mut module);
    let last_line: usize = file.tokens[header_index..]
        .iter()
        .filter(|token: &&Token| token.kind == TokenKind::ModuleEnd)
        .map(|token: &Token| token.line)
        .next_back()
        .unwrap_or(usize::MAX);
    let comment_lines: Vec<CommentLine> = file
        .comment_lines
        .into_iter()
        .filter(|comment_line: &CommentLine| (name.line..=last_line).contains(&comment_line.line))
        .collect();
    module.mark_kind_by_line = comment_lines
        .iter()
        .filter(|comment_line: &&CommentLine| comment_line.text.starts_with('@'))
        .filter_map(|comment_line: &CommentLine| {
            let mark: Mark = Mark::read(comment_line.text, comment_line.line).ok()?;
            Some((mark.line, mark.kind))
        })
        .collect();
    let mut module_reader: ModuleReader = ModuleReader {
        comments: ModuleComments::new(&comment_lines, &tokens, &mut module),
        module,
        recursive_line_by_name: BTreeMap::new(),
    };
    module_reader.read_sentence();
    module_reader.read_statements(&tokens);
    module_reader.report_comments_left();
    Ok(module_reader.module)
}

/// `---- MODULE Name ----`.
fn is_module_header(tokens: &[Token]) -> bool {
    tokens.len() >= 4
        && tokens[0].kind == TokenKind::SeparatorLine
        && tokens[1].is("MODULE")
        && tokens[2].kind == TokenKind::Name
        && tokens[3].kind == TokenKind::SeparatorLine
}

/// The tokens up to the end of the module, without the modules written inside it.
fn tokens_of_module<'a>(tokens: &[Token<'a>], module: &mut Module) -> Vec<Token<'a>> {
    let mut own_tokens: Vec<Token> = Vec::new();
    let mut inner_module_count: usize = 0;
    for (index, token) in tokens.iter().enumerate() {
        if is_module_header(&tokens[index..]) {
            inner_module_count += 1;
            module.faults.push(ModuleFault {
                kind: ModelFaultKind::UnreadText,
                line: token.line,
                text: format!(
                    "the module {} inside this one is not read",
                    tokens[index + 2].written
                ),
            });
        }
        match (token.kind, inner_module_count) {
            (TokenKind::ModuleEnd, 0) => break,
            (TokenKind::ModuleEnd, _) => inner_module_count -= 1,
            (_, 0) => own_tokens.push(*token),
            _ => {}
        }
    }
    own_tokens
}

/// The comment lines of a module, by line, each taken by the element it belongs to.
struct ModuleComments<'a> {
    alone_by_line: BTreeMap<usize, CommentLine<'a>>,
    beside_code_by_line: BTreeMap<usize, CommentLine<'a>>,
    taken_lines: BTreeSet<usize>,
}

impl<'a> ModuleComments<'a> {
    /// Sorts the comment lines, and gives the module the assumptions and the declarations of actors
    /// among them.
    fn new(
        comment_lines: &[CommentLine<'a>],
        tokens: &[Token],
        module: &mut Module,
    ) -> ModuleComments<'a> {
        let body_lines: BTreeSet<usize> = lines_inside_definitions(tokens);
        let mut comments: ModuleComments = ModuleComments {
            alone_by_line: BTreeMap::new(),
            beside_code_by_line: BTreeMap::new(),
            taken_lines: BTreeSet::new(),
        };
        let mut runs: Vec<Vec<CommentLine>> = Vec::new();
        for comment_line in comment_lines {
            if !comment_line.is_alone {
                let (actor_declarations, lines_left): (Vec<ActorDeclaration>, Vec<CommentLine>) =
                    take_actor_declarations(&[*comment_line]);
                module.actor_declarations.extend(actor_declarations);
                comments.beside_code_by_line.extend(
                    lines_left
                        .into_iter()
                        .map(|line_left: CommentLine| (line_left.line, line_left)),
                );
                continue;
            }
            match runs.last_mut() {
                Some(run)
                    if run
                        .last()
                        .is_some_and(|last: &CommentLine| last.line + 1 == comment_line.line) =>
                {
                    run.push(*comment_line)
                }
                _ => runs.push(vec![*comment_line]),
            }
        }
        let mut wrong_lines: Vec<WrongLine> = Vec::new();
        for run_with_actors in runs {
            let (actor_declarations, run): (Vec<ActorDeclaration>, Vec<CommentLine>) =
                take_actor_declarations(&run_with_actors);
            module.actor_declarations.extend(actor_declarations);
            let is_inside_definition: bool = body_lines.contains(&run[0].line);
            let lines_left: Vec<CommentLine> = if is_inside_definition {
                run
            } else {
                let (assumptions, lines_left): (Vec<AssumptionComment>, Vec<CommentLine>) =
                    take_assumptions(&run, &mut wrong_lines);
                module
                    .faults
                    .extend(assumptions.iter().flat_map(misplaced_marks_of_assumption));
                module.assumptions.extend(assumptions);
                lines_left
            };
            comments.alone_by_line.extend(
                lines_left
                    .into_iter()
                    .map(|comment_line: CommentLine| (comment_line.line, comment_line)),
            );
        }
        module
            .faults
            .extend(wrong_lines.into_iter().map(ModuleFault::unknown_mark));
        module
            .actor_declarations
            .sort_by_key(|declaration: &ActorDeclaration| declaration.mark.line);
        comments
    }

    /// The lines of `\*` directly above a line.
    fn take_above(&mut self, line: usize) -> Vec<CommentLine<'a>> {
        let mut comment_lines: Vec<CommentLine> = Vec::new();
        for line_above in (1..line).rev() {
            match self.alone_by_line.get(&line_above) {
                Some(comment_line) if comment_line.kind == CommentKind::Line => {
                    self.taken_lines.insert(line_above);
                    comment_lines.insert(0, *comment_line);
                }
                _ => break,
            }
        }
        comment_lines
    }

    fn take_beside(&mut self, line: usize) -> Option<CommentLine<'a>> {
        let comment_line: CommentLine = *self.beside_code_by_line.get(&line)?;
        self.taken_lines.insert(line);
        Some(comment_line)
    }

    /// The comment directly under a line, of either kind.
    fn take_under(&mut self, line: usize) -> Vec<CommentLine<'a>> {
        let comment_lines: Vec<CommentLine> = (line + 1..)
            .map_while(|line_under: usize| self.alone_by_line.get(&line_under).copied())
            .collect();
        self.taken_lines.extend(
            comment_lines
                .iter()
                .map(|comment_line: &CommentLine| comment_line.line),
        );
        comment_lines
    }
}

fn misplaced_marks_of_assumption(assumption: &AssumptionComment) -> Vec<ModuleFault> {
    assumption
        .comment
        .marks
        .iter()
        .filter(|mark: &&Mark| {
            !matches!(
                mark.kind,
                MarkKind::Assumption | MarkKind::Code | MarkKind::Test
            )
        })
        .map(|mark: &Mark| ModuleFault {
            kind: ModelFaultKind::MisplacedMark,
            line: mark.line,
            text: format!("{} says nothing of an assumption", mark.kind.written()),
        })
        .collect()
}

/// The lines between the first and the last token of each definition.
fn lines_inside_definitions(tokens: &[Token]) -> BTreeSet<usize> {
    let mut lines: BTreeSet<usize> = BTreeSet::new();
    let starts: Vec<usize> = statement_starts(tokens);
    for (position, start) in starts.iter().enumerate() {
        let end: usize = starts.get(position + 1).copied().unwrap_or(tokens.len());
        let is_definition: bool =
            tokens[*start].kind == TokenKind::Name && statement_kind(&tokens[*start]).is_none();
        if is_definition && end > *start {
            lines.extend(tokens[*start].line..tokens[end - 1].line);
        }
    }
    lines
}

/// The indexes of the tokens that start a statement of the module or a separator line.
fn statement_starts(tokens: &[Token]) -> Vec<usize> {
    (0..tokens.len())
        .filter(|index: &usize| {
            let token: &Token = &tokens[*index];
            let follows_local: bool = *index > 0 && tokens[*index - 1].is("LOCAL");
            token.kind == TokenKind::SeparatorLine
                || (!follows_local && statement_kind(token).is_some())
                || (token.column == 1
                    && (token.is("LOCAL") || definition_head(tokens, *index).is_some()))
        })
        .collect()
}

struct ModuleReader<'a> {
    module: Module<'a>,
    comments: ModuleComments<'a>,
    /// The comment of a recursive definition stands above its `RECURSIVE` line.
    recursive_line_by_name: BTreeMap<&'a str, usize>,
}

impl<'a> ModuleReader<'a> {
    fn report(&mut self, kind: ModelFaultKind, line: usize, text: String) {
        self.module.faults.push(ModuleFault { kind, line, text });
    }

    fn read_comment(&mut self, comment_lines: &[CommentLine]) -> ElementComment {
        let mut wrong_lines: Vec<WrongLine> = Vec::new();
        let comment: ElementComment = ElementComment::read(comment_lines, &mut wrong_lines);
        self.module
            .faults
            .extend(wrong_lines.into_iter().map(ModuleFault::unknown_mark));
        comment
    }

    fn read_sentence(&mut self) {
        let comment_lines: Vec<CommentLine> = self.comments.take_under(self.module.line);
        let comment: ElementComment = self.read_comment(&comment_lines);
        self.module.sentence = comment.sentence;
        for mark in comment.marks {
            let text: String = format!("{} says nothing of a module", mark.kind.written());
            self.report(ModelFaultKind::MisplacedMark, mark.line, text);
        }
    }

    fn read_statements(&mut self, tokens: &[Token<'a>]) {
        let starts: Vec<usize> = statement_starts(tokens);
        let first_start: usize = starts.first().copied().unwrap_or(tokens.len());
        self.report_unread(&tokens[..first_start]);
        for (position, start) in starts.iter().enumerate() {
            let end: usize = starts.get(position + 1).copied().unwrap_or(tokens.len());
            let statement: &[Token] = &tokens[*start..end];
            match (statement[0].kind, statement_kind(&statement[0])) {
                (TokenKind::SeparatorLine, _) => self.report_unread(&statement[1..]),
                (_, Some(StatementKind::Extends)) => {
                    let names: Vec<&str> = self.read_names(&statement[1..]);
                    self.module.extended_modules.extend(names);
                }
                (_, Some(StatementKind::Variables)) => {
                    let variables: Vec<Declaration> = self.read_declarations(&statement[1..]);
                    self.module.variables.extend(variables);
                }
                (_, Some(StatementKind::Constants)) => {
                    let constants: Vec<Declaration> = self.read_declarations(&statement[1..]);
                    self.module.constants.extend(constants);
                }
                (_, Some(StatementKind::Recursive)) => {
                    let line: usize = statement[0].line;
                    let names: Vec<&str> = self.read_names(&statement[1..]);
                    self.recursive_line_by_name
                        .extend(names.into_iter().map(|name: &str| (name, line)));
                }
                (_, Some(StatementKind::Instance)) => self.report_instance(&statement[0]),
                (_, Some(StatementKind::Other)) => {}
                (_, None) => self.read_definition(statement),
            }
        }
    }

    fn report_unread(&mut self, tokens: &[Token]) {
        if let Some(token) = tokens.first() {
            let text: String = format!("`{}` starts nothing that is read here", token.written);
            self.report(ModelFaultKind::UnreadText, token.line, text);
        }
    }

    fn report_instance(&mut self, token: &Token) {
        let text: String = "the definitions that this INSTANCE brings are not read".to_string();
        self.report(ModelFaultKind::UnreadText, token.line, text);
    }

    /// The names of `Name, Name(_, _), ...`.
    fn read_names(&mut self, tokens: &[Token<'a>]) -> Vec<&'a str> {
        if let Some(sign_index) = tokens.iter().position(|token: &Token| token.is("==")) {
            self.report_unread(&tokens[sign_index..]);
        }
        split_outside_brackets(tokens, ",")
            .into_iter()
            .filter_map(|named: &[Token]| named.first()?.name())
            .collect()
    }

    /// Reads `Name, Name(_, _), ...`.
    fn read_declarations(&mut self, tokens: &[Token<'a>]) -> Vec<Declaration<'a>> {
        let mut declarations: Vec<Declaration> = Vec::new();
        let mut is_list_of_names: bool = true;
        for declared in split_outside_brackets(tokens, ",") {
            if !is_list_of_names {
                break;
            }
            let Some(token) = declared.first() else {
                continue;
            };
            let has_parameters: bool = declared.get(1).is_some_and(|next: &Token| next.is("("));
            let last_index: usize = if has_parameters {
                closing_index(declared, 1)
            } else {
                0
            };
            if token.kind != TokenKind::Name || last_index + 1 != declared.len() {
                self.report_unread(&declared[usize::min(last_index + 1, declared.len() - 1)..]);
                // What follows is not a list of names: nothing more is guessed from it.
                is_list_of_names = false;
            }
            let Some(name) = token.name() else {
                continue;
            };
            let parameter_count: usize = if has_parameters {
                split_outside_brackets(&declared[2..last_index], ",").len()
            } else {
                0
            };
            let comment: ElementComment = self.comment_of_declaration(token.line);
            declarations.push(Declaration {
                name,
                parameter_count,
                line: token.line,
                comment,
            });
        }
        declarations
    }

    /// The comment on the line of the declaration, or the lines above it. The marks of both count.
    fn comment_of_declaration(&mut self, line: usize) -> ElementComment {
        let lines_above: Vec<CommentLine> = self.comments.take_above(line);
        let mut comment: ElementComment = self.read_comment(&lines_above);
        if let Some(line_beside) = self.comments.take_beside(line) {
            let comment_beside: ElementComment = self.read_comment(&[line_beside]);
            if !comment_beside.sentence.is_empty() {
                comment.sentence = comment_beside.sentence;
            }
            comment.marks.extend(comment_beside.marks);
        }
        comment
    }

    fn read_definition(&mut self, statement: &[Token<'a>]) {
        let head_index: usize = usize::from(statement[0].is("LOCAL"));
        let line: usize = statement[0].line;
        let head: Option<DefinitionHead> = (head_index < statement.len())
            .then(|| definition_head(statement, head_index))
            .flatten();
        let Some(DefinitionHead {
            name,
            parameter_names,
            bounds,
            body_index,
        }) = head
        else {
            if statement
                .get(head_index)
                .is_some_and(|token: &Token| token.is("INSTANCE"))
            {
                self.report_instance(&statement[0]);
            } else {
                self.report_unread(statement);
            }
            return;
        };
        let mut comment_lines: Vec<CommentLine> = self.comments.take_above(line);
        if comment_lines.is_empty() {
            if let Some(recursive_line) = self.recursive_line_by_name.get(name) {
                comment_lines = self.comments.take_above(*recursive_line);
            }
        }
        let comment: ElementComment = self.read_comment(&comment_lines);
        self.report_definitions_out_of_line(name, &statement[body_index..]);
        let bound_token_count: usize = bounds.len();
        let body: Vec<Token> = [&statement[bounds], &statement[body_index..]].concat();
        if self
            .module
            .definitions
            .iter()
            .any(|definition: &Definition| definition.name == name)
        {
            let text: String = format!(
                "{name} is defined twice in {}; the first one is kept",
                self.module.name
            );
            self.report(ModelFaultKind::NameDefinedTwice, line, text);
            return;
        }
        self.module.definitions.push(Definition {
            name,
            parameter_names,
            line,
            body,
            bound_token_count,
            comment,
        });
    }

    /// A definition that does not start at the first column is taken for a part of the one above it.
    fn report_definitions_out_of_line(&mut self, name: &str, body: &[Token]) {
        let mut let_depth: usize = 0;
        for token in body {
            if token.is("LET") {
                let_depth += 1;
            } else if token.is("IN") {
                let_depth = let_depth.saturating_sub(1);
            } else if token.is("==") && let_depth == 0 {
                let text: String = format!(
                    "a definition under {name} is not read: it must start at the first column, with a name"
                );
                self.report(ModelFaultKind::UnreadText, token.line, text);
            }
        }
    }

    /// Reports the marks that stand above nothing.
    fn report_comments_left(&mut self) {
        let lines_left: Vec<CommentLine> = self
            .comments
            .alone_by_line
            .values()
            .chain(self.comments.beside_code_by_line.values())
            .filter(|comment_line: &&CommentLine| {
                !self.comments.taken_lines.contains(&comment_line.line)
                    && comment_line.text.starts_with('@')
            })
            .copied()
            .collect();
        for comment_line in lines_left {
            let written: &str = comment_line
                .text
                .split_whitespace()
                .next()
                .unwrap_or_default();
            let text: String = if written == MarkKind::Assumption.written() {
                format!("{written} has no sentence above it, or stands inside a definition")
            } else {
                format!("{written} stands above no definition and no declaration")
            };
            self.report(ModelFaultKind::MisplacedMark, comment_line.line, text);
        }
    }
}
