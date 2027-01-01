------------------------------- MODULE BikeHire --------------------------------
(* A shop that hires bikes out, with what is read of its hires and how one     *)
(* hire changes.                                                               *)
EXTENDS Actors, Naturals

CONSTANTS
    None,       \* Stands for something absent.
    Bikes       \* The bikes of the shop.

VARIABLES
    \* What a day costs, once the keeper has said it.
    \* @served keeper hirer
    hirePrice,
    \* Every hire that was not cancelled.
    \* @served keeper hirer
    hires

\* What a day costs.
HirePrice == [perDay : Nat]

\* One bike hired by somebody.
Hire == [id : Nat, bike : Bikes, dayCount : Nat, state : {"running", "ended"}]

\* The price, when it is not for nothing.
\* @served hirer
PriceToPay == IF hirePrice # None /\ hirePrice.perDay > 0 THEN hirePrice ELSE None

\* The hires whose bike is out.
\* @served keeper
RunningHires == {hire \in hires : hire.state = "running"}

\* The running hire that began last, if a bike is out.
\* @served keeper
LatestRunningHire ==
    IF RunningHires = {} THEN None
    ELSE CHOOSE hire \in RunningHires : \A otherHire \in RunningHires : otherHire.id <= hire.id

\* What each hire costs.
\* @served hirer
HireCosts == {[hireId |-> hire.id, cost |-> hire.dayCount * hirePrice.perDay] : hire \in hires}

\* The hires that last this many days.
\* @served keeper
HiresLasting(dayCount) == {hire \in hires : hire.dayCount = dayCount}

Init ==
    /\ hirePrice = None
    /\ hires = {}

\* The keeper says what a day costs.
\* @actor keeper
ChangeHirePrice == hirePrice' \in HirePrice /\ UNCHANGED hires

\* A hirer takes a bike that is not out.
\* @actor hirer
HireBike ==
    /\ hirePrice # None
    /\ \E newHire \in Hire :
        /\ newHire.state = "running"
        /\ \A hire \in hires : hire.id < newHire.id
        /\ \A hire \in RunningHires : hire.bike # newHire.bike
        /\ hires' = hires \cup {newHire}
    /\ UNCHANGED hirePrice

\* A hirer keeps the bike one day more.
\* @actor hirer
ExtendHire ==
    /\ \E hire \in RunningHires :
        hires' = (hires \ {hire}) \cup {[hire EXCEPT !.dayCount = @ + 1]}
    /\ UNCHANGED hirePrice

\* A hirer brings the bike back.
\* @actor hirer
EndHire ==
    /\ \E hire \in RunningHires :
        hires' = (hires \ {hire}) \cup {[hire EXCEPT !.state = "ended"]}
    /\ UNCHANGED hirePrice

\* The keeper cancels a hire, which is then forgotten.
\* @actor keeper
CancelHire ==
    /\ \E hire \in hires : hires' = hires \ {hire}
    /\ UNCHANGED hirePrice

\* Every hire that ended is forgotten.
\* @actor clock
ForgetEndedHires == hires' = RunningHires /\ UNCHANGED hirePrice

Next ==
    \/ ChangeHirePrice
    \/ HireBike
    \/ ExtendHire
    \/ EndHire
    \/ CancelHire
    \/ ForgetEndedHires

\* What is kept has its shape.
\* @invariant
TypeOk ==
    /\ hirePrice \in HirePrice \cup {None}
    /\ hires \subseteq Hire
================================================================================
