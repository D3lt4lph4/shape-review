--------------------------- MODULE InvariantsOfShape ---------------------------
(* What must always be true of the shape of everything that is kept.           *)
EXTENDS Variables

\* What is kept always has the shape written in this model, and no two loans have the same id.
\* @invariant
TypeOk ==
    /\ lendingRule \in LendingRule
    /\ loans \subseteq Loan
    /\ \A loan, otherLoan \in loans : loan.id = otherLoan.id => loan = otherLoan
================================================================================
