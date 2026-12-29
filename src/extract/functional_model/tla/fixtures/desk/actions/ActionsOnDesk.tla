----------------------------- MODULE ActionsOnDesk -----------------------------
(* The ways the desk changes. *)
EXTENDS Variables

\* The clerk opens the desk.
Open ==
    /\ ~deskIsOpen
    /\ deskIsOpen' = TRUE
    /\ UNCHANGED soldTickets

\* The clerk closes the desk for good.
\* @one_step Nobody else closes the desk,
\* so it stays open until then.
Close ==
    /\ deskIsOpen
    /\ deskIsOpen' = FALSE
    /\ UNCHANGED soldTickets
================================================================================
