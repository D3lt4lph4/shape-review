-------------------------------- MODULE Actions --------------------------------
(* The ways the state changes. *)
EXTENDS ActionsOnDesk, ActionsOnTickets

Init == deskIsOpen = FALSE /\ soldTickets = 0

Next == Open \/ Close \/ Sell \/ TakeBack

Spec == Init /\ [][Next]_vars
================================================================================
