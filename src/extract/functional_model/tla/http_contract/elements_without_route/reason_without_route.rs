//! Why an element of a model has no route.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasonWithoutRoute {
    /// A state function without `@served`.
    NotServed,
    /// An action that only the program itself does.
    DoneByProgramOnly,
}
