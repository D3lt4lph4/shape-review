-------------------------------- MODULE Actions --------------------------------
(* The ways the state changes.                                                 *)
EXTENDS ActionsOnLendingRule, ActionsOnLoans

\* The first lending rule is in force, and nothing is lent.
Init ==
    /\ lendingRule = [loanDayCount |-> FirstLoanDayCount]
    /\ loans = {}

\* The only ways the state changes.
Next ==
    \/ ChangeLendingRule
    \/ LendBook
    \/ EndOldLoans

Spec == Init /\ [][Next]_vars
================================================================================
