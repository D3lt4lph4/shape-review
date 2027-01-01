//! The kinds of fault that keep the HTTP contract from being told.

use crate::model::ModelFaultKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HttpContractFaultKind {
    /// An action that does not say who does it, whether or not the model names actors elsewhere.
    ActionWithoutActor,
    /// A mark of the HTTP contract on something that is in no model.
    MarkOutsideModels,
    /// A variable that is neither one aggregate nor a collection of aggregates of one kind.
    VariableWithoutAggregate,
    /// An action of a person or a service that changes no variable, or several.
    ActionNotOnOneVariable,
    /// A served state function that gives one record per member of a collection that is not served.
    JoinsUnservedCollection,
    /// A served state function that gives one record per member of a collection, and that somebody
    /// reads who does not read the collection.
    JoinedForOtherReaders,
    /// A fault of the model itself, in who does its actions or in what it serves. The graph writes the
    /// kind that it has there.
    #[serde(untagged)]
    FaultOfModel(ModelFaultKind),
}

#[cfg(test)]
mod tests {
    use super::HttpContractFaultKind;
    use crate::model::ModelFaultKind;
    use serde_json::{json, Value};

    #[test]
    fn every_kind_is_written_as_one_word_and_read_back() {
        let kinds_as_written: [(HttpContractFaultKind, &str); 5] = [
            (
                HttpContractFaultKind::ActionWithoutActor,
                "actionWithoutActor",
            ),
            (
                HttpContractFaultKind::ActionNotOnOneVariable,
                "actionNotOnOneVariable",
            ),
            (
                HttpContractFaultKind::JoinsUnservedCollection,
                "joinsUnservedCollection",
            ),
            (
                HttpContractFaultKind::JoinedForOtherReaders,
                "joinedForOtherReaders",
            ),
            (
                HttpContractFaultKind::FaultOfModel(ModelFaultKind::UndeclaredActor),
                "undeclaredActor",
            ),
        ];
        for (kind, written) in kinds_as_written {
            let written_kind: Value = serde_json::to_value(kind).expect("serialises");
            assert_eq!(written_kind, json!(written));
            let read_kind: HttpContractFaultKind =
                serde_json::from_value(written_kind).expect("reads back");
            assert_eq!(read_kind, kind);
        }
    }
}
