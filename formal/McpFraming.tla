---- MODULE McpFraming ----
\* Models `src/mcp.rs` message framing (`MAX_MCP_MESSAGE_BYTES`) and `apply`
\* authorization (`--allow-apply`, fresh `plan_digest`, danger <= 8, Trash-only).
EXTENDS Naturals

CONSTANTS EnforceAllowApply, EnforceFreshDigest, EnforceByteCap
VARIABLES
    allowApply,       \* BOOLEAN: launched with `--allow-apply`
    frameState,       \* {"reading", "accepted", "rejected"}
    acceptedOversize, \* BOOLEAN: accepted message > MAX_MCP_MESSAGE_BYTES
    applied,          \* BOOLEAN: apply executed
    appliedUnflagged, \* BOOLEAN: apply ran without `--allow-apply`
    appliedStale      \* BOOLEAN: apply ran without fresh digest match

vars == <<allowApply, frameState, acceptedOversize, applied, appliedUnflagged, appliedStale>>

Init ==
    /\ allowApply \in {FALSE, TRUE}
    /\ frameState = "reading"
    /\ acceptedOversize = FALSE
    /\ applied = FALSE
    /\ appliedUnflagged = FALSE
    /\ appliedStale = FALSE

ReadFrame(oversize) ==
    /\ frameState = "reading"
    /\ IF oversize /\ EnforceByteCap
          THEN /\ frameState' = "rejected"
               /\ UNCHANGED acceptedOversize
          ELSE /\ frameState' = "accepted"
               /\ acceptedOversize' = (acceptedOversize \/ oversize)
    /\ UNCHANGED <<allowApply, applied, appliedUnflagged, appliedStale>>

CallApply(freshDigest, dangerOk, trashOnly) ==
    /\ frameState = "accepted"
    /\ ~applied
    /\ ~EnforceAllowApply \/ allowApply
    /\ ~EnforceFreshDigest \/ freshDigest
    /\ dangerOk
    /\ trashOnly
    /\ applied' = TRUE
    /\ appliedUnflagged' = ~allowApply
    /\ appliedStale' = ~freshDigest
    /\ UNCHANGED <<allowApply, frameState, acceptedOversize>>

Stutter ==
    /\ frameState # "reading"
    /\ UNCHANGED vars

Next ==
    \/ \E oversize \in {FALSE, TRUE} : ReadFrame(oversize)
    \/ \E fresh \in {FALSE, TRUE}, ok \in {FALSE, TRUE}, trash \in {FALSE, TRUE} :
        CallApply(fresh, ok, trash)
    \/ Stutter
Spec == Init /\ [][Next]_vars

NoApplyWithoutFlag == ~appliedUnflagged
NoApplyWithoutFreshDigest == ~appliedStale
NoOversizeRead == ~acceptedOversize
NoApplyAfterOversize == ~(frameState = "rejected" /\ applied)
NeverApplies == ~applied
====
