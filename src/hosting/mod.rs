//! The world outside the program: other programs run with a time limit ([`proc`]), a git
//! repository ([`git`]), the settings file ([`settings`]), the platforms repositories live
//! on ([`platform`]), plain HTTP calls to a server named in the settings ([`web`]) and the
//! program's own PostgreSQL database ([`db`]).

pub mod db;
pub mod git;
pub mod platform;
pub mod proc;
pub mod settings;
pub mod web;
