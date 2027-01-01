//! The marks that name actors: `@actor` above an action, with who does it, and `@served` above a
//! variable or a state function, with who reads it.

use crate::extract::functional_model::element_kind::ElementKind;
use crate::extract::functional_model::tla::classification::ClassifiedStatements;
use crate::extract::functional_model::tla::mark::{Mark, MarkKind};
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId};

/// The kinds of element that a mark naming actors stands above, with that mark.
const NAMING_MARK_KINDS: [(ElementKind, MarkKind); 3] = [
    (ElementKind::Action, MarkKind::Actor),
    (ElementKind::Variable, MarkKind::Served),
    (ElementKind::StateFunction, MarkKind::Served),
];

pub struct NamingMark<'s> {
    /// The element it stands above.
    pub element_id: StatementId,
    pub mark: &'s Mark,
}

impl<'s> NamingMark<'s> {
    /// The names it gives, declared or not, each once.
    pub fn actor_names(&self) -> Vec<&'s str> {
        if self.mark.kind == MarkKind::Actor {
            return vec![self.mark.content.as_str()];
        }
        let mut actor_names: Vec<&str> = Vec::new();
        for actor_name in self.mark.content.split_whitespace() {
            if !actor_names.contains(&actor_name) {
                actor_names.push(actor_name);
            }
        }
        actor_names
    }
}

/// Those of all the models, in the order of the files. A mark on something it does not fit is left
/// out: it is reported as misplaced.
pub fn naming_marks<'s>(
    module_set: &'s ModuleSet,
    classified_statements: &ClassifiedStatements,
) -> Vec<NamingMark<'s>> {
    let mut naming_marks: Vec<NamingMark> = Vec::new();
    for (element_kind, mark_kind) in NAMING_MARK_KINDS {
        for element_id in classified_statements.elements_of(element_kind) {
            naming_marks.extend(
                module_set
                    .heading(element_id)
                    .comment
                    .marks_of(mark_kind)
                    .map(|mark: &Mark| NamingMark { element_id, mark }),
            );
        }
    }
    naming_marks.sort_by_key(|naming_mark: &NamingMark| {
        (naming_mark.element_id.module_index, naming_mark.mark.line)
    });
    naming_marks
}
