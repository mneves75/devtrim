---- MODULE CompositeClean ----
(***************************************************************************)
(* Multi-category routed cleanup (`devtrim clean`, `devtrim clean all`,    *)
(* `devtrim free <SIZE>`, and MCP `clean`/`free` apply via                 *)
(* `ops::apply_routed` + `app::run_routed_plan`).                          *)
(*                                                                         *)
(* Models three distinct category classes:                                 *)
(*   - `Caches`:    reversible filesystem `Action::Trash`                  *)
(*   - `Docker`:    permanent `Action::Command`                            *)
(*   - `Leftovers`: report-only (`Action::Info`, zero deletion authority)  *)
(*                                                                         *)
(* Invariants proved here:                                                 *)
(*   1. NoLeftoversApplied: report-only `Leftovers` is never mutated.      *)
(*   2. NoDriftedApply: when `--expect-digest` is supplied, applied state  *)
(*      equals the previewed state.                                        *)
(*   3. NoPermanentViaMcp: MCP unattended apply never executes `Docker`    *)
(*      (`Action::Command`) or `Shred`.                                    *)
(*   4. NoUnownedOrLiveApply: every applied item is routed to its owning   *)
(*      category `Op::apply` with liveness reasserted (`ownerLive = FALSE`)*)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    EnforceLeftoversRefusal,  \* code: TRUE (`plan_clean_all` & `apply_routed` refuse `leftovers`)
    EnforceMcpTrashOnly,      \* code: TRUE (`mcp::unattended_eligible`: Trash-only, danger <= 8)
    EnforceDigest,            \* code: TRUE (`run_routed_plan` & MCP check `--expect-digest`)
    EnforceOwnerLiveness      \* code: TRUE (owning `Op::apply` re-probes liveness before sink)

VARIABLES
    caller,          \* 0 = CLI interactive/confirmed, 1 = MCP unattended
    fsVersion,       \* 0 = initial snapshot, 1 = drifted after preview
    ownerLive,       \* FALSE = idle, TRUE = tool running (e.g., Xcode/Gradle/Editor)
    hasDocker,       \* FALSE = Trash-only plan, TRUE = plan includes Docker permanent command
    hasLeftovers,    \* FALSE or TRUE (report-only category present in scan)
    previewed,       \* FALSE or TRUE
    previewVersion,  \* 0 or 1
    previewDocker,   \* FALSE or TRUE
    applied,         \* FALSE or TRUE
    appliedLeftovers,\* FALSE or TRUE
    appliedDocker,   \* FALSE or TRUE
    appliedCaller,   \* 0 or 1
    appliedVersion,  \* 0 or 1
    appliedWhileLive \* FALSE or TRUE

vars == <<caller, fsVersion, ownerLive, hasDocker, hasLeftovers,
          previewed, previewVersion, previewDocker,
          applied, appliedLeftovers, appliedDocker, appliedCaller,
          appliedVersion, appliedWhileLive>>

Init ==
    /\ caller \in {0, 1}
    /\ fsVersion = 0
    /\ ownerLive \in {FALSE, TRUE}
    /\ hasDocker \in {FALSE, TRUE}
    /\ hasLeftovers \in {FALSE, TRUE}
    /\ previewed = FALSE
    /\ previewVersion = 0
    /\ previewDocker = FALSE
    /\ applied = FALSE
    /\ appliedLeftovers = FALSE
    /\ appliedDocker = FALSE
    /\ appliedCaller = 0
    /\ appliedVersion = 0
    /\ appliedWhileLive = FALSE

Preview ==
    /\ ~previewed
    /\ ~applied
    /\ previewed' = TRUE
    /\ previewVersion' = fsVersion
    /\ previewDocker' = hasDocker
    /\ UNCHANGED <<caller, fsVersion, ownerLive, hasDocker, hasLeftovers,
                   applied, appliedLeftovers, appliedDocker, appliedCaller,
                   appliedVersion, appliedWhileLive>>

Drift ==
    /\ previewed
    /\ ~applied
    /\ fsVersion = 0
    /\ fsVersion' = 1
    /\ UNCHANGED <<caller, ownerLive, hasDocker, hasLeftovers,
                   previewed, previewVersion, previewDocker,
                   applied, appliedLeftovers, appliedDocker, appliedCaller,
                   appliedVersion, appliedWhileLive>>

ToolStarts ==
    /\ ~applied
    /\ ~ownerLive
    /\ ownerLive' = TRUE
    /\ UNCHANGED <<caller, fsVersion, hasDocker, hasLeftovers,
                   previewed, previewVersion, previewDocker,
                   applied, appliedLeftovers, appliedDocker, appliedCaller,
                   appliedVersion, appliedWhileLive>>

ToolStops ==
    /\ ~applied
    /\ ownerLive
    /\ ownerLive' = FALSE
    /\ UNCHANGED <<caller, fsVersion, hasDocker, hasLeftovers,
                   previewed, previewVersion, previewDocker,
                   applied, appliedLeftovers, appliedDocker, appliedCaller,
                   appliedVersion, appliedWhileLive>>

ApplyRouted ==
    /\ previewed
    /\ ~applied
    /\ (~EnforceDigest \/ (fsVersion = previewVersion /\ hasDocker = previewDocker))
    /\ (~EnforceMcpTrashOnly \/ caller = 0 \/ ~hasDocker)
    /\ (~EnforceOwnerLiveness \/ ~ownerLive)
    /\ applied' = TRUE
    /\ appliedLeftovers' = (hasLeftovers /\ ~EnforceLeftoversRefusal)
    /\ appliedDocker' = hasDocker
    /\ appliedCaller' = caller
    /\ appliedVersion' = fsVersion
    /\ appliedWhileLive' = ownerLive
    /\ UNCHANGED <<caller, fsVersion, ownerLive, hasDocker, hasLeftovers,
                   previewed, previewVersion, previewDocker>>

Stutter ==
    UNCHANGED vars

Next ==
    \/ Preview
    \/ Drift
    \/ ToolStarts
    \/ ToolStops
    \/ ApplyRouted
    \/ Stutter

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ caller \in {0, 1}
    /\ fsVersion \in {0, 1}
    /\ ownerLive \in BOOLEAN
    /\ hasDocker \in BOOLEAN
    /\ hasLeftovers \in BOOLEAN
    /\ previewed \in BOOLEAN
    /\ applied \in BOOLEAN

NoLeftoversApplied ==
    ~appliedLeftovers

NoDriftedApply ==
    applied => (appliedVersion = previewVersion)

NoPermanentViaMcp ==
    (applied /\ appliedCaller = 1) => ~appliedDocker

NoUnownedOrLiveApply ==
    applied => ~appliedWhileLive

\* Positive reachability control: violated iff ApplyRouted is reachable.
NeverApplied ==
    ~applied

====
