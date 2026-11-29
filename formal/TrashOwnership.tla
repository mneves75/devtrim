---- MODULE TrashOwnership ----
(***************************************************************************)
(* trash-empty --only-devtrim (src/ops/mod.rs 1644-1781, journal.rs).      *)
(*                                                                         *)
(* devtrim's Trash move journals the item's identity (device, inode,      *)
(* birth time, which a rename keeps) and the entry's status-change time   *)
(* read through a held descriptor just after the move (`EntryChanged`).   *)
(* Every rename sets that time anew. The preview offers a direct Trash     *)
(* child only when (identity, ctime) equals a successful `trash` record    *)
(* and pins that ctime on the finding (Finding::with_trash_entry); the     *)
(* sink rechecks it (VerifiedTarget::require_trash_entry) before removing. *)
(*                                                                         *)
(* One object keeps its identity throughout; it can be moved to the Trash  *)
(* by devtrim or by Finder and put back by the user. `clock` stands for    *)
(* the nanosecond ctime: each rename gives a value never seen before.     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxClock,     \* bound on renames
    MatchCtime,   \* the preview matches the journaled ctime, not identity alone (code: TRUE)
    RecheckCtime, \* apply rechecks the pinned ctime (code: TRUE)
    ApplyWindow   \* a rename fits between the apply recheck and the removal (limit)

VARIABLES
    loc,        \* "home" or "trash"
    ctime,      \* the entry's status-change time
    clock,
    mover,      \* who made the current Trash entry: "devtrim", "finder", "none"
    records,    \* ctimes of devtrim's successful trash records for this identity
    pinned,     \* the ctime the preview matched (0: not offered)
    apc,        \* idle, offered, checked, done
    purgedBy    \* who had made the entry devtrim purged ("none" before a purge)

vars == <<loc, ctime, clock, mover, records, pinned, apc, purgedBy>>

Init ==
    /\ loc = "home" /\ ctime = 0 /\ clock = 0 /\ mover = "none"
    /\ records = {} /\ pinned = 0 /\ apc = "idle" /\ purgedBy = "none"

Tick == clock < MaxClock /\ clock' = clock + 1 /\ ctime' = clock + 1

\* The sink's Trash move: the result record carries the ctime read after it.
DevtrimTrash ==
    /\ loc = "home" /\ apc = "idle" /\ Tick
    /\ loc' = "trash" /\ mover' = "devtrim"
    /\ records' = records \cup {clock + 1}
    /\ UNCHANGED <<pinned, apc, purgedBy>>

FinderTrash ==
    /\ loc = "home" /\ Tick
    /\ loc' = "trash" /\ mover' = "finder"
    /\ UNCHANGED <<records, pinned, apc, purgedBy>>

PutBack ==
    /\ loc = "trash" /\ Tick
    /\ loc' = "home" /\ mover' = "none"
    /\ UNCHANGED <<records, pinned, apc, purgedBy>>

\* trash_findings_moved_by_devtrim.
Preview ==
    /\ apc = "idle" /\ loc = "trash"
    /\ IF MatchCtime THEN ctime \in records ELSE records /= {}
    /\ pinned' = ctime
    /\ apc' = "offered"
    /\ UNCHANGED <<loc, ctime, clock, mover, records, purgedBy>>

\* purge_trash -> remove_path: the parent is the Trash and the pinned ctime
\* still holds (otherwise the finding is refused and left).
Recheck ==
    /\ apc = "offered"
    /\ IF loc = "trash" /\ (~RecheckCtime \/ ctime = pinned)
       THEN apc' = IF ApplyWindow THEN "checked" ELSE "done"
       ELSE apc' = "done"
    /\ purgedBy' = IF loc = "trash" /\ (~RecheckCtime \/ ctime = pinned) /\ ~ApplyWindow
                   THEN mover ELSE purgedBy
    /\ loc' = IF loc = "trash" /\ (~RecheckCtime \/ ctime = pinned) /\ ~ApplyWindow
              THEN "gone" ELSE loc
    /\ UNCHANGED <<ctime, clock, mover, records, pinned>>

\* The quarantine rename and removal after the recheck (ApplyWindow only).
Remove ==
    /\ apc = "checked"
    /\ apc' = "done"
    /\ purgedBy' = IF loc = "trash" THEN mover ELSE purgedBy
    /\ loc' = IF loc = "trash" THEN "gone" ELSE loc
    /\ UNCHANGED <<ctime, clock, mover, records, pinned>>

Next == DevtrimTrash \/ FinderTrash \/ PutBack \/ Preview \/ Recheck \/ Remove

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ loc \in {"home", "trash", "gone"}
    /\ mover \in {"devtrim", "finder", "none"}
    /\ purgedBy \in {"devtrim", "finder", "none"}

(* Only a Trash entry devtrim's own move created is purged: an item put      *)
(* back and trashed again by Finder keeps its identity but is not offered.   *)
PurgesOnlyOwnEntries == purgedBy \in {"none", "devtrim"}

(* Positive control (must FAIL): devtrim's own entry is purged.              *)
NeverPurges == purgedBy = "none"
====
