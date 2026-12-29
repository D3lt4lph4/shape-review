------------------------------ MODULE OpenInSteps ------------------------------
(* Opening the desk in two steps. *)
EXTENDS Desk

CONSTANT GuardIsOn      \* TRUE: the change itself refuses.

VARIABLE stage          \* How far each caller has got.

Callers == {"A", "B"}

InitInSteps == Init /\ stage = [caller \in Callers |-> "start"]

\* The desk is still shut.
\* @guard
\* @code migrations/0001_desk.sql::desk_one_open
\* @code src/desk.rs::open
\* @test tests/desk.rs::of_two_clerks_one_opens_the_desk
OpenIsAllowed == ~deskIsOpen

Look(caller) ==
    /\ stage[caller] = "start"
    /\ OpenIsAllowed
    /\ stage' = [stage EXCEPT ![caller] = "looked"]
    /\ UNCHANGED vars

Act(caller) ==
    /\ stage[caller] = "looked"
    /\ GuardIsOn => OpenIsAllowed
    /\ deskIsOpen' = TRUE
    /\ stage' = [stage EXCEPT ![caller] = "acted"]
    /\ UNCHANGED soldTickets

ActionBetweenSteps == Close /\ UNCHANGED stage

NextInSteps == ActionBetweenSteps \/ \E caller \in Callers : Look(caller) \/ Act(caller)

SpecInSteps == InitInSteps /\ [][NextInSteps]_<<vars, stage>>

\* Nobody acts before it looked.
\* @invariant
\* @test tests/desk.rs::nobody_acts_before_it_looked
EveryCallerLooks == \A caller \in Callers : stage[caller] \in {"start", "looked", "acted"}

\* The steps are the action.
StepsAreOpen == [][Open \/ ActionBetweenSteps]_vars
================================================================================
