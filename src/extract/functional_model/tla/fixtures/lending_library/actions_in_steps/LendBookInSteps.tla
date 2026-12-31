---------------------------- MODULE LendBookInSteps ----------------------------
(* Lending a book in two steps, the way a program does it: a caller looks, and *)
(* later inserts. Between the two, the other caller can lend the same book.    *)
EXTENDS LendingLibrary

CONSTANTS
    GuardIsOn,              \* TRUE: the insert itself refuses a book that is on loan.
    None                    \* No book.

VARIABLES
    \* How far each caller has got: "start", "looked", "inserted" or "refused".
    stage,
    \* The book each caller saw on no loan, or none before it looked.
    seenBook

\* The owner twice on the button that lends, or in two windows.
Callers == {"A", "B"}

\* The state the model starts in, and no caller has done anything.
InitInSteps ==
    /\ Init
    /\ stage = [caller \in Callers |-> "start"]
    /\ seenBook = [caller \in Callers |-> None]

\* The book is on no loan. The index of the database takes one loan for each book, so the insert of a second one is refused.
\* @guard
\* @code backend/crates/infrastructure/postgres/migrations/0002_loan.sql::one_loan_per_book
\* @code backend/crates/infrastructure/postgres/src/repositories/loans.rs::add
\* @test backend/crates/infrastructure/postgres/tests/loans.rs::of_two_loans_of_one_book_at_the_same_moment_one_is_added_and_the_other_refused
BookIsOnNoLoan(book) == \A loan \in loans : loan.book # book

\* Step 1: a caller looks, and sees that a book is on no loan.
Look(caller) ==
    /\ stage[caller] = "start"
    /\ \E book \in Books :
        /\ BookIsOnNoLoan(book)
        /\ seenBook' = [seenBook EXCEPT ![caller] = book]
    /\ stage' = [stage EXCEPT ![caller] = "looked"]
    /\ UNCHANGED vars

\* Step 2: the caller that looked inserts a loan of the book it saw.
Insert(caller) ==
    /\ stage[caller] = "looked"
    /\ GuardIsOn => BookIsOnNoLoan(seenBook[caller])     \* the guard, on the insert itself
    /\ \E newLoan \in Loan :
        /\ newLoan.book = seenBook[caller]
        /\ \A loan \in loans : loan.id # newLoan.id
        /\ loans' = loans \cup {newLoan}
    /\ stage' = [stage EXCEPT ![caller] = "inserted"]
    /\ UNCHANGED <<lendingRule, seenBook>>

\* Step 2, the other outcome: the guard is on and the book is on loan, so the insert is refused.
Refuse(caller) ==
    /\ stage[caller] = "looked"
    /\ GuardIsOn
    /\ ~BookIsOnNoLoan(seenBook[caller])
    /\ stage' = [stage EXCEPT ![caller] = "refused"]
    /\ UNCHANGED <<lendingRule, loans, seenBook>>

\* What else can happen before, between and after the steps of the callers.
ActionBetweenSteps ==
    /\ ChangeLendingRule \/ EndOldLoans
    /\ UNCHANGED <<stage, seenBook>>

NextInSteps ==
    \/ \E caller \in Callers : Look(caller) \/ Insert(caller) \/ Refuse(caller)
    \/ ActionBetweenSteps

SpecInSteps == InitInSteps /\ [][NextInSteps]_<<vars, stage, seenBook>>

\* Seen through the variables of the model, a step of a caller is the whole action LendBook, or changes nothing.
StepsAreLendBook == [][LendBook \/ ActionBetweenSteps]_vars
================================================================================
