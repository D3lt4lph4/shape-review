//! A `.cfg` file: what TLC runs of a module.

use super::mark::{Mark, MarkKind};
use super::run_expectation::RunExpectation;
use super::stand_in::StandIn;
use super::token::{tokenize, CommentKind, CommentLine, Token, TokenizedFile};
use crate::model::ModelFaultKind;

/// A name with the line it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ConfiguredName<'a> {
    pub name: &'a str,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Configuration<'a> {
    pub path: &'a str,
    /// The names under `INVARIANT`, `INVARIANTS`, `PROPERTY` and `PROPERTIES`.
    pub invariants: Vec<ConfiguredName<'a>>,
    /// The names under `SPECIFICATION` and `NEXT`: the definitions that say which steps are taken.
    pub steps: Vec<ConfiguredName<'a>>,
    /// The `Name <- Other` lines under `CONSTANT` and `CONSTANTS`.
    pub stand_ins: Vec<StandIn<'a>>,
    pub expectation: RunExpectation,
    /// The marks of its comments that cannot be read.
    pub wrong_marks: Vec<WrongMark>,
}

/// A mark in a comment of a `.cfg` file that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WrongMark {
    pub kind: ModelFaultKind,
    pub line: usize,
    pub text: String,
}

/// The sections of a `.cfg` file that say something of the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Invariants,
    Steps,
    Constants,
    Other,
}

fn section(token: &Token) -> Option<Section> {
    let section: Section = match token.name()? {
        "INVARIANT" | "INVARIANTS" | "PROPERTY" | "PROPERTIES" => Section::Invariants,
        "SPECIFICATION" | "NEXT" => Section::Steps,
        "CONSTANT" | "CONSTANTS" => Section::Constants,
        "INIT" | "CONSTRAINT" | "CONSTRAINTS" | "ACTION_CONSTRAINT" | "ACTION_CONSTRAINTS"
        | "SYMMETRY" | "VIEW" | "CHECK_DEADLOCK" | "ALIAS" | "POSTCONDITION" => Section::Other,
        _ => return None,
    };
    Some(section)
}

impl<'a> Configuration<'a> {
    pub fn read(path: &'a str, text: &'a str) -> Configuration<'a> {
        let mut configuration: Configuration = Configuration {
            path,
            ..Configuration::default()
        };
        let mut current_section: Section = Section::Other;
        let file: TokenizedFile = tokenize(text);
        for comment_line in &file.comment_lines {
            configuration.read_mark(comment_line);
        }
        // The name before the last token, and the name before a `<-`.
        let mut preceding_name: Option<&str> = None;
        let mut replaced_name: Option<&str> = None;
        for token in file.tokens {
            if let Some(new_section) = section(&token) {
                current_section = new_section;
                preceding_name = None;
                replaced_name = None;
                continue;
            }
            if current_section == Section::Constants && token.is("<-") {
                replaced_name = preceding_name.take();
                continue;
            }
            preceding_name = token.name();
            let Some(name) = token.name() else {
                replaced_name = None;
                continue;
            };
            let configured_name: ConfiguredName = ConfiguredName {
                name,
                line: token.line,
            };
            match current_section {
                Section::Invariants => configuration.invariants.push(configured_name),
                Section::Steps => configuration.steps.push(configured_name),
                Section::Constants => {
                    if let Some(replaced) = replaced_name.take() {
                        configuration.stand_ins.push(StandIn {
                            name: replaced,
                            replacement_name: name,
                        });
                        preceding_name = None;
                    }
                }
                Section::Other => {}
            }
        }
        configuration
    }

    /// The only mark of a `.cfg` file is `@expected_to_fail`.
    fn read_mark(&mut self, comment_line: &CommentLine) {
        if comment_line.kind != CommentKind::Line || !comment_line.text.starts_with('@') {
            return;
        }
        let line: usize = comment_line.line;
        let (kind, text): (ModelFaultKind, String) = match Mark::read(comment_line.text, line) {
            Err(text) => (ModelFaultKind::UnknownMark, text),
            Ok(mark) if mark.kind != MarkKind::ExpectedToFail => (
                ModelFaultKind::MisplacedMark,
                format!("{} does not fit a .cfg file", mark.kind.written()),
            ),
            Ok(mark) => match mark.wrong_content() {
                Some(text) => (ModelFaultKind::UnknownMark, text),
                None => {
                    self.expectation = RunExpectation::Fails;
                    return;
                }
            },
        };
        self.wrong_marks.push(WrongMark { kind, line, text });
    }

    /// The name of its file, without the folder and the extension.
    pub fn file_name(&self) -> &'a str {
        let file_name: &str = self.path.rsplit('/').next().unwrap_or(self.path);
        file_name.strip_suffix(".cfg").unwrap_or(file_name)
    }
}
