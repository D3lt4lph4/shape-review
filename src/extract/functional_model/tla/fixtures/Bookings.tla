------------------------------- MODULE Bookings --------------------------------
(* Rooms that an owner describes and guests that arrive from elsewhere: which *)
(* room a guest gets is looked up, and nothing says that there is one.        *)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
    Texts,
    None,
    PriceOf(_)      \* @state_function

VARIABLES
    house,          \* What the owner writes.
    arrivals,       \* What the agency sends.
    weather         \* Nobody says what it holds.

\* What a room asks of its guest.
Rule == [country : Texts \cup {None}, bedCount : Nat]

\* A room of the house.
Room ==
    [name : Texts,
     tag : Texts,
     nextRoomName : Texts,
     rule : Rule,
     keys : Seq(Texts)]

\* What the owner writes.
House == [rooms : Seq(Room), tagOrder : Seq(Texts), bestTag : Texts]

\* Somebody who arrives.
Guest == [id : Nat, wishes : SUBSET Texts, homeland : Texts, code : Texts, nickname : Texts]

\* Money a guest gave.
Payment == [guestId : Nat, label : Texts, amount : Nat]

\* What the agency sends.
Arrivals == [guests : SUBSET Guest, payments : SUBSET Payment]

\* The values of a sequence.
\* @checking
Members(sequence) == {sequence[position] : position \in DOMAIN sequence}

Init == house \in House /\ arrivals \in Arrivals /\ weather = None

\* What the test says.
Computed ==
    TRUE

\* What the test names.
\* @checking
Named(room, guest) ==
    TRUE

\* The owner and the agency change nothing.
Rest == UNCHANGED <<house, arrivals, weather>>

Next == Rest

\* Every payment is one of a guest.
\* @invariant
PaymentsHaveGuests ==
    {payment.guestId : payment \in arrivals.payments} \subseteq {guest.id : guest \in arrivals.guests}

\* What the test states.
\* @invariant
Stated ==
    TRUE
================================================================================
