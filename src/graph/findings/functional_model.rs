//! Findings about the functional model: a model file that is refused, what the reader of the TLA+
//! files does not classify, code the model names that is not there, and an invariant that no test
//! states.

use super::words::{capped, plural};
use super::View;
use crate::extract::functional_model::model_file::MODEL_FILE_PATH;
use crate::model::{
    CodeMatch, CodeReference, Evidence, Finding, FindingKind, Invariant, ModelFault, ModelRefusal,
    Node, RefusedCommit, Spot, Status, TestReference,
};

impl View<'_> {
    /// Why the model file cannot be read.
    pub(super) fn refused_model_file(&self) -> Option<Finding> {
        let refusal: &ModelRefusal = self.graph.model_refusal.as_ref()?;
        let text: String = match refusal.commit {
            RefusedCommit::Head => {
                format!("{MODEL_FILE_PATH} is refused, so the model is not shown.")
            }
            RefusedCommit::Base => format!(
                "{MODEL_FILE_PATH} is refused at the base, so what changed in the model is not shown."
            ),
        };
        let evidence: Vec<Evidence> = refusal
            .reasons
            .iter()
            .map(|reason: &String| Evidence {
                text: reason.clone(),
                spot: Spot::default(),
            })
            .collect();
        Some(Finding {
            kind: FindingKind::ModelRefused,
            text,
            spot: Spot::default(),
            evidence: capped(evidence),
        })
    }

    /// What the reader of the TLA+ files reports instead of guessing. Every line is kept, however
    /// many: what is left out here is nowhere else.
    pub(super) fn unclassified_model(&self) -> Option<Finding> {
        let faults: &[ModelFault] = &self.graph.model_faults;
        if faults.is_empty() {
            return None;
        }
        let evidence: Vec<Evidence> = faults
            .iter()
            .map(|fault: &ModelFault| Evidence {
                text: format!("{}:{}: {}", fault.place.file, fault.place.line, fault.text),
                spot: Spot::default(),
            })
            .collect();
        Some(Finding {
            kind: FindingKind::ModelUnclassified,
            text: format!(
                "The TLA+ model holds {} that could not be classified.",
                plural(faults.len(), "thing", "things")
            ),
            spot: Spot::default(),
            evidence,
        })
    }

    /// Code and test references of the model that lead nowhere at head, whoever broke them.
    pub(super) fn missing_code(&self) -> Option<Finding> {
        let mut evidence: Vec<Evidence> = Vec::new();
        for node in &self.graph.nodes {
            if node.status() == Status::Removed {
                continue;
            }
            for (reference, code_match) in references_of(node) {
                if !code_match.exists() {
                    evidence.push(Evidence {
                        text: format!("{}: {}", node.name(), code_match.what_is_missing(reference)),
                        spot: element_spot(node),
                    });
                }
            }
        }
        let first_spot: Spot = evidence.first()?.spot.clone();
        Some(Finding {
            kind: FindingKind::ModelCodeMissing,
            text: format!(
                "The model names code that does not exist ({}).",
                plural(evidence.len(), "reference", "references")
            ),
            spot: first_spot,
            evidence: capped(evidence),
        })
    }

    /// Invariants that no test states: in a comparison, only those the branch adds or changes.
    pub(super) fn invariants_without_test(&self) -> Option<Finding> {
        let compares: bool = self.graph.base.is_some();
        let mut evidence: Vec<Evidence> = Vec::new();
        for node in &self.graph.nodes {
            let Node::Invariant(invariant) = node else {
                continue;
            };
            let concerned: bool = match invariant.element.status {
                Status::Removed => false,
                Status::Unchanged => !compares,
                Status::Added | Status::Changed => true,
            };
            if concerned && invariant.stated_by.is_empty() {
                evidence.push(Evidence {
                    text: sentence_of(invariant),
                    spot: element_spot(node),
                });
            }
        }
        let first_spot: Spot = evidence.first()?.spot.clone();
        Some(Finding {
            kind: FindingKind::InvariantWithoutTest,
            text: format!(
                "No test states {}.",
                plural(evidence.len(), "invariant", "invariants")
            ),
            spot: first_spot,
            evidence: capped(evidence),
        })
    }
}

fn sentence_of(invariant: &Invariant) -> String {
    format!("{}: {}", invariant.element.name, invariant.element.sentence)
}

fn element_spot(node: &Node) -> Spot {
    Spot {
        element: Some(node.id().to_string()),
        ..Spot::default()
    }
}

/// The references of an element to its code, then to its tests, with what each leads to.
fn references_of(node: &Node) -> Vec<(&str, CodeMatch)> {
    let mut references: Vec<(&str, CodeMatch)> = node
        .code_references()
        .iter()
        .map(|code: &CodeReference| (code.reference.as_str(), code.code_match))
        .collect();
    if let Node::Invariant(invariant) = node {
        references.extend(
            invariant
                .stated_by
                .iter()
                .map(|test: &TestReference| (test.reference.as_str(), test.test_match)),
        );
    }
    references
}
