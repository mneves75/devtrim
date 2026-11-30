---- MODULE ProcessRegistry ----
(***************************************************************************)
(* The command registry in src/process.rs against a stop signal.           *)
(*                                                                         *)
(* Every subprocess devtrim runs goes through spawn_registered (count the  *)
(* spawn, fork, register the group) and is reaped only by poll_exit, which *)
(* unregisters it in the same critical section. A stop signal runs         *)
(* kill_and_exit: lock, set `interrupted`, wait (lock released) until no   *)
(* spawn is in flight or SPAWN_GRACE (2 s) passes, kill every registered   *)
(* group, exit with the lock held.                                         *)
(*                                                                         *)
(* One action is one critical section of LIVE, or one step the code takes  *)
(* without the lock (the fork itself).                                     *)
(*                                                                         *)
(* Flags select the code (all TRUE/FALSE as in ProcessRegistry.cfg) or a   *)
(* mutation of it; scripts/formal/check.py requires each mutation to fail. *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Cmds,             \* commands started by worker threads (each once)
    CountSpawning,    \* spawn_registered counts `spawning` (code: TRUE)
    AtomicReap,       \* poll_exit reaps and unregisters under one lock (code: TRUE)
    CheckInterrupted, \* spawn_registered refuses after `interrupted` (code: TRUE)
    GraceCanExpire,   \* SPAWN_GRACE may run out with a spawn in flight (limit)
    CliSecondSignal   \* exit_on_interrupt: a 2nd signal exits without killing (limit)

VARIABLES
    pc,          \* per command: where its thread is
    groups,      \* Registry.groups
    spawning,    \* Registry.spawning
    interrupted, \* Registry.interrupted
    intPc,       \* the interrupt path: idle, pending, waiting, exited
    alive,       \* commands forked and not yet reaped (their pid names them)
    reaped,      \* commands whose leader was reaped (their pid may be reused)
    killed,      \* groups kill_all signalled while their leader was unreaped
    badSignal,   \* a group was signalled after its leader was reaped
    lateStart    \* commands that started spawning after `interrupted` was set

vars == <<pc, groups, spawning, interrupted, intPc, alive, reaped, killed,
          badSignal, lateStart>>

Running == intPc /= "exited"

Init ==
    /\ pc = [c \in Cmds |-> "idle"]
    /\ groups = {}
    /\ spawning = 0
    /\ interrupted = FALSE
    /\ intPc = "idle"
    /\ alive = {}
    /\ reaped = {}
    /\ killed = {}
    /\ badSignal = FALSE
    /\ lateStart = {}

\* spawn_registered, first critical section (process.rs:312-320).
StartSpawn(c) ==
    /\ Running /\ pc[c] = "idle"
    /\ IF CheckInterrupted /\ interrupted
       THEN /\ pc' = [pc EXCEPT ![c] = "refused"]
            /\ UNCHANGED <<spawning, lateStart>>
       ELSE /\ pc' = [pc EXCEPT ![c] = "counted"]
            /\ spawning' = IF CountSpawning THEN spawning + 1 ELSE spawning
            /\ lateStart' = IF interrupted THEN lateStart \cup {c} ELSE lateStart
    /\ UNCHANGED <<groups, interrupted, intPc, alive, reaped, killed, badSignal>>

\* command.spawn(), outside the lock (process.rs:321).
Fork(c) ==
    /\ Running /\ pc[c] = "counted"
    /\ pc' = [pc EXCEPT ![c] = "forked"]
    /\ alive' = alive \cup {c}
    /\ UNCHANGED <<groups, spawning, interrupted, intPc, reaped, killed, badSignal, lateStart>>

\* spawn_registered, second critical section (process.rs:322-339).
Register(c) ==
    /\ Running /\ pc[c] = "forked"
    /\ pc' = [pc EXCEPT ![c] = "registered"]
    /\ groups' = groups \cup {c}
    /\ spawning' = IF CountSpawning THEN spawning - 1 ELSE spawning
    /\ UNCHANGED <<interrupted, intPc, alive, reaped, killed, badSignal, lateStart>>

\* poll_exit (process.rs:344-353): try_wait reaps, then the group leaves the
\* registry. With AtomicReap = FALSE the two are separate critical sections.
Reap(c) ==
    /\ Running /\ pc[c] = "registered"
    /\ alive' = alive \ {c}
    /\ reaped' = reaped \cup {c}
    /\ IF AtomicReap
       THEN /\ groups' = groups \ {c}
            /\ pc' = [pc EXCEPT ![c] = "done"]
       ELSE /\ pc' = [pc EXCEPT ![c] = "reapedOnly"]
            /\ UNCHANGED groups
    /\ UNCHANGED <<spawning, interrupted, intPc, killed, badSignal, lateStart>>

Unregister(c) ==
    /\ Running /\ pc[c] = "reapedOnly"
    /\ groups' = groups \ {c}
    /\ pc' = [pc EXCEPT ![c] = "done"]
    /\ UNCHANGED <<spawning, interrupted, intPc, alive, reaped, killed, badSignal, lateStart>>

\* A stop signal reaches the handler thread (process.rs:390-410, 468-482).
Signal ==
    /\ intPc = "idle"
    /\ intPc' = "pending"
    /\ UNCHANGED <<pc, groups, spawning, interrupted, alive, reaped, killed, badSignal, lateStart>>

\* kill_and_exit takes the lock and sets `interrupted` (process.rs:421-423).
InterruptLock ==
    /\ intPc = "pending"
    /\ interrupted' = TRUE
    /\ intPc' = "waiting"
    /\ UNCHANGED <<pc, groups, spawning, alive, reaped, killed, badSignal, lateStart>>

\* wait_timeout_while returns, kill_all runs and the process exits with the
\* lock held (process.rs:424-431): nothing runs after this step.
KillAllAndExit ==
    /\ intPc = "waiting"
    /\ spawning = 0 \/ GraceCanExpire
    /\ killed' = killed \cup (groups \ reaped)
    /\ badSignal' = (badSignal \/ (groups \cap reaped) /= {})
    /\ intPc' = "exited"
    /\ UNCHANGED <<pc, groups, spawning, interrupted, alive, reaped, lateStart>>

\* exit_on_interrupt: a second signal while the first kill is pending or waiting
\* kills already-registered groups if LIVE is unlocked (without waiting for
\* in-flight spawns), or exits immediately without killing if LIVE is held
\* (`WouldBlock`), then exits at once (process.rs:397-402, 437-449).
SecondSignalExit ==
    /\ CliSecondSignal
    /\ intPc \in {"pending", "waiting"}
    /\ \/ /\ killed' = killed \cup (groups \ reaped)
          /\ badSignal' = (badSignal \/ (groups \cap reaped) /= {})
       \/ /\ UNCHANGED <<killed, badSignal>>
    /\ intPc' = "exited"
    /\ UNCHANGED <<pc, groups, spawning, interrupted, alive, reaped, lateStart>>

Next ==
    \/ \E c \in Cmds : StartSpawn(c) \/ Fork(c) \/ Register(c) \/ Reap(c) \/ Unregister(c)
    \/ Signal \/ InterruptLock \/ KillAllAndExit \/ SecondSignalExit

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ pc \in [Cmds -> {"idle", "counted", "forked", "registered", "reapedOnly", "done", "refused"}]
    /\ groups \subseteq Cmds /\ alive \subseteq Cmds /\ reaped \subseteq Cmds
    /\ killed \subseteq Cmds /\ lateStart \subseteq Cmds
    /\ spawning \in 0..Cardinality(Cmds)
    /\ interrupted \in BOOLEAN /\ badSignal \in BOOLEAN
    /\ intPc \in {"idle", "pending", "waiting", "exited"}

(* A process group is never signalled after its leader was reaped: once     *)
(* reaped, its id can name an unrelated process.                            *)
NoSignalAfterReap == ~badSignal

(* When devtrim exits on a stop signal, every command it started and has    *)
(* not reaped was killed: no prune or query outlives the run.               *)
NoOrphanOnExit == intPc = "exited" => alive \subseteq killed

(* No command starts once the stop is decided.                              *)
NoStartAfterInterrupt == lateStart = {}

(* Positive control (must FAIL): the interrupt does kill a live command.     *)
NeverKills == killed = {}
====
