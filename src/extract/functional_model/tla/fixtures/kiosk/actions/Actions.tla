-------------------------------- MODULE Actions --------------------------------
(* The ways the kiosk changes. *)
EXTENDS WantedNewspapers

\* Any stock; a run puts a few in this place.
\* @checking
DeliveredStocks == Stock

Init ==
    /\ stock = [newspapers |-> {}, shelves |-> {}]
    /\ queue \in Queue

\* The first customer takes a newspaper.
Sell ==
    /\ WantedNewspapers # {}
    /\ queue' = [queue EXCEPT !.customers = Tail(@)]
    /\ UNCHANGED stock

\* The newspapers of the day come.
Deliver ==
    /\ stock' \in DeliveredStocks
    /\ UNCHANGED queue

Next == Sell \/ Deliver

Spec == Init /\ [][Next]_vars
================================================================================
