-------------------------------- MODULE Wishes ---------------------------------
(* What the customers ask for. *)
EXTENDS PartsOfKiosk

\* The customer asks for this newspaper.
IsWantedBy(newspaper, customer) == newspaper.title \in customer.wantedTitles
================================================================================
