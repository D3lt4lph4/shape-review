---------------------------------- MODULE Safe ----------------------------------
\* The safe that the tills are emptied into.
EXTENDS TillAmounts

VARIABLES
    \* The money in the safe.
    saved,
    lastPayments    \* The payments of the last till.

\* A till is emptied into the safe.
Save(amount) == saved' = saved + amount /\ UNCHANGED lastPayments

\* Nothing happens.
Wait == UNCHANGED <<saved, lastPayments>>

\* Money is taken out of the safe.
Empty(amount) == saved' = saved - amount /\ UNCHANGED lastPayments

Next ==
    \/ \E amount \in Amounts :
        \/ Save(amount)
        \/ Empty(amount)
    \/ Wait

\* The safe is never overfull.
\* @invariant
NotOverfull == saved \in Amounts /\ lastPayments \subseteq Payment
================================================================================
