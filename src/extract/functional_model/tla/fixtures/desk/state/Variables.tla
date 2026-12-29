------------------------------- MODULE Variables -------------------------------
(* What the desk keeps, and what is taken for granted. *)
EXTENDS Naturals

VARIABLES
    deskIsOpen,     \* Whether the desk is open.
    soldTickets     \* How many tickets were sold.

vars == <<deskIsOpen, soldTickets>>

\* Only one clerk works at the desk.
\* @assumption OnlyOneClerkWorks
\* @code src/clerk_lock.rs::ClerkLock
\* @test tests/clerk_lock.rs::a_second_clerk_is_refused

\* The printer never prints a ticket twice.
\* @assumption PrinterPrintsOnce

\* The clock does not go backwards.
\* @assumption
================================================================================
