//! The world outside the program: other programs run with a time limit ([`proc`]), a git
//! repository ([`git`]), the settings file ([`settings`]), the platforms repositories live
//! on ([`platform`]) and plain HTTP calls to a server named in the settings ([`web`]).

pub mod git;
pub mod platform;
pub mod proc;
pub mod settings;
pub mod web;
