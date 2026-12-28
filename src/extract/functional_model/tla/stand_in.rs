//! A `Name <- Other` line of a `.cfg` file: TLC runs `Other` wherever the model says `Name`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StandIn<'a> {
    /// What is replaced.
    pub name: &'a str,
    pub replacement_name: &'a str,
}
