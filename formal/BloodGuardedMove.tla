---- MODULE BloodGuardedMove ----
EXTENDS Naturals

\* One reviewed target, one paired CLI invocation. After an unresolved
\* attempt, allow one NEW user request following a restart, with the same
\* retained journal. No manual repair or concurrent writer. A receipt is
\* an input from the native guard. Neither file identity nor Foundation
\* behavior, journal storage, JSON parsing or digest computation is proved.
CONSTANT Fault
VARIABLES pc, approved, log, fresh, dispatched, sink, validReply, later, sends
vars == <<pc, approved, log, fresh, dispatched, sink, validReply, later, sends>>

Init ==
    /\ pc = "Review"
    /\ approved \in BOOLEAN
    /\ log = "Clear"
    /\ fresh = FALSE
    /\ dispatched = FALSE
    /\ sink = "None"
    /\ validReply = FALSE
    /\ later = FALSE
    /\ sends = 1

\* approved abstracts confirmation, matching digest, complete supported
\* bindings and preflight. Refused denotes a validated unapplied Report.
Review ==
    /\ pc = "Review"
    /\ pc' = IF approved \/ Fault = "BypassReview" THEN "Begin" ELSE "Refused"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply, later, sends>>

\* Only a durable attempt allows a second recheck under the journal lock.
Begin ==
    /\ pc = "Begin"
    /\ log' = IF Fault = "SkipAttempt" THEN "Clear" ELSE "Pending"
    /\ pc' = "Check"
    /\ UNCHANGED <<approved, fresh, dispatched, sink, validReply, later, sends>>

Check ==
    /\ pc = "Check"
    /\ fresh' \in BOOLEAN
    /\ pc' = IF fresh' \/ Fault = "Stale" THEN "Dispatch" ELSE "Finish"
    /\ UNCHANGED <<approved, log, dispatched, sink, validReply, later, sends>>

Dispatch ==
    /\ pc = "Dispatch"
    /\ dispatched' = TRUE
    /\ sink' \in {"Receipt", "NativeRefusal", "Lost"}
    /\ pc' = IF sink' = "Lost" /\ Fault # "InventReceipt" THEN "Unknown" ELSE "Finish"
    /\ UNCHANGED <<approved, log, fresh, validReply, later, sends>>

\* A failed recheck or a known native refusal closes the attempt as an
\* error. The CLI returns an applied outcome with errors, so the Desktop
\* cannot classify this as an unapplied plan refusal.
Finish ==
    /\ pc = "Finish"
    /\ log' = IF sink \in {"Receipt", "Lost"} THEN "Ok" ELSE "Error"
    /\ pc' = IF log' = "Ok" THEN "Reply" ELSE "Unknown"
    /\ UNCHANGED <<approved, fresh, dispatched, sink, validReply, later, sends>>

\* A verified receipt alone does not establish delivery of an exact,
\* complete successful CLI result to the paired Desktop.
Reply ==
    /\ pc = "Reply"
    /\ validReply' \in BOOLEAN
    /\ pc' = IF validReply' \/ Fault = "IgnoreReply" THEN "Success" ELSE "Unknown"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, later, sends>>

\* Includes crash before dispatch, failed result append after a receipt,
\* or transport loss. No successful result is synthesized on these paths.
Interrupt ==
    /\ pc \in {"Review", "Begin", "Check", "Dispatch", "Finish"}
    /\ pc' = IF Fault = "FalseRefusal" /\ dispatched THEN "Refused" ELSE "Unknown"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply, later, sends>>

\* The CLI reads retained generations at journal_begin on the next request.
Restart ==
    /\ pc = "Unknown" /\ log = "Pending" /\ ~later
    /\ later' = TRUE /\ sends' = sends + 1
    /\ pc' = IF Fault = "ForgetPending" THEN "Begin" ELSE "Blocked"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply>>

Retry ==
    /\ Fault = "Retry" /\ pc = "Unknown" /\ sink = "Lost" /\ sends = 1
    /\ sends' = sends + 1 /\ pc' = "Begin"
    /\ UNCHANGED <<approved, log, fresh, dispatched, sink, validReply, later>>

Done == /\ pc \in {"Success", "Unknown", "Refused", "Blocked"}
        /\ UNCHANGED vars
Next == Review \/ Begin \/ Check \/ Dispatch \/ Finish \/ Reply \/ Interrupt \/ Restart \/ Retry \/ Done
Spec == Init /\ [][Next]_vars

ApprovedOnly == (pc = "Begin" \/ dispatched) => approved
AttemptFirst == dispatched => log # "Clear"
FreshAfterAttempt == dispatched => fresh
ReceiptOnly == /\ (log = "Ok" \/ pc = "Success") => sink = "Receipt"
               /\ (sink = "Lost" /\ log # "Clear") => log = "Pending"
ReplyRequired == pc = "Success" => (validReply /\ log = "Ok")
RefusalIsPreflight == pc = "Refused" => (~approved /\ log = "Clear" /\ ~dispatched)
PendingBlocks == later => (pc = "Blocked" /\ log = "Pending")
NoRetry == sends = (IF later THEN 2 ELSE 1)

NeverSuccess == pc # "Success"
NeverRefused == pc # "Refused"
NeverStale == ~(pc = "Unknown" /\ log = "Error" /\ ~dispatched)
NeverNativeRefusal == ~(pc = "Unknown" /\ log = "Error" /\ sink = "NativeRefusal")
NeverLostReceipt == ~(pc = "Blocked" /\ sink = "Lost")
NeverLostReply == ~(pc = "Unknown" /\ log = "Ok")
NeverInterruptedFinish == ~(pc = "Blocked" /\ sink = "Receipt")
====
