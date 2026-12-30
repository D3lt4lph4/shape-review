//! The comment lines that declare an actor: `@person`, `@service` or `@program`, its name, and a
//! sentence saying what it is.

use crate::extract::functional_model::tla::mark::{Mark, MarkKind};
use crate::extract::functional_model::tla::token::CommentLine;
use crate::model::ActorKind;

/// The kind of the actor that a mark declares; `None` for a mark that declares none.
fn declared_kind(mark_kind: MarkKind) -> Option<ActorKind> {
    match mark_kind {
        MarkKind::Person => Some(ActorKind::Person),
        MarkKind::Service => Some(ActorKind::Service),
        MarkKind::Program => Some(ActorKind::Program),
        _ => None,
    }
}

/// The declaration of an actor, as its comment lines write it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorDeclaration {
    pub kind: ActorKind,
    /// The mark that says the kind, with the name and the sentence after it.
    pub mark: Mark,
}

impl ActorDeclaration {
    /// The declaration that starts on a comment line, if one does.
    fn starting_on(comment_line: &CommentLine) -> Option<ActorDeclaration> {
        if !comment_line.text.starts_with('@') {
            return None;
        }
        // A mark that does not exist is reported with the comment it stands in.
        let mark: Mark = Mark::read(comment_line.text, comment_line.line).ok()?;
        let kind: ActorKind = declared_kind(mark.kind)?;
        Some(ActorDeclaration { kind, mark })
    }

    /// The name of the actor; `None` when what follows the mark does not start with a name.
    pub fn name(&self) -> Option<&str> {
        self.mark
            .content
            .split_whitespace()
            .next()
            .filter(|word: &&str| {
                word.chars()
                    .all(|sign: char| sign.is_ascii_alphanumeric() || sign == '_')
            })
    }

    /// What the actor is; empty when the declaration does not say.
    pub fn sentence(&self) -> &str {
        self.mark
            .name_and_reason()
            .map_or("", |(_, sentence): (&str, &str)| sentence.trim())
    }
}

/// Takes the declarations of actors out of a run of comment lines, each with the lines that go on
/// with it. An empty line stays in place of each line taken, so that the lines around it still belong
/// to the same element.
pub fn take_actor_declarations<'a>(
    comment_lines: &[CommentLine<'a>],
) -> (Vec<ActorDeclaration>, Vec<CommentLine<'a>>) {
    let mut declarations: Vec<ActorDeclaration> = Vec::new();
    let mut lines_left: Vec<CommentLine> = Vec::new();
    let mut is_in_declaration: bool = false;
    for comment_line in comment_lines {
        if let Some(declaration) = ActorDeclaration::starting_on(comment_line) {
            declarations.push(declaration);
            is_in_declaration = true;
        } else if comment_line.text.is_empty() || comment_line.text.starts_with('@') {
            is_in_declaration = false;
        } else if is_in_declaration {
            if let Some(declaration) = declarations.last_mut() {
                let mark: &mut Mark = &mut declaration.mark;
                mark.content = format!("{} {}", mark.content, comment_line.text);
            }
        }
        lines_left.push(if is_in_declaration {
            CommentLine {
                text: "",
                ..*comment_line
            }
        } else {
            *comment_line
        });
    }
    (declarations, lines_left)
}
