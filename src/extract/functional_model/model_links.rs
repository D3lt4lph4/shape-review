//! The links that start at an element of a functional model.

use crate::model::{Link, LinkKind, Node, Status};

/// Links in the order they are found, each once.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ModelLinks(Vec<Link>);

impl ModelLinks {
    /// Adds a link unless it is there already: a name may be written twice, and two references may
    /// lead to one class.
    pub fn add(&mut self, from: String, to: String, kind: LinkKind) {
        let link: Link = Link {
            from,
            to,
            kind,
            relations: vec![],
            calls: vec![],
            status: Status::Unchanged,
        };
        if !self.0.contains(&link) {
            self.0.push(link);
        }
    }

    /// Adds the links from each element to the classes its code references lead to.
    pub fn add_links_to_code(&mut self, nodes: &[Node]) {
        for node in nodes {
            for reference in node.code_references() {
                for class_id in &reference.classes {
                    self.add(
                        node.id().to_string(),
                        class_id.clone(),
                        LinkKind::ImplementedBy,
                    );
                }
            }
        }
    }

    pub fn into_links(self) -> Vec<Link> {
        self.0
    }
}
