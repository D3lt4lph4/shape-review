-------------------------------- MODULE Actors ---------------------------------
(* Who does the actions of the desk that lends books.                         *)

\* @person librarian   Lends books and sets the lending rule.
\* @service self_checkout   The kiosk that lends a book
\*     when nobody is at the desk.
\* @program clock   Ends old loans each day.
================================================================================
