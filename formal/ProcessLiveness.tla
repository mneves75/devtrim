---- MODULE ProcessLiveness ----
\* Models `src/liveness.rs::gather` + `judged` for a two-process machine:
\* pid 1 is a shell that may `exec` into a build tool under the same pid (D-33/D-42);
\* pid 2 is a process that can stay silent past `HESITATION` (D-43/D-47).
EXTENDS Naturals

CONSTANTS UseVersion, SilentFailsClosed
VARIABLES
    progVer,       \* [1..2 -> 0..1]: 1 means build tool / Gradle
    silent,        \* BOOLEAN: pid 2 fails command_line read after HESITATION
    cursor,        \* 1..3 (3 = end of pass)
    answered,      \* subset of (1..2) x (0..1)
    seenBuild,     \* BOOLEAN: pid 1 was observed as a build tool
    passChanged,   \* BOOLEAN: current pass recorded a new answer
    passSnapVer,   \* 0..1: pid 1's version at the start of the current pass
    done,          \* BOOLEAN: gather returned
    missed,        \* BOOLEAN: returned while pid 1 was a build tool in the final pass and unseen
    silentDropped  \* BOOLEAN: Gradle check treated silent pid 2 as non-Gradle

vars == <<progVer, silent, cursor, answered, seenBuild, passChanged, passSnapVer, done, missed, silentDropped>>

Init ==
    /\ progVer = [p \in 1..2 |-> 0]
    /\ silent \in {FALSE, TRUE}
    /\ cursor = 1
    /\ answered = {}
    /\ seenBuild = FALSE
    /\ passChanged = FALSE
    /\ passSnapVer = 0
    /\ done = FALSE
    /\ missed = FALSE
    /\ silentDropped = FALSE

\* Same-PID exec: pid 1 becomes a build tool while keeping its pid.
ExecBuild ==
    /\ ~done
    /\ progVer[1] = 0
    /\ progVer' = [progVer EXCEPT ![1] = 1]
    /\ UNCHANGED <<silent, cursor, answered, seenBuild, passChanged, passSnapVer, done, missed, silentDropped>>

\* Ask one process in the pass; skipped if its `(pid, key)` already answered.
StepPid ==
    /\ ~done
    /\ cursor \in 1..2
    /\ LET p == cursor
           key == IF UseVersion THEN progVer[p] ELSE 0
           entry == <<p, key>>
       IN IF entry \in answered
             THEN /\ cursor' = cursor + 1
                  /\ UNCHANGED <<answered, seenBuild, passChanged, silentDropped>>
             ELSE IF p = 2 /\ silent
                     THEN /\ answered' = answered \cup {entry}
                          /\ passChanged' = TRUE
                          /\ silentDropped' = (silentDropped \/ ~SilentFailsClosed)
                          /\ cursor' = cursor + 1
                          /\ UNCHANGED seenBuild
                     ELSE /\ answered' = answered \cup {entry}
                          /\ passChanged' = TRUE
                          /\ seenBuild' = (seenBuild \/ (p = 1 /\ progVer[1] = 1))
                          /\ cursor' = cursor + 1
                          /\ UNCHANGED silentDropped
    /\ UNCHANGED <<progVer, silent, passSnapVer, done, missed>>

EndPass ==
    /\ ~done
    /\ cursor = 3
    /\ IF passChanged
          THEN /\ cursor' = 1
               /\ passChanged' = FALSE
               /\ passSnapVer' = progVer[1]
               /\ UNCHANGED <<done, missed>>
          ELSE /\ done' = TRUE
               /\ missed' = (passSnapVer = 1 /\ ~seenBuild)
               /\ UNCHANGED <<cursor, passChanged, passSnapVer>>
    /\ UNCHANGED <<progVer, silent, answered, seenBuild, silentDropped>>

Stutter ==
    /\ done
    /\ UNCHANGED vars

Next == ExecBuild \/ StepPid \/ EndPass \/ Stutter
Spec == Init /\ [][Next]_vars

ConsistentSnapshot == done => ~missed
FailClosedGradleSilent == ~silentDropped
NeverDone == ~done
====
