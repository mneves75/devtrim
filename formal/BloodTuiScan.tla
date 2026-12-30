---- MODULE BloodTuiScan ----
EXTENDS Naturals

\* blood/tui.blood. Two aggregate scans, a single producer and one FIFO.
\* Messages 1..10 are tallies. Message 11 carries the complete report.
\* Back leaves the worker alive. Its reply must drain before the next scan.
CONSTANT Fault
VARIABLES phase, round, sent, received, shown, published, partial, warned, abandoned
vars == <<phase, round, sent, received, shown, published, partial, warned, abandoned>>
Categories == 10
Final == Categories + 1
Capacity == IF Fault = "ShortQueue" THEN Categories ELSE Final

Init ==
    /\ phase = "Ready" /\ round = 0
    /\ sent = 0 /\ received = 0 /\ shown = 0 /\ published = 0
    /\ partial = FALSE /\ warned = FALSE /\ abandoned = FALSE

Start ==
    /\ phase = "Ready" /\ round < 2
    /\ phase' = "Watching" /\ round' = round + 1
    /\ sent' = 0 /\ received' = 0 /\ abandoned' = FALSE
    /\ shown' = IF Fault = "KeepCount" THEN shown ELSE 0
    /\ partial' \in BOOLEAN
    /\ warned' = FALSE
    /\ UNCHANGED published

Send ==
    /\ phase # "Ready" /\ sent < Final
    /\ sent' = sent + 1
    /\ UNCHANGED <<phase, round, received, shown, published, partial, warned, abandoned>>

Back ==
    /\ phase = "Watching"
    /\ phase' = IF Fault = "ReleaseEarly" THEN "Ready" ELSE "Draining"
    /\ abandoned' = TRUE
    /\ UNCHANGED <<round, sent, received, shown, published, partial, warned>>

Tally ==
    /\ received < sent /\ received < Categories
    /\ received' = received + 1
    /\ shown' = IF phase = "Watching" THEN shown + 1 ELSE shown
    /\ published' = IF Fault = "PublishTally" THEN round ELSE published
    /\ UNCHANGED <<phase, round, sent, partial, warned, abandoned>>

Finish ==
    /\ received = Categories /\ sent = Final
    /\ received' = Final /\ phase' = "Ready"
    /\ published' = IF phase = "Watching" \/ Fault = "AcceptLate"
                      THEN round ELSE published
    /\ warned' = (phase = "Watching" /\ partial /\ Fault # "HideFailure")
    /\ UNCHANGED <<round, sent, shown, partial, abandoned>>

Done == phase = "Ready" /\ round = 2 /\ UNCHANGED vars
Next == Start \/ Send \/ Back \/ Tally \/ Finish \/ Done
Spec == Init /\ [][Next]_vars

RoomForReply == sent <= received + Capacity
IdleDrained == (phase = "Ready" /\ round > 0) => received = Final
MatchingCount == phase = "Watching" => shown = received
ReportOnly == (round > 0 /\ published = round) => received = Final
PartialVisible == (round > 0 /\ published = round /\ partial) => warned
NoLatePublish == abandoned => published # round
NeverFull == sent < received + Final
NeverRescanned == ~(round = 2 /\ published = 2)
NeverAbandoned == ~(round = 1 /\ phase = "Ready" /\ published = 0)
====
