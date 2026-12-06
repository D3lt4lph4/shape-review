//! From what the readers found to the graph file: comparing two snapshots ([`diff`]), then
//! the passes that say which project and module each class belongs to ([`projects`],
//! [`modules`]), what each call stack reaches ([`stacks`]) and what a reviewer should look at
//! first ([`findings`]); these four are the [`passes`]. [`build`] puts them together.

pub mod build;
pub mod diff;
pub mod findings;
pub mod library_roles;
pub mod modules;
pub mod passes;
pub mod projects;
pub mod stacks;
pub mod summary;
pub mod tables;
