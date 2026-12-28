-------------------------------- MODULE Library --------------------------------
(* A library that keeps its copies and its readers apart, each a collection. *)
EXTENDS Naturals, Sequences

CONSTANTS
    Texts

VARIABLES
    copies,         \* The books, each with its loans.
    readers,        \* Those who borrow.
    shelves,        \* The shelves, in the order they stand.
    catalogue       \* The one catalogue.

Reader == [key : Texts]

Shelf == [number : Nat]

Book == [isbn : Nat, shelfNumber : Nat]

Loan == [readerKey : Texts]

Copy == [book : Book, loans : SUBSET Loan]

Catalogue == [isbns : SUBSET Nat, books : SUBSET Book]

\* The values of a sequence.
\* @checking
Members(sequence) == {sequence[position] : position \in DOMAIN sequence}

Init == TRUE

Rest == UNCHANGED <<copies, readers, shelves, catalogue>>

Next == Rest

\* The shapes.
\* @invariant
TypeOk ==
    /\ copies \subseteq Copy
    /\ readers \subseteq Reader
    /\ shelves \in Seq(Shelf)
    /\ catalogue \in Catalogue

\* What the functions say.
Functions ==
    TRUE

\* What the test says.
\* @invariant
Stated ==
    TRUE
================================================================================
