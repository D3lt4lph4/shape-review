------------------------------ MODULE ReadingRoom ------------------------------
(* A reading room that lends books: what is served, and who changes what.     *)
EXTENDS Actors, Naturals

CONSTANT None

VARIABLES
    \* The hours the room is open.
    \* @served librarian gate
    openingHours,
    \* The books that are out.
    \* @served librarian
    bookLoans,
    \* How many visitors came.
    visitorCount

\* The hours of a day.
OpeningHours == [opensAt : Nat, closesAt : Nat]

\* A book that is out.
BookLoan == [id : Nat, isLate : BOOLEAN]

\* The loans that are late.
\* @served librarian
LateLoans == {bookLoan \in bookLoans : bookLoan.isLate}

\* Whether the room has hours.
HasHours == openingHours # None

Init ==
    /\ openingHours = None
    /\ bookLoans = {}
    /\ visitorCount = 0

\* The librarian sets the hours.
\* @actor librarian
ChangeHours == openingHours' \in OpeningHours /\ UNCHANGED <<bookLoans, visitorCount>>

\* The librarian lends a book, or the room does for one that was reserved.
\* @actor librarian
\* @actor clock
LendBook ==
    /\ \E bookLoan \in BookLoan : bookLoans' = bookLoans \cup {bookLoan}
    /\ UNCHANGED <<openingHours, visitorCount>>

\* The gate counts a visitor.
\* @actor gate
CountVisitor == visitorCount' = visitorCount + 1 /\ UNCHANGED <<openingHours, bookLoans>>

\* Every late loan is dropped.
\* @actor clock
ForgetLateLoans ==
    /\ bookLoans' = bookLoans \ LateLoans
    /\ UNCHANGED <<openingHours, visitorCount>>

Next == ChangeHours \/ LendBook \/ CountVisitor \/ ForgetLateLoans

\* What is kept has its shape.
\* @invariant
TypeOk ==
    /\ openingHours \in OpeningHours \cup {None}
    /\ bookLoans \subseteq BookLoan
    /\ visitorCount \in Nat
================================================================================
