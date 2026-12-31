------------------------------ MODULE SmallWorld -------------------------------
(* The small world TLC tries: TLC starts here, and reaches the model through   *)
(* LendingLibrary.tla. Nothing below is part of the model.                     *)
EXTENDS LendingLibrary

\* Every number of a run: the ids of the loans and the days.
\* @checking
TriedNumbers == 0..4
================================================================================
