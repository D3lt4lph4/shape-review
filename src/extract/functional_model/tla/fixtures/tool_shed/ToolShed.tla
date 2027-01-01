------------------------------- MODULE ToolShed --------------------------------
(* A shed that lends tools, where several elements give the same route.       *)
EXTENDS Actors, FiniteSets, Naturals

CONSTANT None

VARIABLES
    \* How long a tool may be out, and whether the shed is open.
    \* @served keeper
    shedRule,
    \* How many tools the shed owns.
    \* @served keeper
    toolCount,
    \* The tools that are out.
    \* @served keeper
    toolLoans

\* The rule of the shed.
ShedRule == [longestLoan : Nat, isOpen : BOOLEAN]

\* A tool that is out.
ToolLoan == [id : Nat, days : Nat]

\* How many tools are in the shed.
\* @served keeper
ToolCount == toolCount - Cardinality(toolLoans)

Init ==
    /\ shedRule = None
    /\ toolCount = 0
    /\ toolLoans = {}

\* The keeper sets how long a tool may be out.
\* @actor keeper
ChangeLongestLoan ==
    /\ \E days \in Nat : shedRule' = [shedRule EXCEPT !.longestLoan = days]
    /\ UNCHANGED <<toolCount, toolLoans>>

\* The keeper closes the shed.
\* @actor keeper
CloseShed ==
    /\ shedRule' = [shedRule EXCEPT !.isOpen = FALSE]
    /\ UNCHANGED <<toolCount, toolLoans>>

\* The keeper lends a tool.
\* @actor keeper
LendTool ==
    /\ \E toolLoan \in ToolLoan : toolLoans' = toolLoans \cup {toolLoan}
    /\ UNCHANGED <<shedRule, toolCount>>

\* The keeper lets a tool be out one day more.
\* @actor keeper
RenewLoan ==
    /\ \E toolLoan \in toolLoans :
        toolLoans' = (toolLoans \ {toolLoan}) \cup {[toolLoan EXCEPT !.days = @ + 1]}
    /\ UNCHANGED <<shedRule, toolCount>>

\* The keeper takes a tool back.
\* @actor keeper
TakeToolBack ==
    /\ \E toolLoan \in toolLoans : toolLoans' = toolLoans \ {toolLoan}
    /\ UNCHANGED <<shedRule, toolCount>>

\* A worn tool is not counted any more.
\* @actor clock
ForgetWornTool == toolCount' = toolCount - 1 /\ UNCHANGED <<shedRule, toolLoans>>

Next ==
    \/ ChangeLongestLoan
    \/ CloseShed
    \/ LendTool
    \/ RenewLoan
    \/ TakeToolBack
    \/ ForgetWornTool

\* What is kept has its shape.
\* @invariant
TypeOk ==
    /\ shedRule \in ShedRule \cup {None}
    /\ toolCount \in Nat
    /\ toolLoans \subseteq ToolLoan
================================================================================
