------------------------------ MODULE SellInSteps ------------------------------
(* Selling a ticket in two steps. *)
EXTENDS Desk

CONSTANT GuardIsOn      \* TRUE: the change itself refuses.

VARIABLE stage          \* How far each caller has got.

Callers == {"A", "B"}

InitInSteps == Init /\ stage = [caller \in Callers |-> "start"]

\* The desk is still open.
\* @guard
\* @covered_by OnlyOneClerkWorks The clerk who sells is the one
\* who closes.
SellIsAllowed == deskIsOpen

Look(caller) ==
    /\ stage[caller] = "start"
    /\ SellIsAllowed
    /\ stage' = [stage EXCEPT ![caller] = "looked"]
    /\ UNCHANGED vars

Act(caller) ==
    /\ stage[caller] = "looked"
    /\ GuardIsOn => SellIsAllowed
    /\ soldTickets' = soldTickets + 1
    /\ stage' = [stage EXCEPT ![caller] = "acted"]
    /\ UNCHANGED deskIsOpen

ActionBetweenSteps == Close /\ UNCHANGED stage

NextInSteps == ActionBetweenSteps \/ \E caller \in Callers : Look(caller) \/ Act(caller)

SpecInSteps == InitInSteps /\ [][NextInSteps]_<<vars, stage>>

\* The steps are the action.
StepsAreSell == [][Sell \/ ActionBetweenSteps]_vars
================================================================================
