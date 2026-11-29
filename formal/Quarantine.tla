---- MODULE Quarantine ----
(***************************************************************************)
(* Permanent removal of one approved file in src/ops/mod.rs remove_path:  *)
(* checked_removal_root reads the leaf's identity through the parent       *)
(* handle, rename_no_replace moves the leaf to a private quarantine name   *)
(* (renameatx_np RENAME_EXCL), verify_quarantined_target compares the      *)
(* quarantined identity and, on mismatch, restore_quarantined_target       *)
(* checks the leaf is free and renames back with RENAME_EXCL; only then    *)
(* the quarantine name is unlinked.                                        *)
(*                                                                         *)
(* A concurrent process of the same user may rename, recreate and put     *)
(* back objects at the public leaf name at any point. The quarantine name  *)
(* carries a process-random 64-bit token, so it is not reachable unless    *)
(* KnowsQuarantine (a documented limit). A directory is removed through    *)
(* its verified open handle and is not affected by that limit; this model *)
(* is the single-entry (file) path.                                        *)
(*                                                                         *)
(* Names: L the leaf, Q the quarantine name, S a name the other process    *)
(* uses. Objects: o1 the approved one, o2 one the other process creates.   *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Exclusive,        \* both renames refuse an occupied destination (code: TRUE)
    VerifyAfter,      \* identity is re-verified after the rename (code: TRUE)
    KnowsQuarantine   \* the other process can reach Q (limit)

Names == {"L", "Q", "S"}
Objects == {"o1", "o2"}
None == "none"

VARIABLES
    at,       \* at[n]: the object a name holds
    pc,       \* devtrim: check, rename, verify, unlink, restoreCheck, restore, finished
    created,  \* the other process already created o2 (it creates one object)
    deleted,  \* objects devtrim unlinked
    lost      \* objects a rename overwrote

vars == <<at, pc, created, deleted, lost>>

Init ==
    /\ at = [n \in Names |-> IF n = "L" THEN "o1" ELSE None]
    /\ pc = "check"
    /\ created = FALSE
    /\ deleted = {}
    /\ lost = {}

\* A rename of `from` to `to` in one directory. Exclusive refuses an occupied
\* destination; a plain rename replaces it and the replaced object is gone.
CanRename(from, to, exclusive) ==
    at[from] /= None /\ (~exclusive \/ at[to] = None)
DoRename(from, to) ==
    /\ at' = [at EXCEPT ![to] = at[from], ![from] = None]
    /\ lost' = IF at[to] /= None THEN lost \cup {at[to]} ELSE lost

\* checked_removal_root: the leaf still holds the previewed identity.
Check ==
    /\ pc = "check"
    /\ pc' = IF at["L"] = "o1" THEN "rename" ELSE "finished"
    /\ UNCHANGED <<at, created, deleted, lost>>

\* rename_no_replace(leaf, quarantine).
RenameToQuarantine ==
    /\ pc = "rename"
    /\ IF CanRename("L", "Q", Exclusive)
       THEN /\ DoRename("L", "Q")
            /\ pc' = IF VerifyAfter THEN "verify" ELSE "unlink"
       ELSE /\ pc' = "finished"
            /\ UNCHANGED <<at, lost>>
    /\ UNCHANGED <<created, deleted>>

\* verify_quarantined_target.
Verify ==
    /\ pc = "verify"
    /\ pc' = IF at["Q"] = "o1" THEN "unlink" ELSE "restoreCheck"
    /\ UNCHANGED <<at, created, deleted, lost>>

\* dir.remove_file(quarantine_name).
Unlink ==
    /\ pc = "unlink"
    /\ deleted' = IF at["Q"] /= None THEN deleted \cup {at["Q"]} ELSE deleted
    /\ at' = [at EXCEPT !["Q"] = None]
    /\ pc' = "finished"
    /\ UNCHANGED <<created, lost>>

\* restore_quarantined_target: the leaf must be absent ...
RestoreCheck ==
    /\ pc = "restoreCheck"
    /\ pc' = IF at["L"] = None THEN "restore" ELSE "finished"
    /\ UNCHANGED <<at, created, deleted, lost>>

\* ... then rename_no_replace(quarantine, leaf), refused if the leaf was
\* recreated since the check.
Restore ==
    /\ pc = "restore"
    /\ IF CanRename("Q", "L", Exclusive)
       THEN DoRename("Q", "L")
       ELSE UNCHANGED <<at, lost>>
    /\ pc' = "finished"
    /\ UNCHANGED <<created, deleted>>

\* The other process. It may act on L and S, and on Q only if it knows it.
Reachable == IF KnowsQuarantine THEN Names ELSE {"L", "S"}

Move(from, to) ==
    /\ from \in Reachable /\ to \in Reachable /\ from /= to
    /\ at[from] /= None /\ at[to] = None
    /\ at' = [at EXCEPT ![to] = at[from], ![from] = None]
    /\ UNCHANGED <<pc, created, deleted, lost>>

Create(n) ==
    /\ n \in Reachable /\ ~created /\ at[n] = None
    /\ at' = [at EXCEPT ![n] = "o2"]
    /\ created' = TRUE
    /\ UNCHANGED <<pc, deleted, lost>>

Devtrim == Check \/ RenameToQuarantine \/ Verify \/ Unlink \/ RestoreCheck \/ Restore
Other == \/ \E f, t \in Names : Move(f, t)
         \/ \E n \in Names : Create(n)

Next == Devtrim \/ Other

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ at \in [Names -> Objects \cup {None}]
    /\ deleted \subseteq Objects /\ lost \subseteq Objects

(* Only the approved object is ever removed.                                 *)
DeletesOnlyApproved == deleted \subseteq {"o1"}

(* No rename (to quarantine or back) overwrites an object another process   *)
(* put at the destination: nothing devtrim did not approve disappears.      *)
NothingClobbered == lost = {}

(* An object devtrim does not remove keeps a name: it is never stranded     *)
(* unnamed (objects are created only by Create, removed only by Unlink).     *)
NoObjectVanishes ==
    \A o \in Objects :
        (o = "o1" \/ created) /\ o \notin deleted /\ o \notin lost =>
            \E n \in Names : at[n] = o

(* Positive control (must FAIL): the approved file is removed.               *)
NeverDeletes == deleted = {}
====
