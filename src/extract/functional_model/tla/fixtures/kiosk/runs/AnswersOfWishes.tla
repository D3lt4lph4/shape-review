---------------------------- MODULE AnswersOfWishes ----------------------------
(* Writes out what the rules of Wishes.tla answer. *)
EXTENDS Wishes, TLC

\* @checking
WrittenCustomers == Customer

ASSUME \A customer \in WrittenCustomers : PrintT(customer)
================================================================================
