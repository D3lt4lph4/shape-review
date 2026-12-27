------------------------------ MODULE DeclaredTill ------------------------------
(* What the till of the product has and the checked one has not. *)
EXTENDS Till

VARIABLE cashier        \* Who stands at the till.

\* Whether the cashier may open a drawer.
\* @state_function
\* @reads cashier,
\*     drawer
\* @code src/cashier.rs::may_open
CONSTANT MayOpen(_, _)

CONSTANTS
    \* Another cashier takes over.
    \* @action
    \* @changes cashier
    \* @precondition The till is counted
    \* and the drawer is shut.
    TakeOver(_),
    \* Nobody opens a drawer without the right to.
    \* @invariant
    \* @built_from MayOpen
    \* @test tests/till.rs::only_who_may_opens_a_drawer
    OnlyWhoMayOpens
================================================================================
