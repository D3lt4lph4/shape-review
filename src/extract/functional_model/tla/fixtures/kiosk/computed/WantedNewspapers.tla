--------------------------- MODULE WantedNewspapers ----------------------------
(* What can be sold now. *)
EXTENDS Variables, Wishes

\* The newspapers that somebody in the queue asks for.
WantedNewspapers ==
    {newspaper \in stock.newspapers :
        \E position \in DOMAIN queue.customers : IsWantedBy(newspaper, queue.customers[position])}
================================================================================
