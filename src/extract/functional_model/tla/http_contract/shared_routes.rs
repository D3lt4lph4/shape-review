//! The routes that several elements give: one method at one address with one query, which cannot do
//! what each of them says. It is a warning, not a fault: the convention has no way yet to tell such
//! elements apart. The actions that change one member of one collection share their route by design:
//! what is sent says which fields change.

use crate::extract::functional_model::tla::module_set::StatementId;
use crate::model::{HttpContractWarning, HttpContractWarningKind, HttpMethod, HttpRoute};
use std::collections::{BTreeMap, BTreeSet};

/// One warning for each request of several routes. `routes` are in the order of the contract, which
/// puts those of one request side by side. The first map writes each element as its kind and its name,
/// by its id; the second has the variables that each action changes, by the id of the action.
pub fn warnings_of_shared_routes(
    routes: &[HttpRoute],
    written_element_by_id: &BTreeMap<String, String>,
    changed_ids_by_action: &BTreeMap<String, BTreeSet<StatementId>>,
) -> Vec<HttpContractWarning> {
    routes
        .chunk_by(|one: &HttpRoute, next: &HttpRoute| one.has_same_request(next))
        .filter(|same_routes: &&[HttpRoute]| {
            same_routes.len() > 1 && !change_one_collection(same_routes, changed_ids_by_action)
        })
        .map(|same_routes: &[HttpRoute]| {
            let written_elements: Vec<&str> = same_routes
                .iter()
                .map(|route: &HttpRoute| written_element_by_id[&route.element_id].as_str())
                .collect();
            HttpContractWarning {
                kind: HttpContractWarningKind::SharedRoute,
                text: format!(
                    "{}: {} give the same route; the convention cannot tell them apart yet",
                    same_routes[0].written_request(),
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

/// Whether all of them change one member of the same collection. Two collections may have the same
/// address when they are in two models.
fn change_one_collection(
    same_routes: &[HttpRoute],
    changed_ids_by_action: &BTreeMap<String, BTreeSet<StatementId>>,
) -> bool {
    let changed_ids =
        |route: &HttpRoute| -> &BTreeSet<StatementId> { &changed_ids_by_action[&route.element_id] };
    same_routes.iter().all(|route: &HttpRoute| {
        route.method == HttpMethod::Patch && changed_ids(route) == changed_ids(&same_routes[0])
    })
}

/// `one, another and a third`.
fn in_one_phrase(written_elements: &[&str]) -> String {
    match written_elements {
        [] => String::new(),
        [only] => only.to_string(),
        [first_ones @ .., last] => format!("{} and {last}", first_ones.join(", ")),
    }
}
