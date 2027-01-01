------------------------------- MODULE LoanDesk --------------------------------
(* A desk that lends books: who does each action, and what a page may read.   *)
EXTENDS Naturals, FiniteSets

VARIABLES
    \* The books that are out.
    \* @served self_checkout librarian
    loans,
    \* How many loans were forgotten.
    forgotten

vars == <<loans, forgotten>>

\* How many books are out.
\* @served self_checkout
LoanCount == Cardinality(loans)

\* Whether nothing is out.
IsEmpty == LoanCount = 0

\* What could be asked of a page.
\* @served librarian
\* @state_function
\* @reads loans
CONSTANT LateLoans(_)

Init ==
    /\ loans = {}
    /\ forgotten = 0

\* A book goes out.
\* @actor self_checkout
\* @actor librarian
Lend ==
    /\ loans' = loans \cup {LoanCount + 1}
    /\ UNCHANGED forgotten

\* Every loan is dropped.
\* @actor clock
Forget ==
    /\ forgotten' = forgotten + LoanCount
    /\ loans' = {}

Next == Lend \/ Forget

Spec == Init /\ [][Next]_vars

\* Nothing is forgotten twice.
TypeOk == forgotten \in Nat /\ (IsEmpty \/ LateLoans(loans) = {})
================================================================================
