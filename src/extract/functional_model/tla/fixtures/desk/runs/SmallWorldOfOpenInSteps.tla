------------------------ MODULE SmallWorldOfOpenInSteps ------------------------
(* Where TLC starts to try Open in steps. *)
EXTENDS OpenInSteps

\* The clerk closes the desk one day.
\* @checking
SpecOfClosing == SpecInSteps /\ WF_vars(Close)
================================================================================
