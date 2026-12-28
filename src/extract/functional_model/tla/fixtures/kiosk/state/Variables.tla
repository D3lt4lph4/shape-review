------------------------------- MODULE Variables -------------------------------
(* What the kiosk keeps. *)
EXTENDS PartsOfKiosk

VARIABLES
    stock,          \* What can be bought.
    queue           \* Who waits, the first one first.

vars == <<stock, queue>>

\* Nobody leaves the queue without a newspaper.
\* @assumption
================================================================================
