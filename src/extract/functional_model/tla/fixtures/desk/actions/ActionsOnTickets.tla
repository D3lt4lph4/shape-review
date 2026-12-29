--------------------------- MODULE ActionsOnTickets ----------------------------
(* The ways the tickets change. *)
EXTENDS Variables

\* The clerk sells a ticket.
Sell ==
    /\ deskIsOpen
    /\ soldTickets' = soldTickets + 1
    /\ UNCHANGED deskIsOpen

\* The clerk takes a ticket back.
TakeBack ==
    /\ soldTickets > 0
    /\ soldTickets' = soldTickets - 1
    /\ UNCHANGED deskIsOpen
================================================================================
