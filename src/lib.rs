//! `shape`: reads a Java, Rust or Vue/TypeScript repository (or one that mixes them) at git
//! commits and describes its shape as a graph.
//!
//! The layers, bottom to top; each uses only the ones above it in this list:
//! - [`model`]: the languages and the graph file that is written as JSON,
//! - [`hosting`]: the world outside the program (git, other programs, the settings, the
//!   platforms),
//! - [`extract`] turns the files of a commit into an [`extract::Snapshot`] (classes, links,
//!   libraries),
//! - [`graph`] turns one snapshot, or two compared, into a graph ([`graph::build`]),
//! - [`review`] writes what the page reads: the graph of every branch not yet merged, with an
//!   index that lists them, for each repository followed; and manages which repositories and
//!   platforms are followed,
//! - [`service`] is the HTTP service `shape serve`: the page and the endpoints it calls.
//!
//! The command line (`src/cli`) is the binary, on top of them all.

pub mod extract;
pub mod graph;
pub mod hosting;
pub mod model;
pub mod review;
pub mod service;
