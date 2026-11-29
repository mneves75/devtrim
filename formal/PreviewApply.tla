---- MODULE PreviewApply ----
(***************************************************************************)
(* The finding lifecycle: preview, selection, approval, apply.             *)
(*                                                                         *)
(* A scan records each target with the device/inode identity it observed   *)
(* (Finding::with_identity). The TUI selection only narrows the displayed  *)
(* findings; approval binds the exact plan, and run_loop applies only      *)
(* while approved_plan_matches (tui.rs:1864) still holds. Apply consumes   *)
(* exactly the approved findings and never rescans (app.rs run_op,         *)
(* tui.rs run_apply). The sink (apply_verified_finding, remove_path)       *)
(* refuses a target whose identity no longer matches. Another process may *)
(* replace what a path holds at any time.                                  *)
(*                                                                         *)
(* The sink's check and its removal are one step unless SinkWindow: for    *)
(* the permanent path the quarantine model (Quarantine.tla) justifies      *)
(* that; the Trash move is path-based after its last identity check, a    *)
(* documented residual window (SECURITY.md).                               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    IdentityCheck,  \* the sink compares the previewed identity (code: TRUE)
    NoRescan,       \* apply uses the previewed findings (code: TRUE)
    PlanMatch,      \* apply requires the approval to match the selection (code: TRUE)
    SinkWindow      \* a path change fits between the check and the removal (limit)

Paths == {"p1", "p2"}
Objects == {"o1", "o2", "f"}
None == "none"

VARIABLES
    at,         \* at[p]: the object at path p
    created,    \* the other process created its object f
    phase,      \* preview, select, confirm, apply, done
    findings,   \* previewed findings: <<path, identity>>
    selection,  \* the findings the user keeps
    approved,   \* the plan the approval was given for
    selAtApply, \* the selection displayed when apply started
    pending,    \* findings apply has still to handle
    checked,    \* the finding the sink checked and is about to remove ({} or one)
    removed     \* objects the sink removed

vars == <<at, created, phase, findings, selection, approved, selAtApply, pending,
          checked, removed>>

Init ==
    /\ at = [p \in Paths |-> IF p = "p1" THEN "o1" ELSE "o2"]
    /\ created = FALSE
    /\ phase = "preview"
    /\ findings = {}
    /\ selection = {}
    /\ approved = {}
    /\ selAtApply = {}
    /\ pending = {}
    /\ checked = {}
    /\ removed = {}

Observe == {<<p, at[p]>> : p \in {q \in Paths : at[q] /= None}}

Preview ==
    /\ phase = "preview"
    /\ findings' = Observe
    /\ selection' = Observe
    /\ phase' = "select"
    /\ UNCHANGED <<at, created, approved, selAtApply, pending, checked, removed>>

\* Space / A in the results: leave a finding out, or put it back.
Toggle(f) ==
    /\ phase \in {"select", "confirm"}
    /\ f \in findings
    /\ selection' = IF f \in selection THEN selection \ {f} ELSE selection \cup {f}
    /\ UNCHANGED <<at, created, phase, findings, approved, selAtApply, pending, checked, removed>>

\* The typed or y/N approval, given for the plan displayed at that moment.
Approve ==
    /\ phase = "select"
    /\ approved' = selection
    /\ phase' = "confirm"
    /\ UNCHANGED <<at, created, findings, selection, selAtApply, pending, checked, removed>>

\* run_loop: Intent::Apply(plan) runs only while approved_plan_matches.
StartApply ==
    /\ phase = "confirm"
    /\ ~PlanMatch \/ approved = selection
    /\ selAtApply' = selection
    /\ pending' = IF NoRescan THEN approved ELSE Observe
    /\ phase' = "apply"
    /\ UNCHANGED <<at, created, findings, selection, approved, checked, removed>>

Remove(f) ==
    /\ removed' = IF at[f[1]] /= None THEN removed \cup {at[f[1]]} ELSE removed
    /\ at' = [at EXCEPT ![f[1]] = None]

\* The sink for one finding: identity check, then removal.
Sink(f) ==
    /\ phase = "apply" /\ checked = {} /\ f \in pending
    /\ pending' = pending \ {f}
    /\ IF ~IdentityCheck \/ at[f[1]] = f[2]
       THEN IF SinkWindow
            THEN /\ checked' = {f}
                 /\ UNCHANGED <<at, removed>>
            ELSE /\ Remove(f)
                 /\ UNCHANGED checked
       ELSE UNCHANGED <<at, removed, checked>>
    /\ UNCHANGED <<created, phase, findings, selection, approved, selAtApply>>

\* The path-based Trash move after the check (SinkWindow only).
MoveByPath ==
    /\ checked /= {}
    /\ \E f \in checked : Remove(f)
    /\ checked' = {}
    /\ UNCHANGED <<created, phase, findings, selection, approved, selAtApply, pending>>

Finish ==
    /\ phase = "apply" /\ pending = {} /\ checked = {}
    /\ phase' = "done"
    /\ UNCHANGED <<at, created, findings, selection, approved, selAtApply, pending, checked, removed>>

\* Another process moves what a path holds away and puts its own object there.
Replace(p) ==
    /\ ~created
    /\ at' = [at EXCEPT ![p] = "f"]
    /\ created' = TRUE
    /\ UNCHANGED <<phase, findings, selection, approved, selAtApply, pending, checked, removed>>

Next ==
    \/ Preview \/ Approve \/ StartApply \/ MoveByPath \/ Finish
    \/ \E f \in findings : Toggle(f)
    \/ \E f \in pending : Sink(f)
    \/ \E p \in Paths : Replace(p)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ at \in [Paths -> Objects \cup {None}]
    /\ selection \subseteq findings /\ removed \subseteq Objects

Ids(fs) == {f[2] : f \in fs}

(* Only an object the preview showed is ever removed: a later scan or an    *)
(* object put at a previewed path grants nothing.                           *)
RemovesOnlyPreviewed == removed \subseteq Ids(findings)

(* Only an object the user kept selected when apply started is removed:    *)
(* a finding left out after the approval stays.                             *)
RemovesOnlySelected == phase \in {"apply", "done"} => removed \subseteq Ids(selAtApply)

(* Positive control (must FAIL): an approved object is removed.              *)
NeverRemoves == removed = {}
====
