--------------------------------- MODULE Lamp ----------------------------------
(* A lamp with a bulb and a dimmer: one element for every rule of the cover.   *)
EXTENDS Naturals

\* Whether the bulb may be made brighter.
\* @state_function
\* @reads bulb
CONSTANT MayBrighten(_)

VARIABLES
    bulb,       \* The bulb in the lamp.
    dimmer      \* How far the dimmer is turned; no invariant names it.

vars == <<bulb, dimmer>>

\* Where a bulb is screwed in.
Socket == [size : Nat]

\* A bulb and its socket.
Bulb == [watts : Nat, socket : Socket]

\* The shape of the bulb.
TypeOk == bulb \in Bulb

Init ==
    /\ bulb = [watts |-> 1, socket |-> [size |-> 1]]
    /\ dimmer = 0

\* Judged by a listed invariant, and also named by a tested one.
Watts == bulb.watts

\* Named only through what is only computed.
Shade == 3

\* Worked out, and no invariant judges it.
\* @computed_only
Drawing == Shade + Watts

\* Names what is only computed.
Picture == Drawing

\* Used by a checked action.
NextWatts == bulb.watts + 1

\* Named only by a property of the checker.
Counted == bulb.watts

\* Replaced by a stand-in in the run.
Rounded(number) == number

\* Named by a test alone.
Tried == 1

\* Named by nothing.
Idle == 0

\* Named only by the run that is expected to fail.
Broken == 0

\* The bulb is made brighter.
Brighten ==
    /\ MayBrighten(bulb)
    /\ bulb' = [bulb EXCEPT !.watts = NextWatts]
    /\ UNCHANGED dimmer

\* The dimmer is turned.
Dim ==
    /\ dimmer' = dimmer + 1
    /\ UNCHANGED bulb

Next == Brighten \/ Dim

Spec == Init /\ [][Next]_vars

SpecOfBrightening == Init /\ [][Brighten]_vars

\* The bulb gives light.
BulbGivesLight == Rounded(Watts) > 0 /\ Picture > 0

\* What the test says.
\* @invariant
\* @test tests/lamp.rs::the_lamp_is_tried
LampIsTried == Tried = 1 /\ Watts < 100 /\ Shade > 0 /\ MayBrighten(bulb)

\* Never holds.
NothingIsBroken == Broken > 0

\* Everything counted has a value.
\* @checking
EveryCountIsFound == Counted >= 0

\* The stand-in for what is declared.
\* @checking
AlwaysBrighten(someBulb) == TRUE

\* The stand-in for the rounding.
\* @checking
NotRounded(number) == 1
================================================================================
