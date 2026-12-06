//! The world outside the program: other programs run with a time limit ([`proc`]), a git
//! repository ([`git`]), the settings file ([`settings`]), the platforms repositories live
//! on ([`platform`]), plain HTTP calls to a server named in the settings ([`web`]), the
//! program's own PostgreSQL database ([`db`]) and the key that seals the secrets kept there
//! ([`secrets`]).

pub mod db;
pub mod git;
pub mod platform;
pub mod proc;
pub mod secrets;
pub mod settings;
pub mod web;
