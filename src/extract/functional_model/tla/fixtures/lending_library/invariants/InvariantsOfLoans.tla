--------------------------- MODULE InvariantsOfLoans ---------------------------
(* What must always be true of the loans.                                      *)
EXTENDS LoanDueDays

\* No book has two due days, for no book is on two loans at once.
\* @invariant
\* @test backend/crates/infrastructure/postgres/tests/loans.rs::no_book_has_two_due_days_after_it_is_lent_twice
NoBookHasTwoDueDays ==
    \A loanDueDay, otherLoanDueDay \in LoanDueDays :
        loanDueDay.book = otherLoanDueDay.book => loanDueDay = otherLoanDueDay
================================================================================
