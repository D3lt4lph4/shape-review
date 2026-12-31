//! The routes that several elements give: one method at one address, which cannot do what each of them
//! says. It is a warning, not a fault: the convention has no way yet to tell such elements apart.

use crate::model::{HttpContractWarning, HttpContractWarningKind, HttpRoute};
use std::collections::BTreeMap;

/// One warning for each method and address of several routes. `routes` are in the order of the
/// contract, which puts those of one method and address side by side. The map writes each element as
/// its kind and its name, by its id.
pub fn warnings_of_shared_routes(
    routes: &[HttpRoute],
    written_element_by_id: &BTreeMap<String, String>,
) -> Vec<HttpContractWarning> {
    routes
        .chunk_by(|one: &HttpRoute, next: &HttpRoute| {
            one.method == next.method && one.address == next.address
        })
        .filter(|same_routes: &&[HttpRoute]| same_routes.len() > 1)
        .map(|same_routes: &[HttpRoute]| {
            let written_elements: Vec<&str> = same_routes
                .iter()
                .map(|route: &HttpRoute| written_element_by_id[&route.element_id].as_str())
                .collect();
            HttpContractWarning {
                kind: HttpContractWarningKind::SharedRoute,
                text: format!(
                    "{} {}: {} give the same route; the convention cannot tell them apart yet",
                    same_routes[0].method.written(),
                    same_routes[0].address,
                    in_one_phrase(&written_elements)
                ),
                element_ids: same_routes
                    .iter()
                    .map(|route: &HttpRoute| route.element_id.clone())
                    .collect(),
            }
        })
        .collect()
}

/// `one, another and a third`.
fn in_one_phrase(written_elements: &[&str]) -> String {
    match written_elements {
        [] => String::new(),
        [only] => only.to_string(),
        [first_ones @ .., last] => format!("{} and {last}", first_ones.join(", ")),
    }
}
