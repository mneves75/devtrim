---- MODULE GrowthSnapshot ----
EXTENDS Naturals, Sequences

\* Each writer attempts one append. A successful rename publishes the
\* private file atomically. Failures before rename leave disk unchanged.
CONSTANTS Keep, LockWriter, RequireSync, Trim
Writers == 1..3
VARIABLES phase, staged, disk, committed, unsynced
vars == <<phase, staged, disk, committed, unsynced>>

Init ==
    /\ phase = [w \in Writers |-> "Idle"]
    /\ staged = [w \in Writers |-> <<>>]
    /\ disk = <<>>
    /\ committed = <<>>
    /\ unsynced = FALSE

Read(w) ==
    /\ phase[w] = "Idle"
    /\ ~LockWriter \/ (\A other \in Writers : phase[other] \notin {"Written", "Synced"})
    /\ phase' = [phase EXCEPT ![w] = "Written"]
    /\ staged' = [staged EXCEPT ![w] =
            Append(IF Trim /\ Len(disk) = Keep THEN Tail(disk) ELSE disk, w)]
    /\ UNCHANGED <<disk, committed, unsynced>>

Sync(w) ==
    /\ phase[w] = "Written"
    /\ phase' = [phase EXCEPT ![w] = "Synced"]
    /\ UNCHANGED <<staged, disk, committed, unsynced>>

Publish(w) ==
    /\ phase[w] = "Synced" \/ (~RequireSync /\ phase[w] = "Written")
    /\ phase' = [phase EXCEPT ![w] = "Published"]
    /\ disk' = staged[w]
    /\ committed' = Append(committed, w)
    /\ unsynced' = (unsynced \/ phase[w] # "Synced")
    /\ UNCHANGED staged

Abort(w) ==
    /\ phase[w] \in {"Written", "Synced"}
    /\ phase' = [phase EXCEPT ![w] = "Failed"]
    /\ UNCHANGED <<staged, disk, committed, unsynced>>

Next ==
    \/ \E w \in Writers : Read(w) \/ Sync(w) \/ Publish(w) \/ Abort(w)
    \/ UNCHANGED vars
Spec == Init /\ [][Next]_vars

LatestCommits ==
    disk = IF Len(committed) <= Keep THEN committed
           ELSE SubSeq(committed, Len(committed) - Keep + 1, Len(committed))
SyncedBeforePublish == ~unsynced
NeverRotated == Len(committed) <= Keep

====
