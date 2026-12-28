----------------------------- MODULE PartsOfKiosk ------------------------------
(* What the kiosk is made of. *)
EXTENDS Naturals, Sequences

CONSTANT Texts

\* A newspaper, and the shelf it lies on.
Newspaper == [title : Texts, shelfLabel : Texts]

\* A shelf of the kiosk.
Shelf == [label : Texts, width : Nat]

\* Somebody who waits.
Customer == [wantedTitles : SUBSET Texts]

\* What the kiosk has.
Stock == [newspapers : SUBSET Newspaper, shelves : SUBSET Shelf]

\* Who waits.
Queue == [customers : Seq(Customer)]
================================================================================
