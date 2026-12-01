---- MODULE UvLockStop ----
(***************************************************************************)
(* uv cache lock + stop admission protocol in src/ops/caches.rs,           *)
(* src/safety.rs (lock_uv_cache), and src/journal.rs (admit, begin).       *)
(*                                                                         *)
(* Before touching `.cache/uv/.lock`, devtrim calls journal::admit(ctx)    *)
(* which refuses if `x` stop was requested. Otherwise it takes an          *)
(* exclusive non-blocking flock on `<cache>/.lock` (`UvCacheLock`), calls  *)
(* journal::begin (which consumes the admission), moves the cache to       *)
(* Trash, writes the journal result, and drops the lock.                   *)
(*                                                                         *)
(* Concurrent `uv` processes take shared flocks on `.lock` while running.  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxUv,            \* bound on concurrent uv processes holding shared flock
    TakeLock,         \* lock_uv_cache takes exclusive flock (code: TRUE)
    AdmitBeforeLock   \* journal::admit runs before lock_uv_cache (code: TRUE)

ASSUME MaxUv \in Nat

VARIABLES
    pc,               \* devtrim: idle, admitted, locked, begun, moving, moved, resulted, done, refused
    stopRequested,    \* user pressed x
    admitted,         \* Admission token is active in ApplyMonitor
    devtrimLocked,    \* exclusive flock held by devtrim
    uvHolders,        \* count of concurrent uv processes holding shared flock
    cacheInTrash,     \* live .cache/uv was moved to Trash
    attemptWritten,   \* journal attempt record was durably written
    lockAfterStop,    \* .lock was opened/created after stop with no admission
    movedWhileUv      \* cache move started or happened while uv held shared flock

vars == <<pc, stopRequested, admitted, devtrimLocked, uvHolders,
          cacheInTrash, attemptWritten, lockAfterStop, movedWhileUv>>

Init ==
    /\ pc = "idle"
    /\ stopRequested = FALSE
    /\ admitted = FALSE
    /\ devtrimLocked = FALSE
    /\ uvHolders = 0
    /\ cacheInTrash = FALSE
    /\ attemptWritten = FALSE
    /\ lockAfterStop = FALSE
    /\ movedWhileUv = FALSE

\* User presses `x` during TUI apply.
UserStop ==
    /\ ~stopRequested
    /\ stopRequested' = TRUE
    /\ UNCHANGED <<pc, admitted, devtrimLocked, uvHolders, cacheInTrash,
                   attemptWritten, lockAfterStop, movedWhileUv>>

\* Concurrent uv process takes shared flock on `<cache>/.lock`.
UvAcquireShared ==
    /\ ~cacheInTrash
    /\ uvHolders < MaxUv
    /\ ~devtrimLocked
    /\ uvHolders' = uvHolders + 1
    /\ UNCHANGED <<pc, stopRequested, admitted, devtrimLocked, cacheInTrash,
                   attemptWritten, lockAfterStop, movedWhileUv>>

UvReleaseShared ==
    /\ uvHolders > 0
    /\ uvHolders' = uvHolders - 1
    /\ UNCHANGED <<pc, stopRequested, admitted, devtrimLocked, cacheInTrash,
                   attemptWritten, lockAfterStop, movedWhileUv>>

\* journal::admit(ctx) before lock_uv_cache creates .lock.
Admit ==
    /\ AdmitBeforeLock /\ pc = "idle"
    /\ IF stopRequested
       THEN /\ pc' = "refused"
            /\ UNCHANGED admitted
       ELSE /\ admitted' = TRUE
            /\ pc' = "admitted"
    /\ UNCHANGED <<stopRequested, devtrimLocked, uvHolders, cacheInTrash,
                   attemptWritten, lockAfterStop, movedWhileUv>>

\* safety::lock_uv_cache: creates/opens `.lock` and tries non-blocking exclusive flock.
LockUv ==
    /\ (AdmitBeforeLock /\ pc = "admitted") \/ (~AdmitBeforeLock /\ pc = "idle")
    /\ lockAfterStop' = (lockAfterStop \/ (stopRequested /\ ~admitted))
    /\ IF TakeLock /\ uvHolders > 0
       THEN /\ admitted' = FALSE
            /\ devtrimLocked' = FALSE
            /\ pc' = "refused"
       ELSE /\ devtrimLocked' = TakeLock
            /\ pc' = "locked"
            /\ UNCHANGED admitted
    /\ UNCHANGED <<stopRequested, uvHolders, cacheInTrash, attemptWritten, movedWhileUv>>

\* journal::begin(ctx, ...): consumes Admission if present, else checks stopRequested.
JournalBegin ==
    /\ pc = "locked"
    /\ IF ~admitted /\ stopRequested
       THEN /\ admitted' = FALSE
            /\ devtrimLocked' = FALSE
            /\ pc' = "refused"
            /\ UNCHANGED attemptWritten
       ELSE /\ admitted' = FALSE
            /\ attemptWritten' = TRUE
            /\ pc' = "begun"
            /\ UNCHANGED devtrimLocked
    /\ UNCHANGED <<stopRequested, uvHolders, cacheInTrash, lockAfterStop, movedWhileUv>>

\* journal::begin fails while opening or appending the journal; UvCacheLock drops
\* without moving the cache or recording an attempt.
JournalBeginFail ==
    /\ pc = "locked"
    /\ admitted' = FALSE
    /\ devtrimLocked' = FALSE
    /\ pc' = "refused"
    /\ UNCHANGED <<stopRequested, uvHolders, cacheInTrash, attemptWritten,
                   lockAfterStop, movedWhileUv>>

\* Trash move begins and completes while UvCacheLock is held.
StartMove ==
    /\ pc = "begun"
    /\ movedWhileUv' = (movedWhileUv \/ (uvHolders > 0))
    /\ pc' = "moving"
    /\ UNCHANGED <<stopRequested, admitted, devtrimLocked, uvHolders, cacheInTrash,
                   attemptWritten, lockAfterStop>>

FinishMove ==
    /\ pc = "moving"
    /\ movedWhileUv' = (movedWhileUv \/ (uvHolders > 0))
    /\ cacheInTrash' = TRUE
    /\ pc' = "moved"
    /\ UNCHANGED <<stopRequested, admitted, devtrimLocked, uvHolders,
                   attemptWritten, lockAfterStop>>

\* attempt.finish_trashed(...)
JournalResult ==
    /\ pc = "moved"
    /\ pc' = "resulted"
    /\ UNCHANGED <<stopRequested, admitted, devtrimLocked, uvHolders, cacheInTrash,
                   attemptWritten, lockAfterStop, movedWhileUv>>

\* UvCacheLock::drop releases the exclusive flock.
UnlockUv ==
    /\ pc = "resulted"
    /\ devtrimLocked' = FALSE
    /\ pc' = "done"
    /\ UNCHANGED <<stopRequested, admitted, uvHolders, cacheInTrash,
                   attemptWritten, lockAfterStop, movedWhileUv>>

Next ==
    \/ UserStop \/ UvAcquireShared \/ UvReleaseShared
    \/ Admit \/ LockUv \/ JournalBegin \/ JournalBeginFail \/ StartMove \/ FinishMove
    \/ JournalResult \/ UnlockUv

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ pc \in {"idle", "admitted", "locked", "begun", "moving", "moved",
               "resulted", "done", "refused"}
    /\ stopRequested \in BOOLEAN /\ admitted \in BOOLEAN /\ devtrimLocked \in BOOLEAN
    /\ uvHolders \in 0..MaxUv /\ cacheInTrash \in BOOLEAN
    /\ attemptWritten \in BOOLEAN /\ lockAfterStop \in BOOLEAN /\ movedWhileUv \in BOOLEAN

(* The uv cache is never moved while a uv process holds its shared flock.   *)
NoMoveWhileUvRunning == ~movedWhileUv

(* After a stop request, `.lock` is never created/opened without an active  *)
(* admission obtained before stop (`journal::admit`).                       *)
NoLockWithoutAdmissionAfterStop == ~lockAfterStop

(* A move in flight never overlaps with a running uv process.               *)
NoConcurrentMoveAndUv == (pc = "moving") => (uvHolders = 0)

(* Positive control (must FAIL): when uv is idle and not stopped, the cache *)
(* is moved to Trash.                                                       *)
NeverMoves == ~cacheInTrash
====
