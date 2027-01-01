---- MODULE BloodBuildx ----
EXTENDS Naturals

\* One approved CLI row at a fixed local endpoint. BloodCommand covers
\* batch admission, journal recovery and outcomes. Here the attempt has
\* just been recorded. A and B are aliases with the same worker key.
\* All sizes are equal. Only the builder choice and worker ID can drift.
CONSTANT Fault
VARIABLES pc, layout, pin, listed, afterDU, config, sent
vars == <<pc, layout, pin, listed, afterDU, config, sent>>

Plan(builder, worker) == <<builder, worker, 10>>
Reviewed == Plan("A", 1)
Winner == IF layout = "BothPreferB" THEN "B" ELSE "A"
NoPlan == Plan("None", 0)
NoConfig == <<"None", {}>>

Init ==
    /\ pc = "Journaled"
    /\ layout \in {"OnlyA", "BothPreferA", "BothPreferB"}
    /\ pin \in {"Ready", "InvalidStore", "OpenFailed"}
    /\ listed = NoPlan /\ afterDU = NoPlan /\ config = NoConfig /\ sent = "None"

\* docker_refresh runs a fresh inventory. A duplicate worker key
\* contributes only the winner, never an additional prune operation.
List ==
    /\ pc = "Journaled"
    /\ pc' = IF pin = "InvalidStore" /\ Fault # "Unpinned" THEN "Refused" ELSE "DU"
    /\ listed' \in (IF pc' = "Refused" THEN {NoPlan} ELSE {Plan(Winner, 1), Plan(Winner, 2)})
    /\ UNCHANGED <<layout, pin, afterDU, config, sent>>

\* The listing precedes du. The worker may change during measurement
\* without changing either the installed instance or reclaimable bytes.
Measure ==
    /\ pc = "DU"
    /\ afterDU' \in {Reviewed, Plan("A", 2), Plan("B", 1)}
    /\ pc' = IF listed = Reviewed \/ (Fault = "SizeOnly" /\ listed[3] = Reviewed[3])
             THEN "Relist" ELSE "Refused"
    /\ UNCHANGED <<layout, pin, listed, config, sent>>

\* buildx_dispatch lists only the reviewed instance after du. The
\* observation is not a lease against later changes in the daemon.
Relist ==
    /\ pc = "Relist"
    /\ pc' = IF afterDU = Reviewed \/ Fault = "TrustDU"
             THEN "Open" ELSE "Refused"
    /\ UNCHANGED <<layout, pin, listed, afterDU, config, sent>>

\* The probe also used just A, but may have produced mutable client
\* state. A new synthetic directory for the prune contains only A.
Open ==
    /\ pc = "Open"
    /\ pc' = IF pin = "OpenFailed" /\ Fault # "Unpinned" THEN "Refused" ELSE "Dispatch"
    /\ config' = IF pin = "OpenFailed" THEN NoConfig
                 ELSE IF Fault = "Reuse" THEN <<"Probe", {"A"}>>
                 ELSE IF Fault = "All" /\ layout = "BothPreferA" THEN <<"New", {"A", "B"}>>
                 ELSE <<"New", {"A"}>>
    /\ UNCHANGED <<layout, pin, listed, afterDU, sent>>

Dispatch ==
    /\ pc = "Dispatch" /\ pc' = "Sent"
    /\ sent' = IF Fault = "Alias" /\ layout = "BothPreferA" THEN "B" ELSE Reviewed[1]
    /\ UNCHANGED <<layout, pin, listed, afterDU, config>>

Done == pc \in {"Sent", "Refused"} /\ UNCHANGED vars
Next == List \/ Measure \/ Relist \/ Open \/ Dispatch \/ Done
Spec == Init /\ [][Next]_vars

ReviewBound == pc \in {"Relist", "Open", "Dispatch", "Sent"} => listed = Reviewed
WorkersConfirmed == pc \in {"Open", "Dispatch", "Sent"} => afterDU = Reviewed
PinnedInputs ==
    /\ (pin = "InvalidStore" => pc \in {"Journaled", "Refused"})
    /\ (pc \in {"Dispatch", "Sent"} => pin = "Ready")
FreshOnly == pc \in {"Dispatch", "Sent"} /\ pin = "Ready" => config[1] = "New"
SingleBuilder == pc \in {"Dispatch", "Sent"} /\ pin = "Ready" => config[2] = {Reviewed[1]}
ReviewedBuilder == pc = "Sent" => sent = Reviewed[1]

NeverStable == ~(pc = "Sent" /\ layout = "OnlyA")
NeverAlias == ~(pc = "Sent" /\ layout = "BothPreferA")
NeverWrongAlias == ~(pc = "Refused" /\ pin = "Ready" /\ listed = Plan("B", 1) /\ afterDU = Reviewed)
NeverChanged == ~(pc = "Refused" /\ pin = "Ready" /\ listed = Plan("A", 2) /\ afterDU = Reviewed)
NeverDuringDU == ~(pc = "Refused" /\ pin = "Ready" /\ listed = Reviewed /\ afterDU = Plan("A", 2))
NeverUnpinned == ~(pc = "Refused" /\ pin = "OpenFailed" /\ listed = Reviewed /\ afterDU = Reviewed)
====
