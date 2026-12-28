-------------------------------- MODULE Orders ---------------------------------
(* A shop whose orders name the customers and the shelves they are for. *)
EXTENDS Naturals, Sequences

CONSTANTS
    Texts,
    None,
    Anyone          \* What an order says when it is for every customer.

VARIABLES
    shop,           \* What the owner writes.
    stock           \* What the shop holds.

\* A customer of the shop.
Customer == [key : Texts, name : Texts]

\* To whom an order goes.
Delivery == [customerKey : Texts \cup {None}, floor : Nat]

\* An order of a customer.
Order ==
    [id : Nat,
     customerKey : Texts \cup {None, Anyone},
     shelfNumber : Nat,
     delivery : Delivery,
     replaces : Nat \cup {None}]

\* A shelf of the stock.
Shelf == [number : Nat, aisle : Nat]

\* What the owner writes.
Shop == [customers : Seq(Customer), orders : Seq(Order), mainCustomerKey : Texts]

\* What the shop holds.
Stock == [shelves : SUBSET Shelf, returnedOrders : SUBSET Order]

\* The values of a sequence.
\* @checking
Members(sequence) == {sequence[position] : position \in DOMAIN sequence}

\* The shop has customers.
IsOpen == Members(shop.customers) # {}

Init == shop \in Shop /\ stock \in Stock

\* Nothing changes.
Rest == UNCHANGED <<shop, stock>>

Next == Rest

\* What the test says.
\* @invariant
Stated ==
    TRUE
================================================================================
