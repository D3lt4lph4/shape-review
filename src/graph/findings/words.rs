//! The wording the findings share: lists, plurals, and the cap on evidence lines.

use super::MAX_EVIDENCE;
use crate::model::{Evidence, Spot};
use std::collections::HashMap;

/// At most [`MAX_EVIDENCE`] lines, the rest counted in a last one.
pub(super) fn capped(mut lines: Vec<Evidence>) -> Vec<Evidence> {
    if lines.len() > MAX_EVIDENCE {
        let rest = lines.len() - (MAX_EVIDENCE - 1);
        lines.truncate(MAX_EVIDENCE - 1);
        lines.push(Evidence {
            text: format!("and {rest} more"),
            spot: Spot::default(),
        });
    }
    lines
}

/// "a", "a and b", "a, b and c".
pub(super) fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Like [`list`], with at most four items and a count of the rest.
pub(super) fn short_list(items: &[String]) -> String {
    if items.len() <= 4 {
        return list(items);
    }
    let mut shown: Vec<String> = items[..3].to_vec();
    shown.push(format!("{} more", items.len() - 3));
    list(&shown)
}

pub(super) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(super) fn number_word(n: usize) -> String {
    match n {
        2 => "Two".into(),
        3 => "Three".into(),
        4 => "Four".into(),
        n => n.to_string(),
    }
}

/// A sentence that starts with "the page ..." starts with a capital; one that starts with a name
/// from the code keeps the name as written.
pub(super) fn capitalise(text: &str) -> String {
    match text.strip_prefix("the ") {
        Some(rest) => format!("The {rest}"),
        None => text.to_string(),
    }
}

pub(super) fn sorted<K: Ord, V>(map: &HashMap<K, V>) -> Vec<(&K, &V)> {
    let mut all: Vec<(&K, &V)> = map.iter().collect();
    all.sort_by(|a, b| a.0.cmp(b.0));
    all
}
