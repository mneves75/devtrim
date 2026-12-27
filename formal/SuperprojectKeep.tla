---- MODULE SuperprojectKeep ----
\* Models `src/ops/project.rs::keep_marker` + `refuse_kept` for a submodule `sub`
\* beneath an optional superproject `top` carrying `DISK_SPACE_KEEP` (D-30, D-44).
\* Also models the documented limit where `top`'s index records `sub` after the
\* `ls-files` check while `top` itself already existed.
EXTENDS Naturals

CONSTANTS CheckSubmodule, RecheckAbove, AllowIndexRace
VARIABLES
    phase,             \* 0=init, 1=listedAbove, 2=checkedRecord, 3=done
    topExists,         \* BOOLEAN: `top` checkout with DISK_SPACE_KEEP exists
    recorded,          \* BOOLEAN: `top`'s index currently records `sub`
    aboveSnap,         \* BOOLEAN: `topExists` observed at start
    checkedRecorded,   \* BOOLEAN: `recorded` observed during `records_submodule`
    removed,           \* BOOLEAN: `sub` target was removed
    removedRecorded    \* BOOLEAN: `sub` removed while `topExists /\ recorded`

vars == <<phase, topExists, recorded, aboveSnap, checkedRecorded, removed, removedRecorded>>

Init ==
    /\ phase = 0
    /\ topExists \in {FALSE, TRUE}
    /\ recorded \in {FALSE, TRUE}
    /\ aboveSnap = FALSE
    /\ checkedRecorded = FALSE
    /\ removed = FALSE
    /\ removedRecorded = FALSE

ListAbove ==
    /\ phase = 0
    /\ aboveSnap' = topExists
    /\ phase' = 1
    /\ UNCHANGED <<topExists, recorded, checkedRecorded, removed, removedRecorded>>

CheckRecord ==
    /\ phase = 1
    /\ checkedRecorded' = (aboveSnap /\ CheckSubmodule /\ recorded)
    /\ phase' = 2
    /\ UNCHANGED <<topExists, recorded, aboveSnap, removed, removedRecorded>>

\* Concurrent creation of a paused superproject recording `sub` before decide.
CreatePausedTop ==
    /\ phase \in 1..2
    /\ ~topExists
    /\ topExists' = TRUE
    /\ recorded' = TRUE
    /\ UNCHANGED <<phase, aboveSnap, checkedRecorded, removed, removedRecorded>>

\* Known documented limit: `top` already existed, and its index records `sub`
\* between `records_submodule` and removal.
IndexRecordsSubLater ==
    /\ AllowIndexRace
    /\ phase = 2
    /\ topExists
    /\ ~recorded
    /\ recorded' = TRUE
    /\ UNCHANGED <<phase, topExists, aboveSnap, checkedRecorded, removed, removedRecorded>>

Decide ==
    /\ phase = 2
    /\ phase' = 3
    /\ IF checkedRecorded \/ (RecheckAbove /\ aboveSnap /= topExists)
          THEN UNCHANGED <<removed, removedRecorded>>
          ELSE /\ removed' = TRUE
               /\ removedRecorded' = (topExists /\ recorded)
    /\ UNCHANGED <<topExists, recorded, aboveSnap, checkedRecorded>>

Stutter ==
    /\ phase = 3
    /\ UNCHANGED vars

Next == ListAbove \/ CheckRecord \/ CreatePausedTop \/ IndexRecordsSubLater \/ Decide \/ Stutter
Spec == Init /\ [][Next]_vars

RecordedSubmoduleSpared == ~removedRecorded
NeverDeletes == ~removed
====
