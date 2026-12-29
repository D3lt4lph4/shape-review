---------------------------- MODULE TakeBackInSteps ----------------------------
(* Taking a ticket back in two steps. *)
EXTENDS Desk

CONSTANT GuardIsOn      \* TRUE: the change itself refuses.

VARIABLE stage          \* How far each caller has got.

Callers == {"A", "B"}

InitInSteps == Init /\ stage = [caller \in Callers |-> "start"]

\* A ticket is still sold.
\* @guard
\* @covered_by PrinterPrintsOnce Only a ticket printed twice comes back twice.
TakeBackIsAllowed == soldTickets > 0

Look(caller) ==
    /\ stage[caller] = "start"
    /\ TakeBackIsAllowed
    /\ stage' = [stage EXCEPT ![caller] = "looked"]
    /\ UNCHANGED vars

Act(caller) ==
    /\ stage[caller] = "looked"
    /\ GuardIsOn => TakeBackIsAllowed
    /\ soldTickets' = soldTickets - 1
    /\ stage' = [stage EXCEPT ![caller] = "acted"]
    /\ UNCHANGED deskIsOpen

ActionBetweenSteps == Close /\ UNCHANGED stage

NextInSteps == ActionBetweenSteps \/ \E caller \in Callers : Look(caller) \/ Act(caller)

SpecInSteps == InitInSteps /\ [][NextInSteps]_<<vars, stage>>

\* The steps are the action.
StepsAreTakeBack == [][TakeBack \/ ActionBetweenSteps]_vars
================================================================================
