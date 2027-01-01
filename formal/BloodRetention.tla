---- MODULE BloodRetention ----
EXTENDS Naturals

\* One reviewed Trash target. Ineligible history means a recent child;
\* ineligible release means an installer sentinel, a changed lock, current
\* package or tree. Only the descriptor protocol excludes a cooperating
\* installer. A newly active writer can still be observed after rename.
CONSTANT Fault
VARIABLES pc, kind, held, pending, rechecked, native, sent, receipt, retained
vars == <<pc, kind, held, pending, rechecked, native, sent, receipt, retained>>

Init ==
    /\ pc = "Approved" /\ kind \in {"History", "Release"}
    /\ held = FALSE /\ pending = FALSE /\ sent = FALSE
    /\ rechecked = FALSE /\ native = FALSE /\ receipt = FALSE /\ retained = FALSE

Acquire ==
    /\ pc = "Approved"
    /\ pc' \in IF kind = "Release" THEN {"Locked", "Busy"} ELSE {"Locked"}
    /\ held' = (kind = "Release" /\ pc' = "Locked")
    /\ UNCHANGED <<kind, pending, rechecked, native, sent, receipt, retained>>

Sync ==
    /\ pc = "Locked" /\ pc' = "Journaled"
    /\ pending' = (Fault # "NoAttempt")
    /\ UNCHANGED <<kind, held, rechecked, native, sent, receipt, retained>>

Recheck ==
    /\ pc = "Journaled" /\ rechecked' \in BOOLEAN
    /\ pc' = IF rechecked' \/ Fault = "SkipRecheck" THEN "Pinned" ELSE "Refused"
    /\ UNCHANGED <<kind, held, pending, native, sent, receipt, retained>>

Native ==
    /\ pc = "Pinned" /\ native' \in BOOLEAN
    /\ pc' = IF native' \/ Fault = "SkipNative" THEN "Dispatch" ELSE "Refused"
    /\ UNCHANGED <<kind, held, pending, rechecked, sent, receipt, retained>>

Move ==
    /\ pc = "Dispatch" /\ pc' = "Moved" /\ sent' = TRUE
    /\ held' = (held /\ Fault # "Unlock")
    /\ UNCHANGED <<kind, pending, rechecked, native, receipt, retained>>

\* Receipt identity and eligibility are separate. A resumed session can
\* have the right directory inode and still fail retention.
Verify ==
    /\ pc = "Moved" /\ receipt' \in BOOLEAN /\ retained' \in BOOLEAN
    /\ pc' = IF (receipt' \/ Fault = "WrongReceipt") /\
                (retained' \/ (kind = "History" /\ Fault = "TrustLate"))
             THEN "Verified" ELSE "Unknown"
    /\ UNCHANGED <<kind, held, pending, rechecked, native, sent>>

Finish ==
    /\ pc \in {"Verified", "Refused", "Unknown"}
    /\ pc' = IF pc = "Unknown" THEN "Investigate"
             ELSE IF pc = "Verified" THEN "Success" ELSE "Error"
    /\ held' = FALSE /\ pending' = (pc = "Unknown" /\ Fault # "Forget")
    /\ UNCHANGED <<kind, rechecked, native, sent, receipt, retained>>

Done == pc \in {"Success", "Error", "Busy", "Investigate"} /\ UNCHANGED vars
Next == Acquire \/ Sync \/ Recheck \/ Native \/ Move \/ Verify \/ Finish \/ Done
Spec == Init /\ [][Next]_vars

LockedUntilFinish == kind = "Release" /\ pc \notin {"Approved", "Busy", "Error", "Success", "Investigate"} => held
JournalFirst == pc \in {"Journaled", "Pinned", "Dispatch", "Moved", "Verified", "Unknown"} => pending
FreshReview == sent => rechecked
FinalGate == sent => native
MatchingReceipt == pc = "Success" => receipt
StillEligible == pc = "Success" => retained
AmbiguousStaysPending == pc = "Investigate" => pending
NeverHistory == ~(kind = "History" /\ pc = "Success")
NeverRelease == ~(kind = "Release" /\ pc = "Success")
NeverLate == ~(kind = "History" /\ pc = "Investigate" /\ receipt /\ ~retained)
NeverBusy == pc # "Busy"
NeverChanged == ~(kind = "Release" /\ pc = "Error" /\ rechecked /\ ~native)
====
