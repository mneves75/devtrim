---- MODULE BloodCommand ----
EXTENDS Naturals

\* apply.blood, docker_apply.blood, simulator_apply.blood. Two ordered
\* targets after disclosure removal and ranking. A selected prefix models
\* both a full clean and a smaller free plan. Only batches containing a
\* command are in scope. File abstracts the separate BloodGuardedMove sink.
\* Pairs are typed bindings and abstract identities, never labels or argv.
CONSTANT Fault
VARIABLES pc, batch, selected, access, last, valid, index, pending, fresh, sent, reply, later
vars == <<pc, batch, selected, access, last, valid, index, pending, fresh, sent, reply, later>>
Image == <<"DockerImages", 1>>
Builder == <<"DockerBuilder", 1>>
Device == <<"Simulator", 1>>
File == <<"Filesystem", 1>>
Empty == <<"None", 0>>
Other(subject) == <<subject[1], 2>>
FinalSubject == IF selected = 2 THEN batch[2] ELSE batch[1]
Source == IF index = selected THEN last ELSE batch[index]

Init ==
    /\ pc = "Review"
    /\ batch \in {<<Image, Builder>>, <<Device, Image>>, <<Builder, Device>>,
                  <<Device, File>>, <<File, Image>>}
    /\ selected \in 0..2
    /\ access \in {"CLI", "OtherSurface", "Declined", "DigestMismatch"}
    /\ index = 1 /\ last = Empty /\ valid = FALSE /\ pending = Empty
    /\ fresh = FALSE /\ sent = Empty /\ reply = "None" /\ later = FALSE

\* A filesystem-only prefix is outside this command model. CLI means a
\* confirmed CLI disposition with all required digest checks satisfied.
Review ==
    /\ pc = "Review"
    /\ pc' = IF selected = 0 \/ (selected = 1 /\ batch[1] = File) THEN "Skipped"
             ELSE IF access = "CLI" \/ Fault = "Bypass" THEN "Preflight" ELSE "Refused"
    /\ UNCHANGED <<batch, selected, access, last, valid, index, pending, fresh, sent, reply, later>>

\* Place the adverse source on the last selected row. All earlier rows
\* match by construction. valid covers scope, uniqueness, sizes, protection
\* and current evidence for the entire selection, including filesystem rows.
Preflight ==
    /\ pc = "Preflight"
    /\ last' \in {Empty, FinalSubject, Other(FinalSubject)}
    /\ valid' \in BOOLEAN
    /\ pc' = IF (valid' /\ last' = FinalSubject) \/ (Fault = "FirstOnly" /\ selected = 2)
             THEN "Begin" ELSE "Refused"
    /\ UNCHANGED <<batch, selected, access, index, pending, fresh, sent, reply, later>>

Begin ==
    /\ pc = "Begin"
    /\ pc' = IF pending # Empty /\ Fault # "Replay" THEN "Blocked" ELSE "Recheck"
    /\ pending' = IF pc' = "Blocked" \/ Fault = "SkipAttempt" THEN pending ELSE Source
    /\ UNCHANGED <<batch, selected, access, last, valid, index, fresh, sent, reply, later>>

\* A new observation under the pending ticket, not a lease on the daemon
\* or device. The external subject may still change after this observation.
Recheck ==
    /\ pc = "Recheck" /\ fresh' \in BOOLEAN
    /\ pc' = IF fresh' \/ Fault = "SkipCheck" THEN "Dispatch" ELSE "Finish"
    /\ reply' = IF pc' = "Finish" THEN "Refused" ELSE "None"
    /\ UNCHANGED <<batch, selected, access, last, valid, index, pending, sent, later>>

Dispatch ==
    /\ pc = "Dispatch"
    /\ sent' = IF Fault = "Substitute" /\ Source # File THEN Other(Source) ELSE Source
    /\ reply' \in {"OK", "Error", "Lost"}
    /\ pc' = IF reply' # "Lost" THEN "Finish"
             ELSE IF Fault = "TrustLost" THEN "Complete" ELSE "Unknown"
    /\ UNCHANGED <<batch, selected, access, last, valid, index, pending, fresh, later>>

\* A known child exit or an under-lock veto closes one pair. Failure to
\* record even a known result can instead leave an interrupted attempt.
Finish ==
    /\ pc = "Finish" /\ pending' = Empty
    /\ pc' = IF reply # "OK" /\ (Fault # "Continue" \/ index = selected) THEN "Stopped"
             ELSE IF index < selected THEN "Advance" ELSE "Complete"
    /\ UNCHANGED <<batch, selected, access, last, valid, index, fresh, sent, reply, later>>

Interrupt ==
    /\ pc = "Finish" /\ pc' = "Unknown"
    /\ UNCHANGED <<batch, selected, access, last, valid, index, pending, fresh, sent, reply, later>>

Advance ==
    /\ pc = "Advance" /\ index' = index + 1 /\ pc' = "Begin"
    /\ fresh' = FALSE /\ sent' = Empty /\ reply' = "None"
    /\ UNCHANGED <<batch, selected, access, last, valid, pending, later>>

\* A new, otherwise admissible CLI invocation consults the same journal.
Restart ==
    /\ pc = "Unknown" /\ ~later /\ later' = TRUE /\ pc' = "Begin"
    /\ UNCHANGED <<batch, selected, access, last, valid, index, pending, fresh, sent, reply>>

Done == pc \in {"Skipped", "Refused", "Stopped", "Complete", "Blocked", "Unknown"} /\ UNCHANGED vars
Next == Review \/ Preflight \/ Begin \/ Recheck \/ Dispatch \/ Finish \/ Interrupt \/ Advance \/ Restart \/ Done
Spec == Init /\ [][Next]_vars

Admitted == pc \notin {"Review", "Skipped", "Preflight", "Refused"}
CLIOnly == Admitted => (access = "CLI" /\ index <= selected)
WholePlan == Admitted => (valid /\ last = FinalSubject)
TicketFirst == pc \in {"Recheck", "Dispatch", "Finish", "Unknown"} => pending = batch[index]
ExactBinding == sent # Empty => sent = batch[index]
FreshOnly == (pc = "Dispatch" \/ sent # Empty) => fresh
DurableSuccess == reply = "OK" /\ sent # Empty /\ pending = Empty
StopOnError == pc = "Advance" => DurableSuccess
ReceiptOnly == pc = "Complete" => (DurableSuccess /\ index = selected)
PendingBlocks == later => (pc \in {"Begin", "Blocked"} /\ pending # Empty)

NeverMixed == ~(pc = "Complete" /\ index = 2 /\ batch = <<Device, Image>>)
NeverPrefix == ~(pc = "Complete" /\ selected = 1 /\ sent = Builder)
NeverBadTail == ~(pc = "Refused" /\ selected = 2 /\ valid /\ last = Empty)
NeverStale == ~(pc = "Stopped" /\ reply = "Refused" /\ index = 1 /\ selected = 2)
NeverLost == ~(pc = "Blocked" /\ reply = "Lost")
NeverInterrupted == ~(pc = "Blocked" /\ reply = "OK")
====
