//! Which methods carry their lines as written in the graph file.

use crate::model::{Node, Status};

/// Which methods carry their source text in the graph file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceMode {
    /// Every method, unchanged ones too: for a snapshot that should hold all the code.
    All,
    /// Only the methods the branch adds, changes or removes.
    #[default]
    Changed,
    /// None.
    None,
}

impl SourceMode {
    /// The mode called `name` (`all`, `changed`, `none`).
    pub fn from_name(name: &str) -> Option<SourceMode> {
        match name {
            "all" => Some(SourceMode::All),
            "changed" => Some(SourceMode::Changed),
            "none" => Some(SourceMode::None),
            _ => None,
        }
    }

    /// The name, as typed on the command line and written in a merge request index.
    pub fn name(self) -> &'static str {
        match self {
            SourceMode::All => "all",
            SourceMode::Changed => "changed",
            SourceMode::None => "none",
        }
    }
}

/// Drops the source text of the methods that `mode` leaves out. A method's source is kept
/// only when it has some (an empty text says nothing).
pub fn keep_sources(nodes: &mut [Node], mode: SourceMode) {
    for node in nodes {
        let Node::Class { methods, .. } = node else {
            continue;
        };
        for m in methods {
            let keep = match mode {
                SourceMode::All => true,
                SourceMode::Changed => m.status != Status::Unchanged,
                SourceMode::None => false,
            };
            if !keep || m.source.as_deref().is_some_and(str::is_empty) {
                m.source = None;
                m.source_before = None;
            }
        }
    }
}
