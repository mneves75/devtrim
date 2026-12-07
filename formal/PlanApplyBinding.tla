---- MODULE PlanApplyBinding ----
(***************************************************************************)
(* Cryptographic plan-digest & host-authorization binding for MCP          *)
(* (`devtrim mcp`) and Desktop (`devtrim-desktop` -> `devtrim --apply      *)
(* --expect-digest <sha256>`).                                             *)
(*                                                                         *)
(* Models the real authority tuple:                                        *)
(*   - filesystem target set (`fsState`),                                  *)
(*   - Buildx backing node identity (`buildxNode`),                        *)
(*   - action mode (`mode`: 0 = Trash, 1 = Shred/Permanent),               *)
(*   - host-level apply opt-in (`hostOptIn`: `--allow-apply` or Desktop    *)
(*     interactive modal, distinct from caller-supplied `callerApproved`), *)
(*   - Desktop `selectionEpoch` vs `reviewEpoch`.                          *)
(*                                                                         *)
(* Invariants proved here:                                                 *)
(*   1. NoDriftedApply: applied authority tuple equals the reviewed tuple  *)
(*      (covering filesystem targets, Buildx nodes, AND action mode).      *)
(*   2. NoHighDangerUnattended: unattended MCP never applies danger >= 9   *)
(*      or shred, and never applies without host-level opt-in.             *)
(*   3. NoStaleSelectionApply: changing mode/selection invalidates an open *)
(*      review epoch so apply cannot proceed on stale review state.        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    EnforceDigest,          \* code: TRUE (`--expect-digest` / MCP digest check)
    EnforceBuildxInDigest,  \* code: TRUE (`plan_digest` hashes CommandAuthority nodes)
    EnforceDangerCap,       \* code: TRUE (`danger <= 8 && trash_only` for unattended MCP)
    EnforceHostOptIn,       \* code: TRUE (`--allow-apply` required; caller cannot self-approve)
    EnforceEpochInvalidate  \* code: TRUE (`invalidate_confirmation` on mode/rescan change)

VARIABLES
    fsState,           \* 0 = original target set, 1 = drifted target set
    buildxNode,        \* 0 = original Buildx backing node, 1 = swapped node
    mode,              \* 0 = Trash, 1 = Shred
    reviewedFs,        \* 0, 1, or 2 = none
    reviewedNode,      \* 0, 1, or 2 = none
    reviewedMode,      \* 0, 1, or 2 = none
    selectionEpoch,    \* 0 or 1
    reviewEpoch,       \* 0, 1, or 2 = closed
    dangerHigh,        \* FALSE (<=8) or TRUE (>=9 / shred)
    hostOptIn,         \* FALSE (default read-only MCP) or TRUE (`--allow-apply`)
    callerApproved,    \* FALSE or TRUE
    appliedFs,         \* 0, 1, or 2 = not applied
    appliedNode,       \* 0, 1, or 2 = not applied
    appliedMode,       \* 0, 1, or 2 = not applied
    appliedDangerHigh, \* FALSE or TRUE
    appliedHostOptIn,  \* FALSE or TRUE
    appliedEpochMatch  \* TRUE iff reviewEpoch = selectionEpoch at apply time

vars == <<fsState, buildxNode, mode, reviewedFs, reviewedNode, reviewedMode,
          selectionEpoch, reviewEpoch, dangerHigh, hostOptIn, callerApproved,
          appliedFs, appliedNode, appliedMode, appliedDangerHigh,
          appliedHostOptIn, appliedEpochMatch>>

Init ==
    /\ fsState = 0
    /\ buildxNode = 0
    /\ mode = 0
    /\ reviewedFs = 2
    /\ reviewedNode = 2
    /\ reviewedMode = 2
    /\ selectionEpoch = 0
    /\ reviewEpoch = 2
    /\ dangerHigh \in {FALSE, TRUE}
    /\ hostOptIn \in {FALSE, TRUE}
    /\ callerApproved = FALSE
    /\ appliedFs = 2
    /\ appliedNode = 2
    /\ appliedMode = 2
    /\ appliedDangerHigh = FALSE
    /\ appliedHostOptIn = TRUE
    /\ appliedEpochMatch = TRUE

Preview ==
    /\ reviewedFs = 2
    /\ reviewedFs' = fsState
    /\ reviewedNode' = buildxNode
    /\ reviewedMode' = mode
    /\ reviewEpoch' = selectionEpoch
    /\ UNCHANGED <<fsState, buildxNode, mode, selectionEpoch, dangerHigh, hostOptIn,
                   callerApproved, appliedFs, appliedNode, appliedMode,
                   appliedDangerHigh, appliedHostOptIn, appliedEpochMatch>>

ToggleMode ==
    /\ selectionEpoch = 0
    /\ selectionEpoch' = 1
    /\ mode' = 1
    /\ reviewEpoch' = IF EnforceEpochInvalidate THEN 2 ELSE reviewEpoch
    /\ UNCHANGED <<fsState, buildxNode, reviewedFs, reviewedNode, reviewedMode,
                   dangerHigh, hostOptIn, callerApproved, appliedFs, appliedNode,
                   appliedMode, appliedDangerHigh, appliedHostOptIn, appliedEpochMatch>>

ChangeSelection ==
    /\ selectionEpoch = 0
    /\ selectionEpoch' = 1
    /\ reviewEpoch' = IF EnforceEpochInvalidate THEN 2 ELSE reviewEpoch
    /\ UNCHANGED <<fsState, buildxNode, mode, reviewedFs, reviewedNode, reviewedMode,
                   dangerHigh, hostOptIn, callerApproved, appliedFs, appliedNode,
                   appliedMode, appliedDangerHigh, appliedHostOptIn, appliedEpochMatch>>

CallerApprove ==
    /\ reviewedFs /= 2
    /\ reviewEpoch = selectionEpoch
    /\ ~callerApproved
    /\ callerApproved' = TRUE
    /\ UNCHANGED <<fsState, buildxNode, mode, reviewedFs, reviewedNode, reviewedMode,
                   selectionEpoch, reviewEpoch, dangerHigh, hostOptIn,
                   appliedFs, appliedNode, appliedMode, appliedDangerHigh,
                   appliedHostOptIn, appliedEpochMatch>>

FsDrift ==
    /\ fsState = 0
    /\ fsState' = 1
    /\ UNCHANGED <<buildxNode, mode, reviewedFs, reviewedNode, reviewedMode,
                   selectionEpoch, reviewEpoch, dangerHigh, hostOptIn, callerApproved,
                   appliedFs, appliedNode, appliedMode, appliedDangerHigh,
                   appliedHostOptIn, appliedEpochMatch>>

BuildxNodeSwap ==
    /\ buildxNode = 0
    /\ buildxNode' = 1
    /\ UNCHANGED <<fsState, mode, reviewedFs, reviewedNode, reviewedMode,
                   selectionEpoch, reviewEpoch, dangerHigh, hostOptIn, callerApproved,
                   appliedFs, appliedNode, appliedMode, appliedDangerHigh,
                   appliedHostOptIn, appliedEpochMatch>>

DigestMatches ==
    /\ reviewedFs = fsState
    /\ reviewedMode = mode
    /\ (~EnforceBuildxInDigest \/ reviewedNode = buildxNode)

ApplyUnattended ==
    /\ appliedFs = 2
    /\ reviewedFs /= 2
    /\ callerApproved
    /\ reviewEpoch /= 2
    /\ (~EnforceHostOptIn \/ hostOptIn)
    /\ (~EnforceDigest \/ DigestMatches)
    /\ (~EnforceDangerCap \/ (~dangerHigh /\ mode = 0))
    /\ appliedFs' = fsState
    /\ appliedNode' = buildxNode
    /\ appliedMode' = mode
    /\ appliedDangerHigh' = (dangerHigh \/ mode = 1)
    /\ appliedHostOptIn' = hostOptIn
    /\ appliedEpochMatch' = (reviewEpoch = selectionEpoch)
    /\ UNCHANGED <<fsState, buildxNode, mode, reviewedFs, reviewedNode, reviewedMode,
                   selectionEpoch, reviewEpoch, dangerHigh, hostOptIn, callerApproved>>

Stutter == UNCHANGED vars

Next ==
    \/ Preview
    \/ ToggleMode
    \/ ChangeSelection
    \/ CallerApprove
    \/ FsDrift
    \/ BuildxNodeSwap
    \/ ApplyUnattended
    \/ Stutter

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ fsState \in {0, 1}
    /\ buildxNode \in {0, 1}
    /\ mode \in {0, 1}
    /\ reviewedFs \in {0, 1, 2}
    /\ reviewedNode \in {0, 1, 2}
    /\ reviewedMode \in {0, 1, 2}
    /\ selectionEpoch \in {0, 1}
    /\ reviewEpoch \in {0, 1, 2}
    /\ appliedFs \in {0, 1, 2}
    /\ appliedNode \in {0, 1, 2}
    /\ appliedMode \in {0, 1, 2}

NoDriftedApply ==
    appliedFs /= 2 =>
        /\ appliedFs = reviewedFs
        /\ appliedNode = reviewedNode
        /\ appliedMode = reviewedMode

NoHighDangerUnattended ==
    appliedFs /= 2 =>
        /\ ~appliedDangerHigh
        /\ appliedHostOptIn

NoStaleSelectionApply ==
    appliedFs /= 2 => appliedEpochMatch

(* Positive control (must FAIL): a clean, host-opted-in, low-danger plan applies. *)
NeverApplies == appliedFs = 2
====
