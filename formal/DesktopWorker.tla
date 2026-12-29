---- MODULE DesktopWorker ----
EXTENDS Naturals

\* One valid review, one worker, at most one ApplyDone. The admission and
\* result channels are distinct. A successful send says nothing about disk.
CONSTANT Fault
VARIABLES phase, worker, sends, admitted, reply
vars == <<phase, worker, sends, admitted, reply>>

Init ==
    /\ phase = "Reviewing"
    /\ worker = "Up"
    /\ sends = 0
    /\ admitted = FALSE
    /\ reply = "None"

\* dispatch_confirmed_apply checks the send before it blocks tray quit.
Dispatch ==
    /\ phase = "Reviewing" \/ (Fault = "Retry" /\ phase = "Unknown")
    /\ sends' = sends + 1
    /\ admitted' = (admitted \/ worker = "Up")
    /\ phase' = IF worker = "Up" \/ Fault = "IgnoreRejection"
                   THEN "Applying" ELSE "Rejected"
    /\ UNCHANGED <<worker, reply>>

\* Both successful and failed subprocess results count as a known result.
Complete ==
    /\ phase = "Applying" /\ worker = "Up" /\ reply = "None"
    /\ reply' = "Queued"
    /\ UNCHANGED <<phase, worker, sends, admitted>>

Disconnect ==
    /\ worker = "Up"
    /\ worker' = "Down"
    /\ UNCHANGED <<phase, sends, admitted, reply>>

\* A poll drains the queue before handling disconnection. Observed means
\* that the UI polled after the sender dropped, even in the ignore mutant.
Poll ==
    /\ worker # "Observed"
    /\ worker = "Down" \/ reply = "Queued"
    /\ worker' = IF worker = "Down" THEN "Observed" ELSE worker
    /\ IF reply = "Queued" /\ ~(worker = "Down" /\ Fault = "DiscardReply")
          THEN /\ phase' = "Reported"
               /\ reply' = IF worker = "Down" THEN "DrainedAfterDrop" ELSE "Delivered"
          ELSE /\ reply' = reply
               /\ phase' = CASE phase = "Reviewing" -> "Closed"
                              [] phase = "Applying" /\ Fault # "IgnoreLoss" -> "Unknown"
                              [] OTHER -> phase
    /\ UNCHANGED <<sends, admitted>>

\* Terminal outcomes remain visible until the user dismisses the dialog.
Done == /\ worker = "Observed"
        /\ phase \in {"Rejected", "Closed", "Reported", "Unknown"}
        /\ UNCHANGED vars

Next == Dispatch \/ Complete \/ Disconnect \/ Poll \/ Done
Spec == Init /\ [][Next]_vars

OnlyAdmitted == (sends > 0 /\ ~admitted) => phase = "Rejected"
LossReleasesQuit == (worker = "Observed" /\ admitted /\ reply = "None") => phase = "Unknown"
KeepResult == (worker = "Observed" /\ reply # "None") => phase = "Reported"
OneAttempt == sends <= 1

NeverRejected == phase # "Rejected"
NeverUnknown == phase # "Unknown"
NeverDrainedAfterDrop == reply # "DrainedAfterDrop"

====
