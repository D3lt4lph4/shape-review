//! The comment of a definition or a declaration: a sentence, then marks. And the assumptions, which
//! are comments of their own.

use super::mark::{Mark, MarkKind};
use super::token::CommentLine;

/// Something wrong on a line of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WrongLine {
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ElementComment {
    pub sentence: String,
    pub marks: Vec<Mark>,
}

impl ElementComment {
    /// Reads the lines of one comment; what is wrong in them goes to `wrong_lines`.
    pub fn read(comment_lines: &[CommentLine], wrong_lines: &mut Vec<WrongLine>) -> ElementComment {
        let mut sentence_lines: Vec<&str> = Vec::new();
        let mut marks: Vec<Mark> = Vec::new();
        let mut is_before_marks: bool = true;
        for comment_line in comment_lines {
            let line: usize = comment_line.line;
            if comment_line.text.starts_with('@') {
                is_before_marks = false;
                match Mark::read(comment_line.text, line) {
                    Ok(mark) => marks.push(mark),
                    Err(text) => wrong_lines.push(WrongLine { line, text }),
                }
            } else if is_before_marks {
                sentence_lines.push(comment_line.text);
            } else if !comment_line.text.is_empty() {
                match marks
                    .last_mut()
                    .filter(|mark: &&mut Mark| mark.kind.goes_on())
                {
                    Some(mark) => mark.content = format!("{} {}", mark.content, comment_line.text),
                    None => wrong_lines.push(WrongLine {
                        line,
                        text: format!(
                            "\"{}\" stands after a mark: a sentence comes before the marks",
                            comment_line.text
                        ),
                    }),
                }
            }
        }
        marks.retain(|mark: &Mark| match mark.wrong_content() {
            Some(text) => {
                wrong_lines.push(WrongLine {
                    line: mark.line,
                    text,
                });
                false
            }
            None => true,
        });
        ElementComment {
            sentence: one_sentence(&sentence_lines),
            marks,
        }
    }

    pub fn has_mark(&self, kind: MarkKind) -> bool {
        self.marks_of(kind).next().is_some()
    }

    pub fn marks_of(&self, kind: MarkKind) -> impl Iterator<Item = &Mark> {
        self.marks
            .iter()
            .filter(move |mark: &&Mark| mark.kind == kind)
    }
}

/// What a model takes for granted about the outside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AssumptionComment {
    pub comment: ElementComment,
    pub line: usize,
}

impl AssumptionComment {
    /// The name after its mark, when it has one.
    pub fn name(&self) -> Option<&str> {
        self.comment
            .marks_of(MarkKind::Assumption)
            .map(|mark: &Mark| mark.content.as_str())
            .find(|name: &&str| !name.is_empty())
    }
}

fn is_assumption_mark(comment_line: &CommentLine) -> bool {
    comment_line.text.split_whitespace().next() == Some(MarkKind::Assumption.written())
}

/// Takes the assumptions out of a run of comment lines: for each `@assumption`, the lines above it
/// up to an empty line or another mark, and the marks directly under it. Gives them with the lines
/// that are left; what is wrong in them goes to `wrong_lines`.
pub(super) fn take_assumptions<'a>(
    comment_lines: &[CommentLine<'a>],
    wrong_lines: &mut Vec<WrongLine>,
) -> (Vec<AssumptionComment>, Vec<CommentLine<'a>>) {
    let mut assumptions: Vec<AssumptionComment> = Vec::new();
    let mut other_lines: Vec<CommentLine> = Vec::new();
    let mut waiting_lines = comment_lines.iter().copied().peekable();
    while let Some(comment_line) = waiting_lines.next() {
        if !is_assumption_mark(&comment_line) {
            other_lines.push(comment_line);
            continue;
        }
        let first_index: usize = other_lines
            .iter()
            .rposition(|line: &CommentLine| line.text.is_empty() || line.text.starts_with('@'))
            .map_or(0, |index: usize| index + 1);
        let mut assumption_lines: Vec<CommentLine> = other_lines.split_off(first_index);
        let Some(first_line) = assumption_lines.first().map(|line: &CommentLine| line.line) else {
            // A mark without its sentence: left where it is, to be reported.
            other_lines.push(comment_line);
            continue;
        };
        assumption_lines.push(comment_line);
        while let Some(mark_line) = waiting_lines
            .next_if(|line: &CommentLine| line.text.starts_with('@') && !is_assumption_mark(line))
        {
            assumption_lines.push(mark_line);
        }
        assumptions.push(AssumptionComment {
            comment: ElementComment::read(&assumption_lines, wrong_lines),
            line: first_line,
        });
    }
    (assumptions, other_lines)
}

fn one_sentence(sentence_lines: &[&str]) -> String {
    sentence_lines
        .join(" ")
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
}
