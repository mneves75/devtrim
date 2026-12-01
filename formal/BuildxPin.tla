---- MODULE BuildxPin ----
(***************************************************************************)
(* Local Docker buildx pruning in src/ops/docker.rs and src/ops/mod.rs:    *)
(* scan filters to running local docker-container builders and records the *)
(* resolved node fingerprint; apply re-verifies the live builder against   *)
(* the previewed nodes (verify_local_buildx_builder), allocates a fresh    *)
(* exclusive 0700 O_CREAT|O_EXCL pin dir (write_pinned_buildx_config),     *)
(* runs `docker buildx prune` isolated from ambient contexts/state, and    *)
(* cleans up the pin dir on drop.                                          *)
(*                                                                         *)
(* A concurrent process may retarget the ambient builder between scan,     *)
(* apply re-verification, and prune. Multiple apply attempts may overlap.  *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Attempts,       \* concurrent apply attempts
    AllowRemote,    \* mutant: accept remote endpoints (code: FALSE)
    ReverifyNodes,  \* verify_local_buildx_builder at apply (code: TRUE)
    UniquePinDir    \* exclusive per-attempt 0700 O_CREAT|O_EXCL pin dir (code: TRUE)

LocalNodes == {"n1", "n2"}
RemoteNodes == {"remote"}
AllNodes == LocalNodes \cup RemoteNodes
PinDirs == {"d1", "d2", "shared"}
None == "none"

IsLocal(n) == n \in LocalNodes

VARIABLES
    ambientNode,    \* current backing node of ambient builder "b1"
    apc,            \* per attempt: idle, scanned, verified, pinned, pruned, done, refused
    previewNode,    \* node fingerprint captured at scan
    verifiedNode,   \* node verified live at apply (or "none" if skipped)
    pinDir,         \* allocated pin directory per attempt
    dirOwner,       \* current owning attempt of each pin directory
    dirNode,        \* node written inside each pin directory
    seq,            \* per-attempt directory sequence counter
    collision,      \* two attempts overlapped on the same pin directory
    prunedLog       \* set of [attempt, node, verified]

vars == <<ambientNode, apc, previewNode, verifiedNode, pinDir,
          dirOwner, dirNode, seq, collision, prunedLog>>

Init ==
    /\ ambientNode = "n1"
    /\ apc = [a \in Attempts |-> "idle"]
    /\ previewNode = [a \in Attempts |-> None]
    /\ verifiedNode = [a \in Attempts |-> None]
    /\ pinDir = [a \in Attempts |-> None]
    /\ dirOwner = [d \in PinDirs |-> None]
    /\ dirNode = [d \in PinDirs |-> None]
    /\ seq = 0
    /\ collision = FALSE
    /\ prunedLog = {}

\* scan_buildx_findings -> deduplicate_local_buildx_builders + fingerprint.
Scan(a) ==
    /\ apc[a] = "idle"
    /\ AllowRemote \/ IsLocal(ambientNode)
    /\ previewNode' = [previewNode EXCEPT ![a] = ambientNode]
    /\ apc' = [apc EXCEPT ![a] = "scanned"]
    /\ UNCHANGED <<ambientNode, verifiedNode, pinDir, dirOwner, dirNode,
                   seq, collision, prunedLog>>

\* verify_local_buildx_builder right before run_command_authority.
Verify(a) ==
    /\ apc[a] = "scanned"
    /\ IF ReverifyNodes
       THEN IF (AllowRemote \/ IsLocal(ambientNode)) /\ ambientNode = previewNode[a]
            THEN /\ verifiedNode' = [verifiedNode EXCEPT ![a] = previewNode[a]]
                 /\ apc' = [apc EXCEPT ![a] = "verified"]
            ELSE /\ apc' = [apc EXCEPT ![a] = "refused"]
                 /\ UNCHANGED verifiedNode
       ELSE /\ verifiedNode' = [verifiedNode EXCEPT ![a] =
                                  IF ambientNode = previewNode[a] THEN previewNode[a] ELSE None]
            /\ apc' = [apc EXCEPT ![a] = "verified"]
    /\ UNCHANGED <<ambientNode, previewNode, pinDir, dirOwner, dirNode,
                   seq, collision, prunedLog>>

\* write_pinned_buildx_config: local check + per-attempt O_CREAT|O_EXCL pin dir.
PinConfig(a) ==
    /\ apc[a] = "verified"
    /\ AllowRemote \/ IsLocal(previewNode[a])
    /\ LET targetDir == IF UniquePinDir
                        THEN IF seq = 0 THEN "d1" ELSE "d2"
                        ELSE "shared"
       IN /\ collision' = (collision \/ dirOwner[targetDir] /= None)
          /\ dirOwner' = [dirOwner EXCEPT ![targetDir] = a]
          /\ dirNode' = [dirNode EXCEPT ![targetDir] = previewNode[a]]
          /\ pinDir' = [pinDir EXCEPT ![a] = targetDir]
          /\ seq' = IF UniquePinDir THEN seq + 1 ELSE seq
    /\ apc' = [apc EXCEPT ![a] = "pinned"]
    /\ UNCHANGED <<ambientNode, previewNode, verifiedNode, prunedLog>>

\* docker buildx prune executed with DOCKER_CONFIG/BUILDX_CONFIG = pinDir[a].
Prune(a) ==
    /\ apc[a] = "pinned"
    /\ LET d == pinDir[a]
           n == dirNode[d]
       IN prunedLog' = prunedLog \cup {[attempt |-> a,
                                        node |-> n,
                                        verified |-> (verifiedNode[a] = n)]}
    /\ apc' = [apc EXCEPT ![a] = "pruned"]
    /\ UNCHANGED <<ambientNode, previewNode, verifiedNode, pinDir, dirOwner,
                   dirNode, seq, collision>>

\* PrivateDockerConfigGuard::drop cleans up the per-attempt pin dir.
Cleanup(a) ==
    /\ apc[a] = "pruned"
    /\ LET d == pinDir[a]
       IN /\ dirOwner' = [dirOwner EXCEPT ![d] = None]
          /\ dirNode' = [dirNode EXCEPT ![d] = None]
    /\ pinDir' = [pinDir EXCEPT ![a] = None]
    /\ apc' = [apc EXCEPT ![a] = "done"]
    /\ UNCHANGED <<ambientNode, previewNode, verifiedNode, seq, collision, prunedLog>>

\* Concurrent change to the ambient builder's backing node or endpoint.
Retarget(n) ==
    /\ n /= ambientNode
    /\ ambientNode' = n
    /\ UNCHANGED <<apc, previewNode, verifiedNode, pinDir, dirOwner, dirNode,
                   seq, collision, prunedLog>>

Next ==
    \/ \E a \in Attempts : Scan(a) \/ Verify(a) \/ PinConfig(a) \/ Prune(a) \/ Cleanup(a)
    \/ \E n \in AllNodes : Retarget(n)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ ambientNode \in AllNodes
    /\ apc \in [Attempts -> {"idle", "scanned", "verified", "pinned", "pruned", "done", "refused"}]
    /\ previewNode \in [Attempts -> AllNodes \cup {None}]
    /\ verifiedNode \in [Attempts -> AllNodes \cup {None}]
    /\ pinDir \in [Attempts -> PinDirs \cup {None}]
    /\ dirOwner \in [PinDirs -> Attempts \cup {None}]
    /\ dirNode \in [PinDirs -> AllNodes \cup {None}]
    /\ seq \in 0..Cardinality(Attempts)
    /\ collision \in BOOLEAN

(* Remote endpoints are never pruned.                                       *)
NoRemotePrune == \A r \in prunedLog : IsLocal(r.node)

(* Concurrent apply attempts never collide on or overwrite a pin directory. *)
NoCrossAttemptCollision == ~collision

(* Every prune runs only against a node verified live at apply time.        *)
NoUnverifiedNodePrune == \A r \in prunedLog : r.verified

(* Positive control (must FAIL): a verified local builder is pruned.        *)
NeverPrunes == prunedLog = {}
====
