--------------------------------- MODULE Faulty ---------------------------------
(* Everything a reader reports. *)
\* @code src/till.rs::Till
EXTENDS FaultyShared, Naturals

VARIABLES
    \* @test tests/till.rs::a_test
    count,
    other

\* @cdoe src/till.rs::count
Wrong == count

\* @code src/till.rs
NoItem == count

\* Counts one more.
\* @code src/gone.rs::add_one
AddOne == count' = count + 1

\* Counts two more.
AddTwice == AddOne /\ other' = other

\* @reads count
Reading == count

\* @code src/till.rs::count
Next ==
    \/ count = 0 /\ AddOne
    \/ UNCHANGED <<count, other>>
    \/ AddTwice

\* No kind is said.
CONSTANT Unsaid(_)

\* @state_function
\* @reads nothing, Wrong
\* @changes count
CONSTANT Said(_)

\* @code src/till.rs::Limit
CONSTANT Limit

  Indented == count

\* @code src/till.rs::nothing

\* @checking
\* @code src/till.rs::count
Quick ==
    \* @code src/till.rs::inside
    count

\* @assumption

INSTANCE FaultyInstance

\* Said after its mark.
\* @invariant
\* and said again.
Late == count >= 0

---- MODULE Inner ----
VARIABLE inside
====
================================================================================
