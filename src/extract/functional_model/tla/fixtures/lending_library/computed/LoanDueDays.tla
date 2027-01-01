------------------------------ MODULE LoanDueDays ------------------------------
(* The day each loan is due, by the lending rule in force.                     *)
EXTENDS Variables

\* The last day the borrower may keep the book.
\* @code backend/crates/domain/src/computed/loan_due_days/due_day_of_loan.rs::due_day_of_loan
DueDayOfLoan(loan) == loan.dayLent + lendingRule.loanDayCount

\* For each loan, its book and the day it is due.
\* @code backend/crates/domain/src/computed/loan_due_days.rs::loan_due_days
\* @code backend/crates/application/src/use_cases/queries/loan_due_days.rs::loan_due_days
\* @served owner
LoanDueDays == {[loanId |-> loan.id, book |-> loan.book, dueDay |-> DueDayOfLoan(loan)] : loan \in loans}

\* The loans whose due day is past.
\* @code backend/crates/domain/src/computed/loan_due_days/old_loans.rs::old_loans
OldLoans(today) == {loan \in loans : DueDayOfLoan(loan) < today}
================================================================================
