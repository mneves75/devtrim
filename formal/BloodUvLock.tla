---- MODULE BloodUvLock ----
EXTENDS Naturals

\* One uv cache, one Trash attempt, one possible competing lock holder.
\* Abstract observations of send_reviewed and move_in_home, not a proof
\* of filesystem identity, snapshot traversal, flock or Foundation.
CONSTANT Fault
VARIABLES pc, existed, admitted, created, busy, held, evidence, receipt
vars == <<pc, existed, admitted, created, busy, held, evidence, receipt>>

Init ==
    /\ pc = "Admission" /\ existed \in BOOLEAN
    /\ admitted = FALSE /\ created = FALSE /\ busy = FALSE /\ held = FALSE
    /\ evidence = "Unchecked" /\ receipt = "None"

\* Admission requires a journaled attempt and successful sink preflight.
Admit ==
    /\ pc = "Admission"
    /\ admitted' \in BOOLEAN
    /\ pc' = IF admitted' THEN "Open" ELSE "Refused"
    /\ created' = (Fault = "EarlyCreate" /\ ~existed)
    /\ UNCHANGED <<existed, busy, held, evidence, receipt>>

\* Open the real .lock or create it exclusively. Losing a subsequent
\* nonblocking flock does not authorize unlinking a newly created lock.
Open ==
    /\ pc = "Open" /\ pc' = "Acquire"
    /\ created' = ~existed
    /\ UNCHANGED <<existed, admitted, busy, held, evidence, receipt>>

Acquire ==
    /\ pc = "Acquire" /\ busy' \in BOOLEAN
    /\ held' = ~busy'
    /\ pc' = IF busy' /\ Fault # "IgnoreBusy" THEN "Refused" ELSE "Inspect"
    /\ UNCHANGED <<existed, admitted, created, evidence, receipt>>

\* The old inode can still be locked after replacement. MarkerInvalid
\* means the under-lock snapshot rejects the new evidence, e.g. a
\* nonempty sdists-vN/.git. No marker identity across preview is assumed.
Inspect ==
    /\ pc = "Inspect"
    /\ evidence' \in {"Valid", "LockReplaced", "MarkerInvalid"}
    /\ pc' = IF evidence' = "Valid" \/ Fault = "SkipCheck" THEN "Dispatch" ELSE "Refused"
    /\ held' = (held /\ pc' = "Dispatch")
    /\ UNCHANGED <<existed, admitted, created, busy, receipt>>

\* Consider only calls that may have moved the cache. An intact native
\* refusal and journal recovery are covered separately by BloodGuardedMove.
Dispatch ==
    /\ pc = "Dispatch" /\ pc' = "Receipt"
    /\ receipt' \in {"Match", "Missing", "WrongRoot", "LockReplaced"}
    /\ held' = (held /\ Fault # "EarlyUnlock")
    /\ UNCHANGED <<existed, admitted, created, busy, evidence>>

Verify ==
    /\ pc = "Receipt"
    /\ pc' = IF receipt = "Match" \/ Fault = "TrustReply" THEN "Success" ELSE "Unknown"
    /\ held' = FALSE
    /\ UNCHANGED <<existed, admitted, created, busy, evidence, receipt>>

Done == pc \in {"Refused", "Success", "Unknown"} /\ UNCHANGED vars
Next == Admit \/ Open \/ Acquire \/ Inspect \/ Dispatch \/ Verify \/ Done
Spec == Init /\ [][Next]_vars

AdmissionFirst == created => admitted
ContentionRefused == busy => pc = "Refused"
RecheckRequired == evidence \in {"LockReplaced", "MarkerInvalid"} => pc = "Refused"
HeldThroughReceipt == pc \in {"Dispatch", "Receipt"} => held
VerifiedOutcome == pc \in {"Success", "Unknown"} => ((pc = "Success") = (receipt = "Match"))

NeverCreatedSuccess == ~(pc = "Success" /\ created)
NeverBusy == ~(pc = "Refused" /\ existed /\ busy)
NeverReplacedAfterMove == ~(pc = "Unknown" /\ receipt = "LockReplaced")
====
