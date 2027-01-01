------------------------------- MODULE Variables -------------------------------
(* What the library keeps, and what is taken for granted about the outside.    *)
EXTENDS PartsOfLending

VARIABLES
    \* The lending rule in force. It holds for every loan, those that began under another rule included.
    \* @code backend/crates/infrastructure/postgres/migrations/0001_lending_rule.sql::lending_rule
    \* @code backend/crates/application/src/use_cases/queries/lending_rule.rs::lending_rule
    \* @served owner
    lendingRule,
    \* The loans that last: a loan that ended is not kept.
    \* @code backend/crates/infrastructure/postgres/migrations/0002_loan.sql::loan
    \* @code backend/crates/application/src/use_cases/queries/loan.rs::loan
    \* @served owner
    loans

vars == <<lendingRule, loans>>

--------------------------------------------------------------------------------
(* What is taken for granted about the outside *)

\* The database returns what was saved, and only this program writes to it.
\* @assumption

\* The clock does not go backwards. A day begins at midnight UTC.
\* @assumption
================================================================================
