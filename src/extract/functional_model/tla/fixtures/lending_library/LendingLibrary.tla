---------------------------- MODULE LendingLibrary -----------------------------
(* The lending library: the lending rule and the loans, with the due days      *)
(* computed from them, every way they change and what must always be true.     *)
(* Each is in the folder of its kind: state, computed, actions, invariants;    *)
(* who acts is in actors. TLC checks it on a small world, told in runs/.       *)
EXTENDS Actors, Actions, InvariantsOfShape, InvariantsOfLoans
================================================================================
