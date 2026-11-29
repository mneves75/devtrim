---- MODULE JournalWAL ----
(***************************************************************************)
(* The apply journal in src/journal.rs: write-ahead attempt/result pairs,  *)
(* shift-and-rename rotation, and the history reader.                      *)
(*                                                                         *)
(* An apply writes each item as journal::begin (take the shared flock on   *)
(* journal.lock, append the attempt, sync_data), the mutation, then        *)
(* JournalAttempt::finish (append the result, then drop the shared lock).  *)
(* Another devtrim process starting an apply runs check_writable, whose    *)
(* rotate_if_needed takes journal.lock exclusively WITHOUT waiting and     *)
(* skips the rotation if it is held; rotation shifts .2 to .3, .1 to .2,   *)
(* the journal to .1 (the oldest generation is overwritten). `history` and *)
(* trash-empty --only-devtrim read every generation under a BLOCKING       *)
(* exclusive lock (read_history_snapshot). The apply may crash at any      *)
(* point; the kernel then drops its flock.                                 *)
(*                                                                         *)
(* Generations are 0 (the live journal) .. Keep. One record is            *)
(* <<item, kind>>. Appends are atomic and durable here: the code holds an  *)
(* exclusive flock on the journal file for the write and syncs it.        *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    NItems,             \* items in one apply, taken in order 1..NItems
    Keep,               \* rotated generations kept (KEEP_ROTATED is 3)
    MaxRotations,       \* bound on rotations, to keep the space finite
    AttemptFirst,       \* begin precedes the mutation (code: TRUE)
    HoldUntilResult,    \* the shared lock is dropped after the result (code: TRUE)
    RotationTakesLock,  \* rotation needs journal.lock exclusively (code: TRUE)
    ReaderTakesLock     \* the history reader waits for journal.lock (code: TRUE)

ASSUME NItems \in Nat /\ Keep \in Nat /\ MaxRotations \in Nat

VARIABLES
    gens,       \* gens[g]: the records in generation g
    next,       \* the item (1..NItems) the apply works on
    apc,        \* apply step: idle, locked, attempted, mutated, resulted, done, crashed
    shared,     \* the apply holds journal.lock shared
    rotations,  \* rotations performed
    mutated,    \* items whose target was mutated
    attempted,  \* items whose attempt record was durably written
    liveOrphan  \* a history snapshot showed an attempt the apply was still finishing

vars == <<gens, next, apc, shared, rotations, mutated, attempted, liveOrphan>>

Gens == 0..Keep
Items == 1..NItems
Item == next

Init ==
    /\ gens = [g \in Gens |-> <<>>]
    /\ next = 1
    /\ apc = "idle"
    /\ shared = FALSE
    /\ rotations = 0
    /\ mutated = {}
    /\ attempted = {}
    /\ liveOrphan = FALSE

Log(record) == gens' = [gens EXCEPT ![0] = Append(gens[0], record)]

\* journal::begin: acquire_apply_lock (blocking shared flock). Rotation and the
\* reader hold the lock only within one atomic step here, so it is never held
\* exclusively when this step is taken.
Lock ==
    /\ apc = "idle" /\ next <= NItems
    /\ shared' = TRUE
    /\ apc' = IF AttemptFirst THEN "locked" ELSE "early"
    /\ UNCHANGED <<gens, next, rotations, mutated, attempted, liveOrphan>>

\* journal::begin continued: append_at writes and syncs the attempt.
WriteAttempt ==
    /\ apc \in {"locked", "mutated"}
    /\ (apc = "mutated") = ~AttemptFirst
    /\ Log(<<Item, "attempt">>)
    /\ attempted' = attempted \cup {Item}
    /\ apc' = IF AttemptFirst THEN "attempted" ELSE "attemptedLate"
    /\ UNCHANGED <<next, shared, rotations, mutated, liveOrphan>>

\* The deletion or typed command.
Mutate ==
    /\ apc \in {"attempted", "early"}
    /\ mutated' = mutated \cup {Item}
    /\ apc' = IF AttemptFirst THEN "mutated2" ELSE "mutated"
    /\ UNCHANGED <<gens, next, shared, rotations, attempted, liveOrphan>>

\* JournalAttempt::finish: finish_record_at appends the result; the attempt
\* (and its rotation_lock) is consumed afterwards.
WriteResult ==
    /\ apc \in {"mutated2", "attemptedLate", "unlockedEarly"}
    /\ apc = "unlockedEarly" \/ HoldUntilResult
    /\ Log(<<Item, "result">>)
    /\ apc' = "resulted"
    /\ UNCHANGED <<next, shared, rotations, mutated, attempted, liveOrphan>>

\* Mutation: the lock is released before the result is written.
EarlyUnlock ==
    /\ ~HoldUntilResult
    /\ apc \in {"mutated2", "attemptedLate"}
    /\ shared' = FALSE
    /\ apc' = "unlockedEarly"
    /\ UNCHANGED <<gens, next, rotations, mutated, attempted, liveOrphan>>

Unlock ==
    /\ apc = "resulted"
    /\ shared' = FALSE
    /\ next' = next + 1
    /\ apc' = IF next + 1 <= NItems THEN "idle" ELSE "done"
    /\ UNCHANGED <<gens, rotations, mutated, attempted, liveOrphan>>

\* The process dies (SIGKILL, power): the kernel drops its flock.
Crash ==
    /\ apc \notin {"idle", "done", "crashed"}
    /\ apc' = "crashed"
    /\ shared' = FALSE
    /\ UNCHANGED <<gens, next, rotations, mutated, attempted, liveOrphan>>

\* rotate_if_needed in another process's check_writable: non-blocking
\* exclusive lock; when it is held the rotation is skipped (no step).
Rotate ==
    /\ rotations < MaxRotations
    /\ gens[0] /= <<>>
    /\ ~shared \/ ~RotationTakesLock
    /\ gens' = [g \in Gens |-> IF g = 0 THEN <<>> ELSE gens[g - 1]]
    /\ rotations' = rotations + 1
    /\ UNCHANGED <<next, apc, shared, mutated, attempted, liveOrphan>>

Records == UNION {{gens[g][k] : k \in 1..Len(gens[g])} : g \in Gens}

\* Between its attempt and its result, the apply's current item.
InFlight ==
    IF apc \in {"attempted", "mutated2", "attemptedLate", "unlockedEarly"}
    THEN {Item} ELSE {}

\* read_history_snapshot: every generation read under the exclusive lock. A
\* snapshot showing an attempt without its result while that apply is still
\* going to write the result would report a live attempt as interrupted.
ReadHistory ==
    /\ ~shared \/ ~ReaderTakesLock
    /\ ~liveOrphan
    /\ liveOrphan' = \E i \in InFlight :
                        <<i, "attempt">> \in Records /\ <<i, "result">> \notin Records
    /\ UNCHANGED <<gens, next, apc, shared, rotations, mutated, attempted>>

Next ==
    \/ Lock \/ WriteAttempt \/ Mutate \/ WriteResult \/ EarlyUnlock \/ Unlock
    \/ Crash \/ Rotate \/ ReadHistory

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ next \in 1..(NItems + 1)
    /\ shared \in BOOLEAN /\ liveOrphan \in BOOLEAN
    /\ mutated \subseteq Items /\ attempted \subseteq Items
    /\ rotations \in 0..MaxRotations

(* Write-ahead: no target is mutated before its attempt record is durable,  *)
(* so a crash after any mutation leaves an attempt `history` can show.      *)
WriteAhead == mutated \subseteq attempted

(* A result never lands in another generation than its attempt: rotation    *)
(* cannot split a pair, so every generation reads as complete pairs plus   *)
(* attempts that really were interrupted.                                   *)
PairInOneGeneration ==
    \A g \in Gens : \A k \in 1..Len(gens[g]) :
        gens[g][k][2] = "result" =>
            \E j \in 1..(k - 1) : gens[g][j] = <<gens[g][k][1], "attempt">>

(* A history read never presents an attempt still being finished as         *)
(* interrupted.                                                             *)
NoLiveOrphanRead == ~liveOrphan

(* Positive control (must FAIL): a finished pair does get rotated into an   *)
(* older generation, so the rotation paths above are reached.               *)
NeverRotatesAPair ==
    ~\E g \in Gens \ {0} : \E k \in 1..Len(gens[g]) : gens[g][k][2] = "result"
====
