---- MODULE BuildxPin ----
(***************************************************************************)
(* Local Docker buildx pruning in src/ops/docker.rs and src/ops/mod.rs:    *)
(* scan filters to running local docker-container builders and records the *)
(* resolved node selector (name + endpoint) and backing worker container   *)
(* ID; apply re-verifies both selector and worker ID live right before     *)
(* pruning (verify_local_buildx_builder), allocates a fresh exclusive      *)
(* 0700 O_CREAT|O_EXCL pin dir (write_pinned_buildx_config) carrying the   *)
(* pinned node selector, runs `docker buildx prune` isolated from ambient  *)
(* contexts/state, and cleans up the pin dir on drop.                      *)
(*                                                                         *)
(* Because the private buildx config pins the node name and local endpoint *)
(* rather than a Docker container ID, a same-user replacement that swaps   *)
(* the backing container under the same node name and local socket after   *)
(* verify_local_buildx_builder falls outside the runtime pin. That window  *)
(* is modelled explicitly via AllowSameSelectorReplacement (_Limit cfg).   *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Attempts,                       \* concurrent apply attempts
    AllowRemote,                    \* mutant: accept remote endpoints (code: FALSE)
    ReverifyNodes,                  \* verify_local_buildx_builder at apply (code: TRUE)
    UniquePinDir,                   \* exclusive per-attempt 0700 O_CREAT|O_EXCL pin dir (code: TRUE)
    AllowSameSelectorReplacement    \* limit: swap container under same name+socket after verify

LocalSelectors == {"local-a", "local-b"}
RemoteSelectors == {"remote"}
AllSelectors == LocalSelectors \cup RemoteSelectors
Workers == {"w1", "w2"}
PinDirs == {"d1", "d2", "shared"}
None == "none"

IsLocal(s) == s \in LocalSelectors

VARIABLES
    ambientSelector,  \* current selector (name + endpoint) of ambient builder "b1"
    selectorWorker,   \* live worker container ID bound to each selector
    apc,              \* per attempt: idle, scanned, verified, pinned, pruned, done, refused
    previewSelector,  \* selector captured at scan
    previewWorker,    \* worker container ID captured at scan
    verifiedSelector, \* selector verified live at apply (or "none")
    verifiedWorker,   \* worker container ID verified live at apply (or "none")
    pinDir,           \* allocated pin directory per attempt
    dirOwner,         \* current owning attempt of each pin directory
    dirSelector,      \* selector written inside each pin directory (name + socket only)
    seq,              \* per-attempt directory sequence counter
    collision,        \* two attempts overlapped on the same pin directory
    prunedLog         \* set of [attempt, selector, worker, verified]

vars == <<ambientSelector, selectorWorker, apc, previewSelector, previewWorker,
          verifiedSelector, verifiedWorker, pinDir, dirOwner, dirSelector,
          seq, collision, prunedLog>>

Init ==
    /\ ambientSelector = "local-a"
    /\ selectorWorker = [s \in AllSelectors |-> "w1"]
    /\ apc = [a \in Attempts |-> "idle"]
    /\ previewSelector = [a \in Attempts |-> None]
    /\ previewWorker = [a \in Attempts |-> None]
    /\ verifiedSelector = [a \in Attempts |-> None]
    /\ verifiedWorker = [a \in Attempts |-> None]
    /\ pinDir = [a \in Attempts |-> None]
    /\ dirOwner = [d \in PinDirs |-> None]
    /\ dirSelector = [d \in PinDirs |-> None]
    /\ seq = 0
    /\ collision = FALSE
    /\ prunedLog = {}

\* scan_buildx_findings -> deduplicate_local_buildx_builders + fingerprint.
Scan(a) ==
    /\ apc[a] = "idle"
    /\ AllowRemote \/ IsLocal(ambientSelector)
    /\ previewSelector' = [previewSelector EXCEPT ![a] = ambientSelector]
    /\ previewWorker' = [previewWorker EXCEPT ![a] = selectorWorker[ambientSelector]]
    /\ apc' = [apc EXCEPT ![a] = "scanned"]
    /\ UNCHANGED <<ambientSelector, selectorWorker, verifiedSelector, verifiedWorker,
                   pinDir, dirOwner, dirSelector, seq, collision, prunedLog>>

\* verify_local_buildx_builder right before run_command_authority.
Verify(a) ==
    /\ apc[a] = "scanned"
    /\ IF ReverifyNodes
       THEN IF /\ (AllowRemote \/ IsLocal(ambientSelector))
               /\ ambientSelector = previewSelector[a]
               /\ selectorWorker[ambientSelector] = previewWorker[a]
            THEN /\ verifiedSelector' = [verifiedSelector EXCEPT ![a] = previewSelector[a]]
                 /\ verifiedWorker' = [verifiedWorker EXCEPT ![a] = previewWorker[a]]
                 /\ apc' = [apc EXCEPT ![a] = "verified"]
            ELSE /\ apc' = [apc EXCEPT ![a] = "refused"]
                 /\ UNCHANGED <<verifiedSelector, verifiedWorker>>
       ELSE /\ verifiedSelector' = [verifiedSelector EXCEPT ![a] =
                                      IF ambientSelector = previewSelector[a]
                                      THEN previewSelector[a] ELSE None]
            /\ verifiedWorker' = [verifiedWorker EXCEPT ![a] =
                                    IF ambientSelector = previewSelector[a]
                                       /\ selectorWorker[ambientSelector] = previewWorker[a]
                                    THEN previewWorker[a] ELSE None]
            /\ apc' = [apc EXCEPT ![a] = "verified"]
    /\ UNCHANGED <<ambientSelector, selectorWorker, previewSelector, previewWorker,
                   pinDir, dirOwner, dirSelector, seq, collision, prunedLog>>

\* write_pinned_buildx_config: local check + per-attempt O_CREAT|O_EXCL pin dir.
\* Writes node name + endpoint (selector), not worker container ID.
PinConfig(a) ==
    /\ apc[a] = "verified"
    /\ AllowRemote \/ IsLocal(previewSelector[a])
    /\ LET targetDir == IF UniquePinDir
                        THEN IF seq = 0 THEN "d1" ELSE "d2"
                        ELSE "shared"
       IN /\ collision' = (collision \/ dirOwner[targetDir] /= None)
          /\ dirOwner' = [dirOwner EXCEPT ![targetDir] = a]
          /\ dirSelector' = [dirSelector EXCEPT ![targetDir] = previewSelector[a]]
          /\ pinDir' = [pinDir EXCEPT ![a] = targetDir]
          /\ seq' = IF UniquePinDir THEN seq + 1 ELSE seq
    /\ apc' = [apc EXCEPT ![a] = "pinned"]
    /\ UNCHANGED <<ambientSelector, selectorWorker, previewSelector, previewWorker,
                   verifiedSelector, verifiedWorker, prunedLog>>

\* docker buildx prune connects to the container currently bound to dirSelector[d].
Prune(a) ==
    /\ apc[a] = "pinned"
    /\ LET d == pinDir[a]
           s == dirSelector[d]
           w == selectorWorker[s]
       IN prunedLog' = prunedLog \cup {[attempt |-> a,
                                        selector |-> s,
                                        worker |-> w,
                                        verified |-> (verifiedSelector[a] = s
                                                      /\ verifiedWorker[a] = w)]}
    /\ apc' = [apc EXCEPT ![a] = "pruned"]
    /\ UNCHANGED <<ambientSelector, selectorWorker, previewSelector, previewWorker,
                   verifiedSelector, verifiedWorker, pinDir, dirOwner, dirSelector,
                   seq, collision>>

\* PrivateDockerConfigGuard::drop cleans up the per-attempt pin dir.
Cleanup(a) ==
    /\ apc[a] = "pruned"
    /\ LET d == pinDir[a]
       IN /\ dirOwner' = [dirOwner EXCEPT ![d] = None]
          /\ dirSelector' = [dirSelector EXCEPT ![d] = None]
    /\ pinDir' = [pinDir EXCEPT ![a] = None]
    /\ apc' = [apc EXCEPT ![a] = "done"]
    /\ UNCHANGED <<ambientSelector, selectorWorker, previewSelector, previewWorker,
                   verifiedSelector, verifiedWorker, seq, collision, prunedLog>>

\* Concurrent change to the ambient builder's selector (e.g., repointed to remote).
Retarget(s) ==
    /\ s /= ambientSelector
    /\ ambientSelector' = s
    /\ UNCHANGED <<selectorWorker, apc, previewSelector, previewWorker,
                   verifiedSelector, verifiedWorker, pinDir, dirOwner, dirSelector,
                   seq, collision, prunedLog>>

\* Same-user adversary replaces the container behind an existing local selector
\* with a new container ID under the same name and socket. Pre-verification
\* swaps are always enabled so Verify is proven to catch them; post-verification
\* swaps are gated on AllowSameSelectorReplacement (documented runtime limit).
ReplaceWorkerSameSelector(s, w) ==
    /\ (AllowSameSelectorReplacement
        \/ (\A a \in Attempts : (apc[a] \in {"verified", "pinned"}) => (verifiedSelector[a] /= s)))
    /\ IsLocal(s)
    /\ selectorWorker[s] /= w
    /\ selectorWorker' = [selectorWorker EXCEPT ![s] = w]
    /\ UNCHANGED <<ambientSelector, apc, previewSelector, previewWorker,
                   verifiedSelector, verifiedWorker, pinDir, dirOwner, dirSelector,
                   seq, collision, prunedLog>>

Next ==
    \/ \E a \in Attempts : Scan(a) \/ Verify(a) \/ PinConfig(a) \/ Prune(a) \/ Cleanup(a)
    \/ \E s \in AllSelectors : Retarget(s)
    \/ \E s \in LocalSelectors, w \in Workers : ReplaceWorkerSameSelector(s, w)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ ambientSelector \in AllSelectors
    /\ selectorWorker \in [AllSelectors -> Workers]
    /\ apc \in [Attempts -> {"idle", "scanned", "verified", "pinned", "pruned", "done", "refused"}]
    /\ previewSelector \in [Attempts -> AllSelectors \cup {None}]
    /\ previewWorker \in [Attempts -> Workers \cup {None}]
    /\ verifiedSelector \in [Attempts -> AllSelectors \cup {None}]
    /\ verifiedWorker \in [Attempts -> Workers \cup {None}]
    /\ pinDir \in [Attempts -> PinDirs \cup {None}]
    /\ dirOwner \in [PinDirs -> Attempts \cup {None}]
    /\ dirSelector \in [PinDirs -> AllSelectors \cup {None}]
    /\ seq \in 0..Cardinality(Attempts)
    /\ collision \in BOOLEAN

(* Remote endpoints are never pruned.                                       *)
NoRemotePrune == \A r \in prunedLog : IsLocal(r.selector)

(* Concurrent apply attempts never collide on or overwrite a pin directory. *)
NoCrossAttemptCollision == ~collision

(* Every prune runs only against the selector and worker verified at apply. *)
NoUnverifiedNodePrune == \A r \in prunedLog : r.verified

(* Positive control (must FAIL): a verified local builder is pruned.        *)
NeverPrunes == prunedLog = {}
====
