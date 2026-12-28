------------------------------ MODULE SmallWorld -------------------------------
(* The small kiosk TLC tries, and nothing of the model. *)
EXTENDS Kiosk

\* @checking
TriedTexts == {"news", "sport"}

\* @checking
SpecOfSales == Init /\ [][Sell]_vars

\* @checking
EveryAnswerIsFound == WantedNewspapers \subseteq stock.newspapers
================================================================================
