# Invariants

This page lists the invariants tracked for the state machines in
`docs/state-machines.md`. For each invariant it gives:

- what it says;
- which code enforces it;
- which checks cover it.

## Status legend

The **primary** status is the strongest evidence tied to the invariant, in
this order:

1. **COUNTEREXAMPLE** — a model run (`_Limit*` cfg) shows a reachable
   violation. Every counterexample below is a documented limit, not a new
   defect.
2. **model-checked (formal/X)** — the invariant holds in a passing
   `formal/X.cfg`. Each model has mutation and reachability controls. The
   table identifies which properties have their own failing mutant.
3. **mutation-proven (case)** — `scripts/tests/planted-violations.py` breaks
   the guarded code and requires the named test to fail.
4. **property-tested (test)** — a bounded exhaustive or randomized Rust test.
5. **unit-tested (test)** — a named test that is not mutation-proven. It can
   be a unit test, an `eval_*` integration test, a rule test or a PTY script.
6. **review-only** — no test can fail on a break; review must catch it.

The models check a design abstraction of the code, not the Rust itself. They
were run with everystate (wasm CLI) through `scripts/formal/check.py`. A
model proves the protocol; a planted case ties the code to it. Where both
exist, both are listed.

## Process registry (`src/process.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| P1 | No process group is signalled after its leader was reaped, so a reused id is never killed. | `poll_exit` (reap and `Registry::unregister` under one lock); `kill_and_reap` (kill before reap) | model-checked (formal/ProcessRegistry `NoSignalAfterReap`; `_MutantSplitReap` fails) | mutation-proven `process/unregister` |
| P2 | On an interrupt with no spawn outliving `SPAWN_GRACE` and no second CLI signal, every child still alive at exit was killed. | `kill_and_exit`; `Registry::kill_all` | model-checked (formal/ProcessRegistry `NoOrphanOnExit`; `_MutantNoSpawnCount` fails) | mutation-proven `process/interrupt-kill`, `process/hangup` |
| P3 | No command starts after the interrupt flag is set. | `Registry::try_begin_spawn` (`Interrupted \| Exited` refused); `kill_and_exit` holds the lock through exit | model-checked (formal/ProcessRegistry `NoStartAfterInterrupt`; `_MutantNoInterruptCheck` fails) | unit-tested `registry_state_machine_enforces_phase_transitions` |
| P4 | Every child alive at a signal exit was killed, unconditionally. | — | COUNTEREXAMPLE (formal/ProcessRegistry_LimitGraceExpires: a spawn outliving the 2 s grace; formal/ProcessRegistry_LimitCliSecondSignal: a second CLI signal can leave a group alive when its spawn is still in flight or the registry is locked) | `try_kill_registered` attempts to kill registered groups without waiting for the lock |
| P5 | A timed-out command is killed with its whole group and reported as `TimedOut`, never `NotFound` or empty. | `output_within`; `kill_and_reap` | mutation-proven `process/command-timeout`, `process/descendants` | — |
| P6 | Each output stream holds at most `OUTPUT_LIMIT`. | `output_within` | mutation-proven `process/output-limit` | — |
| P7 | An interrupt exits without writing to stderr, which could block. | `kill_and_exit` | mutation-proven `process/interrupt-prompt` | — |

## TUI (`src/tui.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| T1 | An apply runs only the plan approved at that keystroke, and only while it still equals the displayed selection, operation and mode. | `approve`; `approved_plan_matches` | model-checked (formal/PreviewApply `RemovesOnlySelected`; `_MutantNoPlanMatch` fails) | unit-tested `approval_must_match_current_plan_and_operation` |
| T2 | A deselected finding never reaches the approved plan. | `effective_findings` | mutation-proven `tui/selection-plan` | — |
| T3 | Changing the selection or the permanent mode invalidates an earlier approval. | `approved_plan_matches` (recomputed, never stored) | unit-tested `changing_the_selection_invalidates_an_earlier_approval`, `approval_is_invalidated_when_shred_mode_changes` | — |
| T4 | A key with a modifier other than Shift never approves. | `handle_key` | mutation-proven `tui/modified-key-approval` | — |
| T5 | A typed answer stops at 32 characters; a mismatch is reported on the confirmation itself. | `type_answer` | mutation-proven `tui/input-limit`, `tui/confirmation-feedback` | — |
| T6 | A scan failure stays a failure on every results route for the session. | `show_results` | mutation-proven `review013/tui-scan-error` | — |
| T7 | During an apply no key quits; a bare `x` asks for a stop once, and the stop acts only between attempts. | `BackgroundWork::Applying`; `in_background`; `request_stop` | unit-tested `only_a_bare_x_during_an_apply_stops_it`, `a_stopped_apply_reports_what_was_not_attempted`, `background_work_enum_enforces_exclusive_states_and_transitions`; PTY `scripts/tests/tui.py` | stop semantics: J10 |
| T8 | Keys typed before a plan is displayed never toggle permanent mode or approve. | `settle` | unit-tested (PTY `scripts/tests/tui.py`, with a positive control) | — |

## Finding lifecycle (`src/app.rs`, `src/ops/mod.rs`, `src/safety.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| F1 | Apply consumes only the previewed findings and never rescans after consent. | `run_op` `app.rs` | model-checked (formal/PreviewApply `RemovesOnlyPreviewed`; `_MutantRescan` fails) | mutation-proven `eval/drift-new-target` |
| F2 | The sink removes only the object with the preview identity, rechecked through the parent handle. | `remove_path`; `checked_removal_root` | model-checked (formal/PreviewApply; `_MutantPathOnly` fails) | mutation-proven `eval/drift-swapped-target` |
| F3 | A Trash move removes only the previewed object. | `remove_path` (last identity check, then a path-based move) | COUNTEREXAMPLE (formal/PreviewApply_LimitTrashWindow: a same-user rename between `file_identity_at` and `trash_context().delete`) | documented in SECURITY.md |
| F4 | A filesystem finding without a preview identity is refused. | `apply_verified_finding` | unit-tested `shared_sink_refuses_finding_without_preview_identity` | — |
| F5 | Protected targets are dropped at preview and refused at the sink. | `filter_protected_findings`; `validate_path_for_deletion` `safety.rs` | mutation-proven `protect/built-in-preview`, `protect/home-ancestors` | — |
| F6 | Only `validate_path_for_deletion` makes a `VerifiedTarget`, and only the sink deletes. | type privacy; ast-grep `no-direct-filesystem-delete` | unit-tested (`rule-tests/no-direct-filesystem-delete-test.yml`) | — |
| F7 | A confirmation flag never adds or widens an action; `--shred` only maps Trash to Shred. | `effective_actions` `report.rs` | property-tested (`properties::effective_actions_never_widens_or_adds_targets`) | — |
| F8 | A removal root on a device other than its parent's is refused in both modes. | `checked_removal_root` | mutation-proven `sink/removal-root-device` | — |
| F9 | An unwritable journal refuses an apply before anything starts. | `check_writable` `app.rs` | mutation-proven `eval/safety-journal-preflight`, `eval/trash-journal-preflight` | — |

## Journal (`src/journal.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| J1 | Write-ahead: every mutation has a synced attempt record before it. | `apply_verified_finding` calls `begin` before `remove_path`, `append_at` | model-checked (formal/JournalWAL `WriteAhead`; `_MutantMutateFirst` fails) | mutation-proven `journal/sync-before-mutate`, `journal/enospc-write-ahead`; live conformance `journal::tests::wal_conformance` |
| J2 | An attempt and its result never land in two rotation generations. | `JournalAttempt.rotation_lock`, held until `finish_record_at`; `rotate_if_needed` | model-checked (formal/JournalWAL `PairInOneGeneration`; `_MutantEarlyUnlock`, `_MutantRotationNoLock` fail) | unit-tested `attempt_guard_keeps_a_pair_in_one_rotation_generation`; live conformance `journal::tests::wal_conformance` (with early-unlock negative control) |
| J3 | A complete history read never shows a live attempt as interrupted. | `acquire_history_lock`; `read_complete_history` | model-checked (formal/JournalWAL `NoLiveOrphanRead`; `_MutantReaderNoLock` fails) | live conformance `journal::tests::wal_conformance` (blocking reader + crash control); assumes nobody deletes `journal.lock` by hand (display only, fails safe) |
| J4 | Rotation shifts generations and drops only the oldest, never truncating, and only from `check_writable`. | `check_writable`; `rotate_if_needed` | unit-tested `rotation_shifts_files_and_clobbers_the_oldest_generation` | model: JournalWAL `Rotate` |
| J5 | Concurrent writers never interleave or lose records. | `append_at` exclusive flock | unit-tested `concurrent_writers_preserve_every_record` | — |
| J6 | A record after a torn tail starts on its own line. | `append_at` | mutation-proven `journal/torn-tail-newline` | unit-tested `a_record_after_a_truncated_line_starts_on_its_own_line`; live conformance `journal::tests::wal_conformance` |
| J7 | A failed result write keeps the operation's own result. | `preserve_operation_result` | unit-tested `finish_keeps_successful_result_when_journal_write_fails` | — |
| J8 | A result's failure text is cut to an 8 KiB excerpt. | `error_excerpt` | mutation-proven `journal/bounded-error` | — |
| J9 | Journal and lock leaves are regular files, owned by the user and singly linked, never followed. | `open_regular_at` | mutation-proven `journal/foreign-owner`, `eval/safety-journal-symlink`, `eval/safety-hardlink-journal` | — |
| J10 | After a stop, no later attempt opens, creates or writes anything; the one in progress finishes; one admission lets exactly one attempt through. | `refuse_if_stopped`; `admit`; `begin` | mutation-proven `journal-stop/begin`, `/command`, `/before-open`, `/uv-lock`, `/one-admission`, `/dropped-admission`, `/model`, `/model-admit` | property-tested `journal::tests::stop_model::the_stop_protocol_holds_in_every_bounded_interleaving` |

## Permanent-deletion quarantine (`src/ops/mod.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| Q1 | Only the approved object is deleted; a mismatch at the quarantine name restores the original name. | `verify_quarantined_target` | model-checked (formal/Quarantine `DeletesOnlyApproved`; `_MutantNoVerify` fails) | unit-tested `quarantine_identity_mismatch_restores_the_original_name` |
| Q2 | Quarantine and restore renames never replace an occupied name. | `rename_no_replace` (`NOREPLACE`) | model-checked (formal/Quarantine `NothingClobbered`; `_MutantPlainRename` fails) | mutation-proven `sink/rename-no-replace` |
| Q3 | A removal refused before anything was removed puts the target back at its name. | `QuarantineCleanup::Preparing` | mutation-proven `sink/refused-removal-restored` | model: Quarantine `NoObjectVanishes`; unit-tested `quarantine_cleanup_state_machine_prevents_restore_after_removal` |
| Q4 | That restore also puts back every permission it added. | `QuarantineCleanup::finish_or_restore` | mutation-proven `sink/restored-modes` | — |
| Q5 | A restore that cannot happen keeps both names and reports the quarantine path. | `restore_quarantined_target` | unit-tested `quarantine_restore_failure_preserves_both_names_and_reports_quarantine_path` | — |
| Q6 | A file's final unlink removes the verified object. | `dir.remove_file(quarantine_name)` | COUNTEREXAMPLE (formal/Quarantine_LimitKnowsQuarantine: a same-user process that learns the random name swaps the file between verification and unlink) | documented in `remove_path` |
| Q7 | Directory recursion stays bound to the verified tree. | open handle and recursive walk in `remove_path` | review-only (SECURITY.md documents why deterministic tests cannot reach every repeated check) | — |

## `trash-empty --only-devtrim` matching (`src/ops/mod.rs`, `src/journal.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| O1 | Only entries whose current incarnation devtrim moved (identity **and** entry ctime) are listed. | `trash_findings_moved_by_devtrim` | model-checked (formal/TrashOwnership `PurgesOnlyOwnEntries`; `_MutantIdentityOnly` fails) | mutation-proven `trash/only-devtrim-identity`, `trash/move-provenance` |
| O2 | A pinned entry whose ctime changed after the preview is refused at apply. | `remove_path`; `require_trash_entry` `safety.rs` | model-checked (formal/TrashOwnership; `_MutantNoApplyRecheck` fails) | mutation-proven `trash/apply-entry`; reached only by tests today (see O9) |
| O3 | The sink journals only the identity of the object the finding approved. | `apply_verified_finding` | mutation-proven `trash/journal-approved-identity`, `trash/journal-identity` | — |
| O4 | An entry ctime is recorded only on an ok result that carries an identity. | `finish_trashed` | mutation-proven `trash/entry-time-record` | — |
| O5 | A history that cannot be read whole (malformed, oversized, unreadable) refuses everything. | `read_complete_history` | mutation-proven `trash/incomplete-history`, `review013/trash-complete-owned`, `-malformed`, `-budget` | — |
| O6 | The held-descriptor ctime counts only for a folder or a single-link file. | `trash_entry_changed`, `entry_changed_of` | mutation-proven `trash/single-link`, `trash/held-single-link` | — |
| O7 | An item replaced after it was judged is never purged; each item is read once. | `trash_findings_where` | mutation-proven `trash/judged-identity` | — |
| O8 | A Trash move is refused under a folder another account could change (mode, ACL, sticky shared parent, parent identity). | `refuse_shared_trash_ancestors` | mutation-proven `trash/ancestor-mode`, `trash/ancestor-acl`, `trash/parent-sticky`, `trash/parent-identity` | — |
| O9 | `--only-devtrim` never purges. | `app.rs` | mutation-proven `eval/trash-only-apply` | — |
| O10 | A purge on the narrowed list would remove only devtrim's own entries, unconditionally. | — | COUNTEREXAMPLE (formal/TrashOwnership_LimitApplyWindow: a re-trash between the recheck and the quarantine rename) | a second gap, between the move and the ctime capture, is not modelled; it is why O9 exists |
| O11 | One refused Trash item does not block the rest. | `purge_trash` | mutation-proven `trash/continue-past-refusal` | — |

## Local Docker `buildx` pinning (`src/ops/docker.rs`, `src/ops/mod.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| B1 | Remote `buildx` endpoints are never pruned. | `is_local_docker_host`; `is_local_buildx_node`; `write_pinned_buildx_config` | model-checked (formal/BuildxPin `NoRemotePrune`; `_MutantAllowRemote` fails) | — |
| B2 | Concurrent apply attempts never collide on or overwrite a pin directory. | `allocate_private_docker_config` (`0700` `O_EXCL` `attempt-<pid>-<seq>`, `0600` `O_CREAT\|O_EXCL` files) | model-checked (formal/BuildxPin `NoCrossAttemptCollision`; `_MutantSharedPinDir` fails) | — |
| B3 | Every `buildx` prune runs only against backing nodes re-verified live at apply time, assuming no same-user container swap under the pinned name and socket after verification. | `verify_local_buildx_builder`; `Docker::apply`; `run_command_authority` `ops/mod.rs` | model-checked (formal/BuildxPin `NoUnverifiedNodePrune`; `_MutantNoReverify` fails) | — |
| B4 | Every `buildx` prune hits only the exact container ID verified at apply, unconditionally. | `write_pinned_buildx_config` (pins node name and local socket only) | COUNTEREXAMPLE (formal/BuildxPin_LimitSameSelectorReplacement: same-user container replacement reusing the pinned node name and local socket between verification and prune) | documented in `docs/state-machines.md` |

## `uv` cache lock and stop admission (`src/ops/caches.rs`, `src/safety.rs`, `src/journal.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| U1 | The `uv` cache is never moved while a `uv` process holds its shared `flock`. | `lock_uv_cache` `safety.rs` (`NonBlockingLockExclusive`); `apply_uv_cache_finding` `ops/mod.rs` | model-checked (formal/UvLockStop `NoMoveWhileUvRunning`; `_MutantNoLock` fails) | mutation-proven `caches/uv-lock` |
| U2 | After a stop request (`x`), `<uv cache>/.lock` is never created or opened without an active admission obtained before stop (`journal::admit`). | `journal::admit` `journal.rs` before `lock_uv_cache` (`caches.rs`); `journal::begin` | model-checked (formal/UvLockStop `NoLockWithoutAdmissionAfterStop`; `_MutantCheckStopAfterLock` fails) | mutation-proven `journal-stop/uv-lock` |
| U3 | A `uv` cache move in flight never overlaps with a running `uv` process. | `UvCacheLock` held across `apply_uv_cache_finding` until return (`caches.rs`) | model-checked (formal/UvLockStop `NoConcurrentMoveAndUv`; `_MutantNoLock` fails) | — |

## Cryptographic plan-digest & approval binding (`src/report.rs`, `src/app.rs`, `src/mcp.rs`, `desktop/src/model.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| A1 | MCP stays strictly read-only unless launched with `--allow-apply`, and unattended MCP `apply` never runs when `plan_danger >= 9` or any actionable action is not a Trash move (permanent `Shred`, or a typed `Command` such as a Docker prune or a simulator delete). | `mcp::tool_apply` (`!allow_apply`, `danger <= MAX_UNATTENDED_DANGER && trash_only`) | model-checked for the read-only default, the danger bound and Shred mode (formal/PlanApplyBinding `NoHighDangerUnattended`; `_MutantAllowHighDangerUnattended` and `_MutantAllowSelfApproval` fail); the model has no typed-command state, so that half rests on the eval and the planted case | mutation-proven `mcp/read-only-default` and `mcp/trash-only` (eval `eval_mcp_apply_refuses_a_plan_holding_a_permanent_command`); unit-tested `mcp_apply_refuses_without_approval_and_refuses_drifted_digest`; live conformance `mcp::tests::plan_apply_binding_conformance_matches_tla_matrix` |
| A2 | Digest-bound CLI (`--expect-digest`) and MCP `apply` hash the operation, labels, projects, targets, identities, sizes, danger, actions and complete `CommandAuthority` (including Buildx backing nodes) and refuse whenever the fresh preview digest differs, even when the fresh plan is empty. | `report::plan_digest`; `app.rs` `run_plan`; `mcp.rs` `tool_apply` | model-checked (formal/PlanApplyBinding `NoDriftedApply`; `_MutantNoDigestCheck` and `_MutantOmitBuildxNode` fail) | mutation-proven `mcp/digest-drift`, `cli/expect-digest-drift`; property-tested `plan_digest_detects_any_target_size_danger_or_action_mutation`; live conformance `mcp::tests::plan_apply_binding_conformance_matches_tla_matrix` |
| A3 | Desktop `ConfirmPhase::Reviewing` is invalidated on any selection, shred-mode, or rescan change via monotonic `selection_epoch`. | `desktop/src/model.rs` `invalidate_confirmation`, `ConfirmPhase::can_confirm` | model-checked (formal/PlanApplyBinding `NoStaleSelectionApply`; `_MutantNoEpochInvalidation` fails) | unit-tested `selection_change_invalidates_open_confirmation_review`, `confirm_phase_and_free_plan_reject_stale_epochs_and_invalid_digests` |

## Multi-category routed cleanup (`src/ops/mod.rs`, `src/app.rs`, `src/mcp.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| C1 | Multi-category `clean` / `free` routing never mutates report-only `leftovers` or unknown categories. | `ops::plan_clean_all`, `ops::apply_routed` | model-checked (formal/CompositeClean `NoLeftoversApplied`; `_MutantLeftovers` fails) | eval `eval_unified_clean_previews_and_routes_through_owning_categories` |
| C2 | Routed multi-category apply refuses drift when `--expect-digest` is supplied and enforces owning category liveness before mutation. | `app::run_plan`, owning `Op::apply` | model-checked (formal/CompositeClean `NoDriftedApply`, `NoUnownedOrLiveApply`; `_MutantDigest`, `_MutantLiveness` fail) | mutation-proven `cli/expect-digest-drift` |
| C3 | Unattended MCP `clean` / `free` apply never runs permanent commands (`Docker`, `Simulators`) or `Shred`. | `mcp::unattended_eligible`, `mcp::tool_apply` | model-checked (formal/CompositeClean `NoPermanentViaMcp`; `_MutantMcpCommand` fails) | property-tested `mcp_unattended_eligibility_forbids_non_trash_and_high_danger`; mutation-proven `mcp/trash-only` |

## Desktop Disk Explorer (`desktop/src/model.rs`, `desktop/src/main.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| E1 | A listing starts only when Explorer is visible and has no request in flight. | `Explorer::take_request`, `poll` | model-checked (formal/Explorer `DemandOnly`, mutants Eager and Duplicate) | `explorer_defers_until_visible_and_coalesces_navigation` |
| E2 | Only a reply for the selected path can supply rows or an error. Navigation clears the previous result. | `Explorer::navigate`, `Explorer::finish`, `build_explorer` | model-checked (formal/Explorer `ResultMatchesSelection`, mutants KeepRows and Stale) | `explorer_discards_rows_before_a_failed_navigation_and_waits_for_retry` |

## Desktop apply delivery (`desktop/src/model.rs`, `desktop/src/main.rs`, `desktop/src/worker.rs`)

The model starts with one eligible review and allows one worker to exit
before admission, after admission or after queuing a result. `Rejected`,
`Unknown` and `Reported` distinguish the three user-visible outcomes of
`ConfirmPhase::Finished`. A reported result can include a cleanup failure.
The check assumes the UI polls after disconnection. It cannot determine
what a subprocess changed on disk or detect a worker that stays connected
but stops responding.

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| DW1 | A rejected send reports that cleanup did not start and leaves quit available. | `dispatch_confirmed_apply` checks admission before entering `Applying`. | model-checked (formal/DesktopWorker `OnlyAdmitted`, mutant IgnoreRejection) | `_ReachRejected` |
| DW2 | After an accepted send, polling a disconnected worker with no result reports an unknown outcome and releases the quit guard. | `drain_worker` distinguishes an empty queue from a disconnected one. | model-checked (formal/DesktopWorker `LossReleasesQuit`, mutant IgnoreLoss) | `_ReachUnknown` |
| DW3 | A queued result takes precedence over a subsequent disconnect. | `drain_worker` delivers `ApplyDone` before handling worker loss. | model-checked (formal/DesktopWorker `KeepResult`, mutant DiscardReply) | `_ReachQueuedReply` |
| DW4 | One confirmation permits at most one send attempt, even after loss of a result. | `dispatch_confirmed_apply` consumes the review. | model-checked (formal/DesktopWorker `OneAttempt`, mutant Retry) | — |

## Growth snapshot publication (`src/growth.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| G1 | The visible history holds the latest committed samples in order up to the retention limit. | `append_snapshot` holds an exclusive lock across read, trim, write and rename. | model-checked (formal/GrowthSnapshot `LatestCommits`, mutants NoLock and Unbounded) | Three writers and two retained samples exercise eviction. |
| G2 | Each published file has completed a successful file sync. | `append_snapshot` calls `sync_all` before `renameat`. | model-checked (formal/GrowthSnapshot `SyncedBeforePublish`, mutant NoSync) | Directory durability is outside this model. |

## Tracked-file index & HEAD gate (`src/ops/project.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| TI1 | A folder committed in `HEAD` is never offered for deletion, whether the index is intact, missing/empty, partially repopulated, or stages a removal. | `TrackedIndex::list` (combines `ls-files` and `ls-tree -r HEAD`) | model-checked (formal/TrackedIndexGate `NoCommittedFolderOffered`; `_MutantIndexOnly`, `_MutantEmptyIndexFallbackOnly` fail) | mutation-proven `project/empty-index`, `project/partial-index`; property-tested `tracked_ancestors_union_matches_reference_for_index_and_head` |
| TI2 | A failed listing is treated as an unborn branch only when no commit exists and full `for-each-ref` output is empty (never `--count=1`). | `TrackedIndex::list`; `unborn_branch` | model-checked (formal/TrackedIndexGate `NoRefusedTreeTreatedAsUnborn`; `_MutantUnbornCountOne` fails) | mutation-proven `project/unreadable-last-commit`, `project/unborn-every-ref` |
| TI3 | A folder tracked in the Git index is never offered for deletion. | `TrackedIndex::list` | model-checked (formal/TrackedIndexGate `NoIndexTrackedFolderOffered`; `_ReachOffer` confirms `Offer` is reachable) | property-tested `tracked_ancestors_union_matches_reference_for_index_and_head` |

## Dashboard list (`src/dashboard/app.js`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| DL1 | Whenever “Show more” is enabled, displayed rows match the current folder, query and page count. | The input handler disables the button and `renderList` discards stale searches using `searchSeq`. | model-checked (formal/DashboardList `RowsAreCurrent`, mutants MoreWhileTyping and StaleSearch) | `_ReachDropped` |
| DL2 | When the button is disabled, a frame is scheduled or a current search is pending. | The input handler schedules `renderList`, which enables the button on completion. | model-checked (formal/DashboardList `NeverStuck`) | No dedicated mutant. |
| DL3 | Switching languages preserves the item in the detail panel. | `applyLang` restores `viewState.described` after rendering. | model-checked (formal/DashboardList `SwitchKeepsDetail`, mutant LanguageResetsDetail) | — |

## Process liveness (`src/liveness.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| PL1 | `gather` never returns while a process active at the start of the final pass changed program under the same id without being re-asked. | `gather` (`(id, version)` key) | model-checked (formal/ProcessLiveness `ConsistentSnapshot`; `_MutantDropVersion` fails) | mutation-proven `liveness/same-id`, `liveness/moving-build` |
| PL2 | A silent process past `HESITATION` never reads as non-Gradle. | `held_by_gradle` | model-checked (formal/ProcessLiveness `FailClosedGradleSilent`; `_MutantSilentSafe` fails) | unit-tested `a_process_that_does_not_say_what_it_is_keeps_the_folder_it_works_in` |

## Superproject `DISK_SPACE_KEEP` (`src/ops/project.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| SK1 | A submodule recorded by a paused superproject, or under one created during checking, is spared. | `keep_marker`; `refuse_kept` | model-checked (formal/SuperprojectKeep `RecordedSubmoduleSpared`; `_MutantDropRecheck`, `_MutantIgnoreSubmodule` fail) | mutation-proven `project/superproject-keep` |
| SK2 | A submodule recorded by an already-existing superproject's index between `records_submodule` and removal is spared, unconditionally. | — | COUNTEREXAMPLE (formal/SuperprojectKeep_LimitIndexChangeRace) | documented limit |

## MCP framing & authorization (`src/mcp.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| MF1 | `apply` never runs without `--allow-apply`. | `mcp::tool_apply` | model-checked (formal/McpFraming `NoApplyWithoutFlag`; `_MutantAllowUnflaggedApply` fails) | mutation-proven `mcp/read-only-default` |
| MF2 | `apply` never runs without a fresh matching `plan_digest`. | `mcp::tool_apply` | model-checked (formal/McpFraming `NoApplyWithoutFreshDigest`; `_MutantSkipDigest` fails) | mutation-proven `mcp/digest-drift` |
| MF3 | Abstracted oversize framed messages are rejected before `CallApply` can run. (Pre-allocation byte loop itself is outside the model.) | `read_bounded_line`; `read_message` | model-checked (formal/McpFraming `NoOversizeRead`, `NoApplyAfterOversize`; `_MutantNoByteCap` fails) | — |

## Blood terminal scan

The bounded model covers two scans, ten progress messages per scan and
one final report. The PTY checks exercise the real menu and both locales.

| ID | Invariant | Model and negative control |
| --- | --- | --- |
| BT1 | All progress messages and the final reply can queue before a read. | BloodTuiScan RoomForReply, ShortQueue |
| BT2 | A new scan cannot start until the last reply has drained. | BloodTuiScan IdleDrained, ReleaseEarly |
| BT3 | The displayed count belongs to the active scan. | BloodTuiScan MatchingCount, KeepCount |
| BT4 | Only the final reply publishes a report. | BloodTuiScan ReportOnly, PublishTally |
| BT5 | A partial report always warns, independently of the previous scan. | BloodTuiScan PartialVisible, HideFailure |
| BT6 | Leaving the progress screen prevents a late result from publishing. | BloodTuiScan NoLatePublish, AcceptLate |

## Blood guarded Trash move

One target, one invocation and at most one later manual request against
the unresolved journal. A real receipt is a model input.

| ID | Invariant | Model and negative control |
| --- | --- | --- |
| BG1 | Only an approved request reaches the journal or dispatch. | BloodGuardedMove ApprovedOnly, BypassReview |
| BG2 | The attempt is recorded before dispatch. | BloodGuardedMove AttemptFirst, SkipAttempt |
| BG3 | Dispatch requires a fresh check after the attempt. | BloodGuardedMove FreshAfterAttempt, Stale |
| BG4 | A missing receipt cannot produce a success record. | BloodGuardedMove ReceiptOnly, InventReceipt |
| BG5 | Desktop success needs a valid reply and a successful journal result. | BloodGuardedMove ReplyRequired, IgnoreReply |
| BG6 | A known refusal precedes any attempt. | BloodGuardedMove RefusalIsPreflight, FalseRefusal |
| BG7 | A later request after restart cannot bypass a pending attempt. | BloodGuardedMove PendingBlocks, ForgetPending |
| BG8 | The controller never resends an unknown request automatically. | BloodGuardedMove NoRetry, Retry |
| BG9 | Success requires the ordered paths and total bytes in the reply to match the approved selection. | BloodGuardedMove SelectionRequired, IgnoreSelection |

## Blood uv cache admission

One directory, one possible competing user and one Trash attempt.

| ID | Invariant | Model and negative control |
| --- | --- | --- |
| BU1 | A denied attempt cannot create a lock file. | BloodUvLock AdmissionFirst, EarlyCreate |
| BU2 | An existing shared lock prevents dispatch. | BloodUvLock ContentionRefused, IgnoreBusy |
| BU3 | A changed lock identity or invalid marker prevents dispatch. | BloodUvLock RecheckRequired, SkipCheck |
| BU4 | Exclusive ownership continues through receipt inspection. | BloodUvLock HeldThroughReceipt, EarlyUnlock |
| BU5 | A missing or mismatched receipt leaves the result unknown. | BloodUvLock VerifiedOutcome, TrustReply |

## Blood Buildx approval

The model holds the socket and byte estimate fixed while the worker
and the preferred alias can change. The recorder exercises the real
command selection, journal and isolated configuration with synthetic
Docker responses. Neither check can guarantee that the daemon stays
unchanged after the last observation.

| ID | Invariant | Model and negative control |
| --- | --- | --- |
| BX1 | The post-journal listing must still select the reviewed builder and workers. | BloodBuildx ReviewBound, SizeOnly |
| BX2 | A worker change during measurement prevents dispatch. | BloodBuildx WorkersConfirmed, TrustDU |
| BX3 | Dispatch requires a verified store and successful configuration creation. | BloodBuildx PinnedInputs, Unpinned |
| BX4 | Dispatch never reuses a query configuration. | BloodBuildx FreshOnly, Reuse |
| BX5 | The dispatch configuration contains only the approved builder. | BloodBuildx SingleBuilder, All |
| BX6 | The command cannot substitute a different alias for the approved name. | BloodBuildx ReviewedBuilder, Alias |

## Counts by primary status

| Status | Count | IDs |
|---|---|---|
| model-checked | 71 | P1 P2 P3 T1 F1 F2 J1 J2 J3 Q1 Q2 O1 O2 B1 B2 B3 U1 U2 U3 A1 A2 A3 C1 C2 C3 E1 E2 DW1 DW2 DW3 DW4 G1 G2 TI1 TI2 TI3 DL1 DL2 DL3 PL1 PL2 SK1 MF1 MF2 MF3 BT1 BT2 BT3 BT4 BT5 BT6 BG1 BG2 BG3 BG4 BG5 BG6 BG7 BG8 BG9 BU1 BU2 BU3 BU4 BU5 BX1 BX2 BX3 BX4 BX5 BX6 |
| mutation-proven | 24 | P5 P6 P7 T2 T4 T5 T6 F5 F8 F9 J6 J8 J9 J10 Q3 Q4 O3 O4 O5 O6 O7 O8 O9 O11 |
| property-tested | 1 | F7 (`stop_model` backs J10, which is mutation-proven) |
| unit-tested | 9 | T3 T7 T8 F4 F6 J4 J5 J7 Q5 |
| review-only | 1 | Q7 |
| COUNTEREXAMPLE | 6 | P4 F3 Q6 O10 B4 SK2 |
| **total** | **112** | |

Each COUNTEREXAMPLE is a known, documented limit: a same-user race, a
timing bound, or the CLI's deliberate second-signal exit. None is a new
defect in the code. No passing model configuration found a violation.

## What is not proven

- **The Rust is not the model.** The models abstract the code. The planted
  cases tie part of the code to them, as listed above. The rest rests on
  review of the mapping in `docs/state-machines.md`.
- **Real kernel timing.** Real signal delivery, `flock` fairness, APFS
  `rename` and ctime semantics, and NSFileManager's Trash move are taken as
  axioms.
- **Same-user adversaries.** The model allows them only on the names it lists.
- **Traces.** everystate's wasm CLI reports the violated invariant and the
  depth, but no trace. Each counterexample above was confirmed by the
  invariant it names and by reading the model, not from a printed trace.
