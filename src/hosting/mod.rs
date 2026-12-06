//! The world outside the program: other programs run with a time limit ([`proc`]), a git
//! repository ([`git`]), the settings file ([`settings`]) and the platforms repositories live
//! on ([`platform`]).

pub mod git;
pub mod platform;
pub mod proc;
pub mod settings;
