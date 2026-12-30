---- MODULE BloodGuardedMove ----
EXTENDS Naturals

\* blood-desktop/approval.blood dispatch_plan, blood/apply.blood
\* send_reviewed and blood/desktop.blood desktop_confirmed.
\* One reviewed Trash directory, no permanent or installer branch.
\* At most one initial CLI apply invocation. After an unresolved
\* attempt, allow one NEW user request following a restart, with the same
\* retained journal. No manual repair or concurrent writer. A receipt is
\* an input from the native guard. Neither file identity nor Foundation
\* behavior, journal storage, JSON parsing or digest computation is proved.
CONSTANT Fault
VARIABLES pc, approved, log, fresh, dispatched, sink, validReply, matches, later, sends
vars == <<pc, approved, log, fresh, dispatched, sink, validReply, matches, later, sends>>

Init ==
    /\ pc = "Pair"
    /\ approved \in BOOLEAN
    /\ log = "Clear"
    /\ fresh = FALSE
    /\ dispatched = FALSE
    /\ sink = "None"
    /\ validReply = FALSE
    /\ matches = FALSE
    /\ later = FALSE
    /\ sends = 0

\* A failed ticket or sibling CLI check never sends --apply. The version
\* probe is read-only and does not count as a cleanup invocation.
Pair ==
    /\ pc = "Pair"
    /\ pc' \in {"NotStarted", "Review"}
    /\ sends' = IF pc' = "Review" THEN 1 ELSE 0
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply, matches, later>>

\* approved abstracts confirmation, matching digest, complete supported
\* bindings and preflight. Refused denotes a validated exit-1 unapplied Report.
Review ==
    /\ pc = "Review"
    /\ pc' = IF approved \/ Fault = "BypassReview" THEN "Begin" ELSE "Refused"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply, matches, later, sends>>

\* Only a durable attempt allows a second recheck under the journal lock.
Begin ==
    /\ pc = "Begin"
    /\ log' = IF Fault = "SkipAttempt" THEN "Clear" ELSE "Pending"
    /\ pc' = "Check"
    /\ UNCHANGED <<approved, fresh, dispatched, sink, validReply, matches, later, sends>>

Check ==
    /\ pc = "Check"
    /\ fresh' \in BOOLEAN
    /\ pc' = IF fresh' \/ Fault = "Stale" THEN "Dispatch" ELSE "Finish"
    /\ UNCHANGED <<approved, log, dispatched, sink, validReply, matches, later, sends>>

Dispatch ==
    /\ pc = "Dispatch"
    /\ dispatched' = TRUE
    /\ sink' \in {"Receipt", "NativeRefusal", "Lost"}
    /\ pc' = IF sink' = "Lost" /\ Fault # "InventReceipt" THEN "Unknown" ELSE "Finish"
    /\ UNCHANGED <<approved, log, fresh, validReply, matches, later, sends>>

\* A failed recheck or a known native refusal closes the attempt as an
\* error. The CLI returns an applied outcome with errors, so the Desktop
\* cannot classify this as an unapplied plan refusal.
Finish ==
    /\ pc = "Finish"
    /\ log' = IF sink \in {"Receipt", "Lost"} THEN "Ok" ELSE "Error"
    /\ pc' = IF log' = "Ok" THEN "Reply" ELSE "Unknown"
    /\ UNCHANGED <<approved, fresh, dispatched, sink, validReply, matches, later, sends>>

\* validReply abstracts exit 0 and the complete success envelope.
\* matches checks the ordered result and finding paths against the ticket,
\* plus summary.bytes_trashed_estimate against the selected byte count.
Reply ==
    /\ pc = "Reply"
    /\ validReply' \in BOOLEAN
    /\ matches' \in BOOLEAN
    /\ pc' = IF (validReply' \/ Fault = "IgnoreReply") /\ (matches' \/ Fault = "IgnoreSelection")
                THEN "Completed" ELSE "Unknown"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, later, sends>>

\* Includes crash before dispatch, failed result append after a receipt,
\* or transport loss. No successful result is synthesized on these paths.
Interrupt ==
    /\ pc \in {"Review", "Begin", "Check", "Dispatch", "Finish"}
    /\ pc' = IF Fault = "FalseRefusal" /\ dispatched THEN "Refused" ELSE "Unknown"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply, matches, later, sends>>

\* The CLI reads retained generations at journal_begin on the next request.
Restart ==
    /\ pc = "Unknown" /\ log = "Pending" /\ ~later
    /\ later' = TRUE /\ sends' = sends + 1
    /\ pc' = IF Fault = "ForgetPending" THEN "Begin" ELSE "Blocked"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply, matches>>

Retry ==
    /\ Fault = "Retry" /\ pc = "Unknown" /\ sink = "Lost" /\ sends = 1
    /\ sends' = sends + 1 /\ pc' = "Begin"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply, matches, later>>

Done == /\ pc \in {"NotStarted", "Completed", "Unknown", "Refused", "Blocked"}
        /\ UNCHANGED vars
Next == Pair \/ Review \/ Begin \/ Check \/ Dispatch \/ Finish \/ Reply \/ Interrupt \/ Restart \/ Retry \/ Done
Spec == Init /\ [][Next]_vars

ApprovedOnly == (pc = "Begin" \/ dispatched) => approved
AttemptFirst == dispatched => log # "Clear"
FreshAfterAttempt == dispatched => fresh
ReceiptOnly == /\ (log = "Ok" \/ pc = "Completed") => sink = "Receipt"
               /\ (sink = "Lost" /\ log # "Clear") => log = "Pending"
ReplyRequired == pc = "Completed" => (validReply /\ log = "Ok")
SelectionRequired == pc = "Completed" => matches
RefusalIsPreflight == pc = "Refused" => (~approved /\ log = "Clear" /\ ~dispatched)
PendingBlocks == later => (pc = "Blocked" /\ log = "Pending")
NoRetry == sends = (IF pc \in {"Pair", "NotStarted"} THEN 0 ELSE IF later THEN 2 ELSE 1)

NeverNotStarted == pc # "NotStarted"
NeverMismatch == ~(pc = "Unknown" /\ log = "Ok" /\ validReply /\ ~matches)
NeverSuccess == pc # "Completed"
NeverRefused == pc # "Refused"
NeverStale == ~(pc = "Unknown" /\ log = "Error" /\ ~dispatched)
NeverNativeRefusal == ~(pc = "Unknown" /\ log = "Error" /\ sink = "NativeRefusal")
NeverLostReceipt == ~(pc = "Blocked" /\ sink = "Lost")
NeverLostReply == ~(pc = "Unknown" /\ log = "Ok" /\ ~validReply)
NeverInterruptedFinish == ~(pc = "Blocked" /\ sink = "Receipt")
====
