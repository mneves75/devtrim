---- MODULE Explorer ----
EXTENDS Naturals

\* 0 means no folder. The tree is root (1), home (2), and a child (3).
CONSTANTS VisibleOnly, SingleFlight, ClearRows, MatchPath
VARIABLES visible, selected, pending, phase, displayed, badStart, discarded
vars == <<visible, selected, pending, phase, displayed, badStart, discarded>>

Init ==
    /\ visible = FALSE
    /\ selected = 2
    /\ pending = 0
    /\ phase = "Dormant"
    /\ displayed = 0
    /\ badStart = FALSE
    /\ discarded = FALSE

SwitchTab ==
    /\ visible' = ~visible
    /\ UNCHANGED <<selected, pending, phase, displayed, badStart, discarded>>

\* Includes Up during a request, and retry at the same path after failure.
Navigate ==
    /\ visible
    /\ \/ /\ selected > 1
          /\ selected' = selected - 1
       \/ /\ phase = "Ready"
          /\ selected < 3
          /\ selected' = selected + 1
       \/ /\ phase = "Failed"
          /\ selected' = selected
    /\ phase' = IF phase = "Loading" THEN "Loading" ELSE "Dormant"
    /\ displayed' = IF ClearRows THEN 0 ELSE displayed
    /\ UNCHANGED <<visible, pending, badStart, discarded>>

Start ==
    /\ visible \/ ~VisibleOnly
    /\ phase = "Dormant" \/ (~SingleFlight /\ phase = "Loading")
    /\ badStart' = (badStart \/ ~visible \/ pending # 0)
    /\ pending' = selected
    /\ phase' = "Loading"
    /\ UNCHANGED <<visible, selected, displayed, discarded>>

\* A result carries either rows or a folder-specific error. If superseded,
\* it makes the latest selection eligible for the next visible poll.
Complete ==
    /\ phase = "Loading"
    /\ pending' = 0
    /\ IF MatchPath /\ pending # selected
          THEN /\ phase' = "Dormant"
               /\ displayed' = 0
               /\ discarded' = TRUE
          ELSE /\ phase' \in {"Ready", "Failed"}
               /\ displayed' = pending
               /\ discarded' = discarded
    /\ UNCHANGED <<visible, selected, badStart>>

Next == SwitchTab \/ Navigate \/ Start \/ Complete
Spec == Init /\ [][Next]_vars

DemandOnly == ~badStart
ResultMatchesSelection ==
    /\ (phase = "Loading") <=> (pending # 0)
    /\ displayed = IF phase \in {"Ready", "Failed"} THEN selected ELSE 0
NeverRecovered == ~(discarded /\ phase = "Ready" /\ displayed = 1)
NeverOpenedChild == ~(phase = "Ready" /\ displayed = 3)

====
