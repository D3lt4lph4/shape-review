------------------------------ MODULE RepairDesk -------------------------------
(* A desk that takes in broken tools, where each repair goes through a status. *)
EXTENDS Actors, Naturals

CONSTANT Tools      \* The tools that can break.

VARIABLE
    \* Every repair ever asked for.
    \* @served owner repairer
    repairs

\* One repair of one tool. Whether it is urgent is said when it is asked for, and stays.
Repair ==
    [id : Nat,
     tool : Tools,
     urgent : {"true", "false"},
     status : {"waiting", "in_repair", "repaired", "given_up"}]

\* The repairs that nobody has started.
WaitingRepairs == {repair \in repairs : repair.status = "waiting"}

Init == repairs = {}

\* The owner brings a broken tool.
\* @actor owner
TakeInTool ==
    \E newRepair \in Repair :
        /\ newRepair.status = "waiting"
        /\ \A repair \in repairs : repair.id # newRepair.id
        /\ repairs' = repairs \cup {newRepair}

\* The repairer starts a repair that waits.
\* @actor repairer
StartRepair ==
    \E repair \in repairs :
        /\ repair.status = "waiting"
        /\ repairs' = (repairs \ {repair}) \cup {[repair EXCEPT !.status = "in_repair"]}

\* The repairer ends a repair: the tool works again, or cannot be repaired.
\* @actor repairer
EndRepair ==
    \E repair \in repairs, endStatus \in {"repaired", "given_up"} :
        /\ repair.status = "in_repair"
        /\ repairs' = (repairs \ {repair}) \cup {[repair EXCEPT !.status = endStatus]}

\* The owner asks for a repair that ended to be done again.
\* @actor owner
ReopenRepair ==
    \E repair \in repairs :
        /\ repair.status \in {"repaired", "given_up"}
        /\ repairs' = (repairs \ {repair}) \cup {[repair EXCEPT !.status = "waiting"]}

\* The program gives up every repair that nobody has started.
\* @actor program
GiveUpOldRepairs ==
    /\ WaitingRepairs # {}
    /\ repairs' = (repairs \ WaitingRepairs)
            \cup {[repair EXCEPT !.status = "given_up"] : repair \in WaitingRepairs}

Next ==
    \/ TakeInTool
    \/ StartRepair
    \/ EndRepair
    \/ ReopenRepair
    \/ GiveUpOldRepairs

\* What is kept has its shape.
\* @invariant
TypeOk == repairs \subseteq Repair
================================================================================
