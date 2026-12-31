//! The HTTP contract that follows from a model, on a reading room (`fixtures/reading_room/`), on the
//! lending library that the Python tool reads too (`fixtures/lending_library/`) and on a tool shed
//! whose elements share routes (`fixtures/tool_shed/`).

mod aggregates;
mod agreement_with_python_tool;
mod faults;
mod routes;
mod warnings;

use super::model_of;
use crate::model::{HttpContract, HttpContractFault, HttpMethod, HttpRoute};

/// The room, with the line endings the tests write, however git checked it out.
fn reading_room() -> String {
    include_str!("../fixtures/reading_room/ReadingRoom.tla").replace("\r\n", "\n")
}

fn actors_of_reading_room() -> String {
    include_str!("../fixtures/reading_room/actors/Actors.tla").replace("\r\n", "\n")
}

/// The contract of these two modules of the room.
fn http_contract_of(module: &str, actors_module: &str) -> HttpContract {
    model_of(
        &[
            ("ReadingRoom.tla", module),
            ("actors/Actors.tla", actors_module),
        ],
        &[],
    )
    .http_contract
    .expect("the room is a model")
}

/// `text` with `written`, which it holds once, replaced by `replacement`.
fn replaced(text: &str, written: &str, replacement: &str) -> String {
    assert_eq!(text.matches(written).count(), 1, "{written} is there once");
    text.replace(written, replacement)
}

/// The contract of the room with `written` replaced by `replacement`.
fn http_contract_with(written: &str, replacement: &str) -> HttpContract {
    http_contract_of(
        &replaced(&reading_room(), written, replacement),
        &actors_of_reading_room(),
    )
}

/// The routes that come from an element, each as its method and its address.
fn routes_from<'c>(
    http_contract: &'c HttpContract,
    element_id: &str,
) -> Vec<(HttpMethod, &'c str)> {
    http_contract
        .routes
        .iter()
        .filter(|route: &&HttpRoute| route.element_id == element_id)
        .map(|route: &HttpRoute| (route.method, route.address.as_str()))
        .collect()
}

/// Each fault as `file:line text`, without the folder of the file.
fn written_faults(http_contract: &HttpContract) -> Vec<String> {
    http_contract
        .faults
        .iter()
        .map(|fault: &HttpContractFault| {
            format!(
                "{}:{} {}",
                fault.place.file.replace("model/tla/", ""),
                fault.place.line,
                fault.text
            )
        })
        .collect()
}
