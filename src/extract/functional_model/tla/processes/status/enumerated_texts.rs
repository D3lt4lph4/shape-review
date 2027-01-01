//! The texts of a closed list: `{"opened", "closed"}`, or the name of a definition that is one.

use crate::extract::functional_model::tla::expression::Expression;
use crate::extract::functional_model::tla::expression_reader::body_expression;
use crate::extract::functional_model::tla::module_set::{ModuleSet, StatementId};

/// The texts of the set that an expression of this module writes, each once, in the order they are
/// written; `None` for anything but an enumeration of texts alone.
pub fn enumerated_texts<'a>(
    module_set: &ModuleSet<'a>,
    module_index: usize,
    set: &Expression<'a>,
) -> Option<Vec<&'a str>> {
    texts_of_set(module_set, module_index, set, &mut Vec::new())
}

fn texts_of_set<'a>(
    module_set: &ModuleSet<'a>,
    module_index: usize,
    set: &Expression<'a>,
    followed_ids: &mut Vec<StatementId>,
) -> Option<Vec<&'a str>> {
    match set {
        Expression::Enumeration(members) => {
            let mut texts: Vec<&str> = Vec::new();
            for member in members {
                let Expression::Text(text) = member else {
                    return None;
                };
                if !texts.contains(text) {
                    texts.push(text);
                }
            }
            Some(texts)
        }
        Expression::Name(name) => {
            let id: StatementId = module_set.find(module_index, name.written)?;
            if module_set.heading(id).parameter_count > 0 || followed_ids.contains(&id) {
                return None;
            }
            followed_ids.push(id);
            let body: Expression = body_expression(module_set.definition(id)?)?;
            texts_of_set(module_set, id.module_index, &body, followed_ids)
        }
        _ => None,
    }
}
