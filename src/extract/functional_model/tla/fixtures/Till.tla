The lines above the module are not a part of it: Next == Nothing.
--------------------------------- MODULE Till ----------------------------------
(* A till that keeps an amount    *)
(* and the payments it comes from. *)
EXTENDS TillAmounts, Sequences

CONSTANTS
    MostPayments,       \* The till is emptied before it holds more.
    Drawers             \* The drawers of the till, by their number.

VARIABLES
    amount,         \* The money in the till.
    \* Every payment since the till was emptied, in the order they came.
    \* @code src/till.rs::Till
    \* @code src/payment.rs::Payment
    payments,
    drawer          \* Which drawer is open, and for whom.

vars == <<amount, payments, drawer>>

(* Nobody takes money
   without saying so.
   @assumption *)

ASSUME MostPayments \in Nat

--------------------------------------------------------------------------------
(* What is kept *)

\* What stands in for a customer nobody knows.
Nobody == "nobody \" (* not a comment"

\* A customer, with the last payment.
Customer == [name : {Nobody}, lastPayment : Payment \cup {[amount |-> 0, byCard |-> FALSE]}]

\* A drawer that is open.
\* @code src/till.rs::Drawer
Drawer ==
    [number : Drawers,          \* not a part's sentence
     customers : SUBSET Customer,
     history : [Drawers -> Seq(Payment)]]

\* What is known of every variable.
TypeOk ==
    /\ amount \in Amounts
    /\ payments \in Seq(Payment)
    /\ drawer \in Drawer

--------------------------------------------------------------------------------

Init ==
    /\ amount = 0
    /\ payments = <<>>
    /\ drawer \in Drawer

\* The amounts of these payments together.
RECURSIVE Sum(_)
Sum(somePayments) ==
    IF somePayments = <<>> THEN 0 ELSE Head(somePayments).amount + Sum(Tail(somePayments))

\* What the till must hold.
\* @code src/till.rs::expected_amount
ExpectedAmount == Sum(payments)

\* The number of the drawer beside each one.
DrawerBeside[number \in Drawers] == number + 1

\* The size of the till, in words.
Size == CASE amount = 0 -> "empty"
          [] amount < 10 -> "small"
          [] OTHER -> "large"

\* A customer pays.
\* @code src/till.rs::pay_in
PayIn(payment) ==
    /\ Len(payments) < MostPayments
    /\ amount' = amount + payment.amount
    /\ payments' = Append(payments, payment)
    /\ UNCHANGED drawer

\* The owner takes everything.
Empty ==
    /\ <<amount, payments>>' = <<0, <<>>>>
    /\ UNCHANGED <<drawer>>

\* What the open drawer and the amount say together.
Shown == <<amount, drawer>>

\* Another drawer is opened.
OpenDrawer(number) ==
    /\ drawer' = [drawer EXCEPT !.number = number]
    /\ Shown' = <<amount, drawer'>>
    /\ UNCHANGED <<amount, payments>>

Next ==
    \/ \E payment \in Payment :
        PayIn(payment)
    \/ (Empty \/ \E number \in Drawers : (OpenDrawer(number)))

Spec == Init /\ [][Next]_vars

\* The amount is what was paid.
\* @test tests/till.rs::the_amount_is_what_was_paid
AmountIsPaid == amount = ExpectedAmount

\* The till always gets emptied.
EmptiedInTheEnd == <>(amount = 0)

\* Small sizes are enough.
\* @checking
FewPayments == Len(payments) < 3

\* What the till was paid at most.
LargestPaid == amount

\* No payment is above the amount.
\* @invariant
\* @test tests/till.rs::no_payment_is_above_the_amount
NoPaymentAboveAmount == \A index \in DOMAIN payments : payments[index].amount <= LargestPaid
================================================================================
Nothing after the module is read either. Next == Nothing
