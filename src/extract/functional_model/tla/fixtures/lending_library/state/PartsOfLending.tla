---------------------------- MODULE PartsOfLending -----------------------------
(* The shapes of what the library keeps. A day is a number of days since any   *)
(* fixed one.                                                                  *)
EXTENDS Naturals

CONSTANTS
    Books,                  \* The books of the library, each told by its title: there is one copy of each. A title is not blank, and the spaces around it do not count.
    Borrowers,              \* The people who can borrow, each told by a name: it is not blank, and the spaces around it do not count.
    LongestLoanDayCount,    \* The most days the owner can let a loan last.
    FirstLoanDayCount       \* How many days a loan lasts until the owner says otherwise.

ASSUME FirstLoanDayCount \in 1..LongestLoanDayCount

\* How many days a loan lasts: one day at least.
\* @code backend/crates/domain/src/aggregates/lending_rule.rs::LendingRule
LendingRule == [loanDayCount : 1..LongestLoanDayCount]

\* One book lent to one borrower, since a day.
\* @code backend/crates/domain/src/aggregates/loan.rs::Loan
Loan == [id : Nat, book : Books, borrower : Borrowers, dayLent : Nat]
================================================================================
