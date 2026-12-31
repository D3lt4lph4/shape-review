------------------------- MODULE ActionsOnLendingRule --------------------------
(* The way the lending rule changes.                                           *)
EXTENDS Variables

\* The owner says how many days a loan lasts, at least one and at most `LongestLoanDayCount`. The due day of every loan moves with it.
\* @code backend/crates/application/src/use_cases/commands/lending_rule/change_lending_rule.rs::change_lending_rule
\* @actor owner
ChangeLendingRule ==
    /\ lendingRule' \in LendingRule
    /\ UNCHANGED loans
================================================================================
