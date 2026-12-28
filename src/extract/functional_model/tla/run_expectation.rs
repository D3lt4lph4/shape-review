//! What the run of a `.cfg` file is expected to end in.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum RunExpectation {
    /// Every invariant it lists holds.
    #[default]
    Passes,
    /// One is violated, on purpose: the file is marked `@expected_to_fail`.
    Fails,
}
