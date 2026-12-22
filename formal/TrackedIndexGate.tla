---- MODULE TrackedIndexGate ----
(***************************************************************************)
(* Tracked-file safety gate (`src/ops/project.rs`: `TrackedIndex::list`,   *)
(* `HeadTreeState`, and `unborn_branch`).                                  *)
(*                                                                         *)
(* Models whether a candidate folder (`node_modules`, `Pods`, etc.) is     *)
(* kept, offered, or refused when the index is intact, missing/empty,      *)
(* partially repopulated after loss, or stages a removal while HEAD still  *)
(* tracks the folder, plus unreadable trees and non-commit refs.           *)
(*                                                                         *)
(* Invariants:                                                             *)
(*   TI1 NoCommittedFolderOffered: a folder committed in HEAD is never     *)
(*       offered for deletion.                                             *)
(*   TI2 NoRefusedTreeTreatedAsUnborn: a failed `ls-tree` is accepted as   *)
(*       unborn only when no commit exists and ref storage is empty.       *)
(*   TI3 NoIndexTrackedFolderOffered: a folder tracked in the index is     *)
(*       never offered for deletion.                                       *)
(***************************************************************************)

CONSTANTS
    CheckHeadTree,     \* code: TRUE (also query `ls-tree -r HEAD`)
    AlwaysUnionHead,   \* code: TRUE (union HEAD regardless of index state)
    FullRefEnum        \* code: TRUE (full `for-each-ref`, never `--count=1`)

VARIABLES
    hasCommit,
    headTracksTarget,
    indexState,
    refsState,
    treeReadable,
    decision,
    treatedUnborn

vars == <<hasCommit, headTracksTarget, indexState, refsState,
          treeReadable, decision, treatedUnborn>>

IndexStates == {"Intact", "Empty", "PartialOther", "StagedRemoval", "TracksTarget"}
RefsStates == {"Normal", "Empty", "BlobRefFirst", "Unreadable"}

Init ==
    /\ hasCommit \in BOOLEAN
    /\ headTracksTarget \in BOOLEAN
    /\ (headTracksTarget => hasCommit)
    /\ indexState \in IndexStates
    /\ refsState \in RefsStates
    /\ (hasCommit => refsState # "Empty")
    /\ treeReadable \in BOOLEAN
    /\ decision = "Pending"
    /\ treatedUnborn = FALSE

IndexHits ==
    \/ indexState = "TracksTarget"
    \/ (indexState = "Intact" /\ headTracksTarget)

HeadChecked ==
    CheckHeadTree /\ (AlwaysUnionHead \/ indexState = "Empty")

UnbornAccepted ==
    \/ (~hasCommit /\ refsState = "Empty")
    \/ (~FullRefEnum /\ refsState = "BlobRefFirst")

Decide ==
    /\ decision = "Pending"
    /\ LET headOk == hasCommit /\ treeReadable
           headUnborn == HeadChecked /\ ~headOk /\ UnbornAccepted
           headFailed == HeadChecked /\ ~headOk /\ ~UnbornAccepted
           headHits == HeadChecked /\ headOk /\ headTracksTarget
       IN /\ treatedUnborn' = headUnborn
          /\ decision' =
                IF headFailed THEN "Refuse"
                ELSE IF IndexHits \/ headHits THEN "Keep"
                ELSE "Offer"
    /\ UNCHANGED <<hasCommit, headTracksTarget, indexState, refsState, treeReadable>>

Stutter ==
    UNCHANGED vars

Next ==
    \/ Decide
    \/ Stutter

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ hasCommit \in BOOLEAN
    /\ headTracksTarget \in BOOLEAN
    /\ indexState \in IndexStates
    /\ refsState \in RefsStates
    /\ treeReadable \in BOOLEAN
    /\ decision \in {"Pending", "Offer", "Keep", "Refuse"}
    /\ treatedUnborn \in BOOLEAN

NoCommittedFolderOffered ==
    (decision = "Offer") => ~headTracksTarget

NoRefusedTreeTreatedAsUnborn ==
    treatedUnborn => (~hasCommit /\ refsState = "Empty")

NoIndexTrackedFolderOffered ==
    (decision = "Offer") => ~IndexHits

\* Positive reachability control: violated iff Offer is reachable.
NeverOffers ==
    decision # "Offer"

====
