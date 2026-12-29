------------------------- MODULE WhatEventuallyHappens -------------------------
(* What must happen sooner or later. *)
EXTENDS Variables

\* A desk that is open is closed one day.
\* @eventually
\* @test tests/desk.rs::the_desk_is_closed_at_night
DeskIsClosed == deskIsOpen ~> ~deskIsOpen

\* A run lists it, and it says how things are at every moment.
TicketsAreCounted == soldTickets \in Nat
================================================================================
