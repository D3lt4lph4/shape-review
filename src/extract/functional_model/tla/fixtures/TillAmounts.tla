------------------------------ MODULE TillAmounts ------------------------------
(* The amounts that the till and the safe both speak of. *)
EXTENDS Naturals

CONSTANT LargestAmount  \* No till holds more.

\* Every amount there can be.
Amounts == 0..LargestAmount

\* An amount is counted in whole euros.
\* @assumption

\* One payment of a customer.
\* @code src/payment.rs::Payment
Payment == [amount : Amounts, byCard : BOOLEAN]
================================================================================
