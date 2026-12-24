---- MODULE DashboardList ----
EXTENDS Naturals

\* Two folders. A query is typed (1) or empty (0); `limit` counts pages of rows.
\* A search is walked in slices, so other events run while it is unfinished.
CONSTANTS DropStale, HoldMore, KeepDetail
VARIABLES folder, query, limit, frame, searches, shown, moreOn, detail, lostDetail, dropped
vars == <<folder, query, limit, frame, searches, shown, moreOn, detail, lostDetail, dropped>>

File == 0

Init ==
    /\ folder = 1
    /\ query = 0
    /\ limit = 1
    /\ frame = FALSE
    /\ searches = {}
    /\ shown = [folder |-> 1, query |-> 0, limit |-> 1]
    /\ moreOn = TRUE
    /\ detail = 1
    /\ lostDetail = FALSE
    /\ dropped = FALSE

\* `++searchSeq`: every search already under way is out of date.
Stale == {[search EXCEPT !.latest = FALSE] : search \in searches}

\* `renderList`: an empty query lists at once, a typed one starts a search.
RenderList(f, q, l) ==
    IF q = 0
       THEN /\ searches' = Stale
            /\ shown' = [folder |-> f, query |-> q, limit |-> l]
            /\ moreOn' = TRUE
       ELSE /\ searches' = Stale \cup {[folder |-> f, query |-> q, latest |-> TRUE]}
            /\ shown' = shown
            /\ moreOn' = FALSE

\* The input event clears the page count and asks for a frame.
Type(q) ==
    /\ query' = q
    /\ limit' = 1
    /\ frame' = TRUE
    /\ searches' = Stale
    /\ moreOn' = IF HoldMore THEN FALSE ELSE moreOn
    /\ UNCHANGED <<folder, shown, detail, lostDetail, dropped>>

Frame ==
    /\ frame
    /\ frame' = FALSE
    /\ RenderList(folder, query, limit)
    /\ UNCHANGED <<folder, query, limit, detail, lostDetail, dropped>>

Finish(search) ==
    /\ searches' = searches \ {search}
    /\ IF search.latest \/ ~DropStale
          THEN /\ shown' = [folder |-> search.folder, query |-> search.query, limit |-> limit]
               /\ moreOn' = TRUE
               /\ dropped' = dropped
          ELSE /\ UNCHANGED <<shown, moreOn>>
               /\ dropped' = TRUE
    /\ UNCHANGED <<folder, query, limit, frame, detail, lostDetail>>

OpenFolder(f) ==
    /\ folder' = f
    /\ query' = 0
    /\ limit' = 1
    /\ frame' = FALSE
    /\ RenderList(f, 0, 1)
    /\ detail' = f
    /\ UNCHANGED <<lostDetail, dropped>>

\* A file has no rows of its own: it only fills the detail panel.
PickFile ==
    /\ detail' = File
    /\ UNCHANGED <<folder, query, limit, frame, searches, shown, moreOn, lostDetail, dropped>>

More ==
    /\ moreOn
    /\ limit = 1
    /\ limit' = 2
    /\ shown' = [shown EXCEPT !.limit = 2]
    /\ UNCHANGED <<folder, query, frame, searches, moreOn, detail, lostDetail, dropped>>

Sort ==
    /\ RenderList(folder, query, limit)
    /\ UNCHANGED <<folder, query, limit, frame, detail, lostDetail, dropped>>

\* Every text is written again in the other language.
SwitchLanguage ==
    /\ RenderList(folder, query, limit)
    /\ detail' = IF KeepDetail THEN detail ELSE folder
    /\ lostDetail' = (lostDetail \/ detail' # detail)
    /\ UNCHANGED <<folder, query, limit, frame, dropped>>

Next ==
    \/ \E q \in 0..1 : Type(q)
    \/ Frame
    \/ \E search \in searches : Finish(search)
    \/ \E f \in 1..2 : OpenFolder(f)
    \/ PickFile
    \/ More
    \/ Sort
    \/ SwitchLanguage
Spec == Init /\ [][Next]_vars

\* While "show more" works, the rows are those of this folder, query and page count.
RowsAreCurrent == moreOn => shown = [folder |-> folder, query |-> query, limit |-> limit]
\* The list never waits for something that is not coming.
NeverStuck == moreOn \/ frame \/ \E search \in searches : search.latest
SwitchKeepsDetail == ~lostDetail
NeverDropped == ~(dropped /\ moreOn /\ query = 1)

====
