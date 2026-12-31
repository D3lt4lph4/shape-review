---------------------------- MODULE ActionsOnLoans -----------------------------
(* The ways the loans change.                                                  *)
EXTENDS LoanDueDays

\* The owner lends a book to a borrower: a loan is added, with an id no other loan has and the day it is. The book is on no loan.
\* @code backend/crates/application/src/use_cases/commands/loans/lend_book.rs::lend_book
\* @code backend/crates/infrastructure/postgres/src/repositories/loans.rs::add
\* @actor owner
LendBook ==
    /\ \E newLoan \in Loan :
        /\ \A loan \in loans : loan.book # newLoan.book
        /\ \A loan \in loans : loan.id # newLoan.id
        /\ loans' = loans \cup {newLoan}
    /\ UNCHANGED lendingRule

\* The program, at its start and then once a day, removes every loan whose due day is past. With no such loan, nothing changes.
\* @code backend/crates/application/src/use_cases/commands/loans/end_old_loans.rs::end_old_loans
\* @code backend/crates/application/src/use_cases/processes/end_old_loans_day_after_day.rs::end_old_loans_day_after_day
\* @code backend/crates/interface/src/jobs/daily_end_of_old_loans.rs::start_daily_end_of_old_loans
\* @code backend/crates/infrastructure/postgres/src/repositories/loans.rs::remove
\* @actor program
\* @one_step It has no condition that could become false. The loans it removes are worked out from the lending rule, and the statement that removes them does so only while that rule is in force.
EndOldLoans ==
    /\ \E today \in Nat : loans' = loans \ OldLoans(today)
    /\ UNCHANGED lendingRule
================================================================================
