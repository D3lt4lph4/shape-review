--------------------------- MODULE InvariantsOfStock ---------------------------
(* What always holds of the stock. *)
EXTENDS Variables

\* Everything has its shape.
TypeOk == stock \in Stock /\ queue \in Queue

\* Every newspaper lies on a shelf of the kiosk.
\* @invariant
\* @test tests/stock.rs::every_newspaper_lies_on_a_shelf
NewspapersLieOnShelves ==
    \A newspaper \in stock.newspapers :
        \E shelf \in stock.shelves : shelf.label = newspaper.shelfLabel
================================================================================
