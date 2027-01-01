# State machines

This page maps 24 devtrim protocols. For each it
lists the states, the transitions, the guard on each transition and where the
transition happens in the code. It also says whether the machine is
**explicit** (an `enum` whose variants are the states) or **implicit** (the
state is spread over booleans, counters, `Option`s, files or the order of
statements).

The models in `formal/` check the consequential ones. You run them with
`python3 -B scripts/formal/check.py <everystate-package>`; "Running the
models" at the end of this page explains how. `docs/invariants.md` lists the
tracked invariants, evidence, and limits.

| Machine | Kind | Model |
|---|---|---|
| 1. Process registry | explicit (`RegistryPhase` + `Registry`) | `formal/ProcessRegistry.tla` |
| 2. TUI screen and worker | explicit (`Screen` + `BackgroundWork`) | `formal/PreviewApply.tla` (approval part) |
| 3. Finding lifecycle | implicit | `formal/PreviewApply.tla` |
| 4. Journal | explicit lock guard (`FlockGuard`) plus WAL files | `formal/JournalWAL.tla`; stop protocol: `journal::tests::stop_model` |
| 5. Permanent-deletion quarantine | explicit (`QuarantineCleanup`) | `formal/Quarantine.tla` |
| 6. `trash-empty --only-devtrim` matching | implicit | `formal/TrashOwnership.tla` |
| 7. Local Docker `buildx` pinning | implicit (`PrivateDockerConfigGuard`) | `formal/BuildxPin.tla` |
| 8. `uv` cache lock and stop admission | implicit (`Admission` + `UvCacheLock`) | `formal/UvLockStop.tla` |
| 9. Cryptographic plan-digest & approval binding | explicit (`ConfirmPhase` + `plan_digest` + `--expect-digest`) | `formal/PlanApplyBinding.tla` |
| 10. Multi-category routed cleanup | explicit (`CleanAllPlan` + `ops::apply_routed` + `FreePlan`) | `formal/CompositeClean.tla` |
| 11. Desktop Disk Explorer | explicit (`ExplorerPhase`) | `formal/Explorer.tla` |
| 12. Growth snapshot publication | explicit (`SyncedSnapshots`) | `formal/GrowthSnapshot.tla` |
| 13. Tracked-file index & HEAD gate | explicit (`HeadTreeState` + `TrackedIndex::list`) | `formal/TrackedIndexGate.tla` |
| 14. Dashboard list | explicit `viewState` (`app.js`) | `formal/DashboardList.tla` |
| 15. Process liveness gather | implicit | `formal/ProcessLiveness.tla` |
| 16. Superproject `DISK_SPACE_KEEP` | implicit | `formal/SuperprojectKeep.tla` |
| 17. MCP framing and apply gate | implicit | `formal/McpFraming.tla` |
| 18. Desktop worker delivery | explicit (`WorkerState` and `ConfirmPhase`) | `formal/DesktopWorker.tla` |
| 19. Blood aggregate TUI scan | explicit messages, view and busy flag | `formal/BloodTuiScan.tla` |
| 20. Blood guarded Trash request | review, journal, move, paired reply and restart | `formal/BloodGuardedMove.tla` |
| 21. Blood uv cache lock | journal admission, lock, validation and receipt | `formal/BloodUvLock.tla` |
| 22. Blood command execution | consent, batch validation, journal, dispatch and restart | `formal/BloodCommand.tla` |
| 23. Blood history and releases | retention checks, installer exclusion and receipt | `formal/BloodRetention.tla` |
| 24. Blood Buildx | selected local alias, worker identity and isolated dispatch | `formal/BloodBuildx.tla` |

---

## 1. Process registry (`src/process.rs`)

**Kind: explicit.** The `LIVE` mutex protects a single `Registry`.
`Registry` holds:

- `groups: BTreeSet<i32>`, the process groups that are registered;
- `phase: RegistryPhase`, an explicit enum with three states:
  - `Running { spawning: usize }` — normal execution; new spawns increment `spawning`;
  - `Interrupted { spawning: usize }` — stop signal received; new spawns are refused while in-flight spawns finish during `SPAWN_GRACE`;
  - `Exited` — all registered groups have been signalled and devtrim is exiting with the lock held (all spawn/unregister/interrupt transitions refused).

There is also a `Condvar`, `SPAWNED`. Exhaustive transition methods on
`Registry` (`try_begin_spawn`, `finish_spawn`, `unregister`,
`begin_interrupt`, `kill_all`) enforce valid transitions.

**States of one command:** `Idle → Counted → Forked → Registered → Reaped`.
The exits are `Refused` and `Killed`.

**State of the registry:** `Running → Interrupted → Exited`.

| Transition | Guard | Where |
|---|---|---|
| Idle → Counted (`try_begin_spawn`) | `Running { spawning }`; `Interrupted \| Exited` returns `Err(Interrupted)` | `Registry::try_begin_spawn`; `spawn_registered` |
| Counted → Forked | `Command::spawn` runs with the lock released, so spawns run in parallel | `spawn_registered` |
| Forked → Registered (`finish_spawn`) | re-takes the lock; `Running \| Interrupted` with `spawning > 0` decrements `spawning`, inserts `group` on `Ok`, and notifies `SPAWNED` | `Registry::finish_spawn` |
| Registered → Reaped (`unregister`) | `try_wait` reaps, and the group is unregistered in the same critical section (refused in `Exited`) | `Registry::unregister`; `poll_exit` |
| Registered → Killed (timeout) | the group is killed **before** the leader is reaped, so the id cannot be reused | `kill_and_reap` |
| Running → Interrupted (`begin_interrupt`) | the first stop signal | `Registry::begin_interrupt`; `kill_and_exit` |
| Interrupted: wait | `wait_timeout_while(has_spawning, SPAWN_GRACE = 2 s)` | `kill_and_exit` |
| Interrupted → Exited (`kill_all`) | `kill_all` (`SIGKILL` to every registered group, transitions `phase = Exited`), then `exit(128+sig)` **with the lock still held** | `Registry::kill_all` |
| CLI second signal → Exited | non-blocking `try_kill_registered` (`LIVE.try_lock()` -> `kill_all` if unlocked), then `std::process::exit` at once without waiting for in-flight spawns | `exit_on_interrupt`; `try_kill_registered` |
| TUI second signal → Exited | `kill_and_exit`, which does kill | `forward_interrupts` |
| TUI first signal | recorded, then acted on by the view's thread through `restore_and_exit`, which calls `kill_and_exit` | `received`; `tui.rs` |

**Invariants**, model-checked in `formal/ProcessRegistry.tla`:

- No group is signalled after its leader was reaped.
- At exit, every child still alive was killed.
- No command starts after the interrupt.

**Limits the model shows** (the `_Limit*` controls):

- a spawn that takes longer than `SPAWN_GRACE`;
- a second signal in the CLI while a command is mid-fork (not yet registered) or while `LIVE` is held.

In both cases a live child can outlive devtrim.

---

## 2. TUI screen and worker (`src/tui.rs`)

**Kind: explicit, plus implicit selection/mode fields.** The `Screen` enum
has seven states: `Menu`, `Loading`, `Results`, `Detail`, `Confirm`, `Outcome`
and `Error`. `Intent { None, Load, Apply, Quit }` and
`BackgroundWork` are explicit too:

- `BackgroundWork::Idle` — no worker active;
- `BackgroundWork::Scanning { started, board }` — carries optional `ScanBoard` and never an `ApplyMonitor`;
- `BackgroundWork::Applying { started, monitor }` — always carries its `Arc<ApplyMonitor>` and never a `ScanBoard`.

`try_start_scan` and `try_start_apply` refuse to start while `!Idle`, and
`finish` returns `BackgroundWork` to `Idle`.

Other relevant fields on `App` include

- `confirmation: Option<ConfirmationKind>`;
- `excluded: BTreeSet<usize>`;
- `shred: bool`;
- `input: String`;
- `operation: Option<Operation>`.

The cumulative failure flag is implicit as well.

| Transition | Guard | Where |
|---|---|---|
| any → Loading (scan) | `Intent::Load`; `try_start_scan` (`Idle → Scanning`), clears selection, `shred`, `confirmation` and `input` | `begin_load` |
| Loading → Results | the worker returns its findings; `background.finish()` (`→ Idle`) | `finish_load`; `show_results` |
| Loading → Error | the worker fails | `fail` |
| Results: toggle the selection | the row is selectable; this only narrows (`excluded`) | `toggle_selected`, `toggle_all` |
| Results: toggle `shred` | `can_toggle_shred` | `handle_results_key` |
| Results ↔ Detail | `Enter` opens the detail view. `Esc`, `Enter` or `b` returns to Results | `handle_results_key`, `handle_detail_key` |
| Results → Confirm | an applying operation with at least one selected actionable finding; `confirmation` is computed from **the current** `effective_findings` | `begin_confirmation` |
| Confirm → Results | `Esc` in any confirmation, or `n` / `N` on a yes/no prompt | `handle_confirm_key` |
| Confirm → Confirm | A typed mismatch clears the input and shows a warning | `handle_confirm_key` |
| Confirm → `Intent::Apply(plan)` | `y` / `Y`, or the exact typed GB / `PURGE <gb>`; the plan is `effective_findings()` read **at that keystroke** | `approve` |
| `Intent::Apply` → Loading (apply) | `approved_plan_matches`, then `try_start_apply` (`Idle → Applying`); otherwise an error | `begin_apply`, `approved_plan_matches` |
| Loading (apply): `x` | `background.is_applying()` and a bare `x`; `monitor.request_stop()` once | `in_background`; `request_stop` |
| Loading (scan): `q` / Ctrl-C | `restore_and_exit(SIGINT)` | `in_background` |
| Loading (any): signal | `restore_and_exit(signal)` | `in_background` |
| Loading → Outcome | the apply returns; `background.finish()` (`→ Idle`) | `in_background`; `finish_apply` |
| Results, Outcome or Error → Menu | `b` or `Esc` calls `background.finish()` and clears selection, `shred` and `confirmation` | `back_to_menu` |

**How an approval is invalidated.** devtrim never stores an approval. `approve`
builds `ApprovedPlan` from the current selection and mode, and the loop
matches it against the same state before it spawns the worker.

Any change to the selection or to `shred` therefore needs a new trip through
Confirm. `shred` changes the danger and therefore `approval_matches`. These
tests cover it:

- `tui::tests::approval_is_invalidated_when_shred_mode_changes`
- `changing_the_selection_invalidates_an_earlier_approval`
- `approval_must_match_current_plan_and_operation`

**x-stop.** `journal::begin` checks for a stop before each attempt. For uv,
`journal::admit` makes that decision before opening the cache lock. A stop lets the
attempt already admitted finish (machines 4 and 8).

---

## 3. Finding lifecycle (`src/app.rs`, `src/ops/mod.rs`, `src/safety.rs`)

**Kind: implicit.** A `Finding` carries:

- an `Action` (an enum);
- an optional exact `PathBuf`;
- the preview `FileIdentity` (`with_identity`, `report.rs`);
- for `--only-devtrim`, a pinned Trash entry time (`with_trash_entry`).

`run_op` and `run_plan` determine the lifecycle through call order.

**States:** `Scanned → Filtered → Effective → Gated → Journaled → Validated → Rechecked → Removed`.
The exits are `Refused` and `Unjournaled`.

| Transition | Guard | Where |
|---|---|---|
| Scanned | `Op::scan` captures each target's identity during its one observation | `app.rs` |
| Scanned → Filtered | `filter_protected_findings` drops built-in, config and home-ancestor targets | `app.rs`; `ops/mod.rs` |
| Filtered → Effective | `effective_actions` maps Trash to Shred under `--shred`; it never adds a target | `app.rs`; `report.rs` |
| Effective → Gated | `run_plan` checks `--expect-digest` when supplied, then `safety::gate` handles y/N or typed GB, `-y` / `--yolo` | `app.rs`; `safety.rs` |
| Gated → apply | `check_writable` (rotation happens here only); **no rescan** | `app.rs` |
| → Journaled | `journal::begin` before removal checks for a stop unless `admit` already decided | `ops/mod.rs` |
| Journaled → Validated | `validate_path_for_deletion`, the only constructor of `VerifiedTarget` | `apply_verified_finding`, `safety.rs` |
| Validated → Rechecked | `checked_removal_root(actual, expected)` through the parent `Dir` handle: the identity must equal the preview's and the device the parent's | `remove_path` (`checked_removal_root`) |
| Rechecked (Trash entry pinned) | the entry's ctime equals the pinned one | `remove_path`, `required_trash_entry` |
| Rechecked → Removed (Trash) | ancestor ACL and mode checks, the handle identity, the final identity recheck, then a **path-based** `trash_context().delete` | `remove_path` after the final `file_identity_at` check |
| Rechecked → Removed (permanent) | machine 5 | `remove_path` |
| → result | `attempt.finish_trashed`: the result is appended, then the rotation lock is dropped | `apply_verified_finding`, `journal.rs` |

The TUI follows the same sink. Its plan is `approved_plan_matches`, from
machine 2. `run_apply` calls `check_writable` and then
`Op::apply`.

---

## 4. Journal (`src/journal.rs`)

**Kind: implicit.** The state is three kinds of thing:

- **Files:** `journal.jsonl` and the rotated `.1` to `.3` (`KEEP_ROTATED`).
- **Locks:** a `journal.lock` sibling, held as a shared flock by an apply and
  as an exclusive flock by rotation and by a complete reader.
- **In-process state:** the `ApplyMonitor` stop flag and an `Admission`
  token.

`JournalAttempt { record, location, rotation_lock }` is the one typed
handle. Its existence means "attempt written, result pending".

**Per-attempt states:** `Admitted? → Locked(shared) → AttemptWritten → (mutation) → ResultWritten → Unlocked`.
A crash leaves `AttemptWritten` without a result. The reader shows that as
*interrupted*.

| Transition | Guard | Where |
|---|---|---|
| Stop check | an `Admission` is consumed by its own `begin`; otherwise `refuse_if_stopped` → `ApplyStopped`, before anything is opened | `begin`; `refuse_if_stopped`; `admit` |
| → Locked(shared) | `acquire_apply_lock` (shared flock on `journal.lock`) | `begin` |
| → AttemptWritten | `append_at`: exclusive flock on the file, a newline first if the tail lacks one, `write_all`, `sync_data` | `append_at` |
| monitor `began` | after the append | `begin` |
| → ResultWritten | `finish` / `finish_trashed` → `finish_record_at`; a failed write keeps the operation's own result (`preserve_operation_result`) | `finish_record_at` |
| → Unlocked | `rotation_lock` is dropped with the `JournalAttempt`, **after** the result | `JournalAttempt` |
| Rotate | only from `check_writable`, when the journal is over 10 MiB (`MAX_JOURNAL_BYTES`): non-blocking exclusive lock (skipped with a warning while any apply holds it shared), recheck, then shift `2→3`, `1→2`, `journal→1` | `check_writable`; `rotate_if_needed`; `try_acquire_rotation_lock` |
| Complete read | exclusive history lock (retried `HISTORY_LOCK_RACE_RETRIES` = 3), current file plus 3 generations, a 64 KiB per-record ceiling, a 42,205,188-byte snapshot ceiling, refusing anything malformed | `acquire_history_lock`; `read_complete_history`; `read_history_snapshot` |
| Leaf open | `open_regular_at`: no-follow, regular file, owned by the current user, single link | `open_regular_at` |

**Invariants**, model-checked in `formal/JournalWAL.tla`:

- write-ahead: every mutation has an attempt;
- an attempt/result pair never spans two generations;
- a complete reader never sees a live attempt as an orphan.

The stop protocol is model-checked separately by the Rust bounded model
`journal::tests::stop_model`, with planted cases `journal-stop/*`.

---

## 5. Permanent-deletion quarantine and restore (`src/ops/mod.rs`)

**Kind: explicit (`QuarantineCleanup`).** Inside `remove_path`,
directory removal is governed by `enum QuarantineCleanup`:

- `Preparing { repaired: Vec<(cap_std::fs::Dir, PathBuf, rustix::fs::Mode)> }` — holds every folder whose owner permissions were repaired so a pre-removal abort can restore both modes and the original name;
- `Removing` — entered irreversibly on the first physical deletion, dropping `repaired` and making post-deletion restoration unrepresentable.

`QUARANTINE_ATTEMPT` feeds `next_quarantine_name`.

**States:** `AtLeaf → AtQuarantine(Preparing) → Removing → Removed`.
The exits are `RestoredAtLeaf` (refused while `Preparing`) and
`StrandedAtQuarantine` (restore impossible; the error names the path).

| Transition | Guard | Where |
|---|---|---|
| AtLeaf → AtQuarantine | `rename_no_replace` (`renameat_with` plus `NOREPLACE`) to a fresh random name in the same `Dir`; it refuses an occupied name atomically | `remove_path`, `rename_no_replace` |
| verify | `verify_quarantined_target`: the quarantined object has the expected identity and is not a link; on a mismatch, restore | `verify_quarantined_target` |
| dir: open by handle (`Preparing`) | `open_dir(quarantine)`, handle identity == expected, `preflight_tree` (device, Git markers, writability); repairs recorded via `record_repair` | `remove_path`, `QuarantineCleanup::record_repair`; `preflight_tree` |
| `Preparing → Removing` | the first actual `remove_file` or `remove_open_dir` calls `mark_removal_started`, dropping `repaired` | `QuarantineCleanup::mark_removal_started` |
| error, `Preparing` → RestoredAtLeaf | `finish_or_restore` consumes `self`, puts back repaired modes in reverse, then `restore_quarantined_target` (`NotFound` check then `rename_no_replace`) | `QuarantineCleanup::finish_or_restore` |
| error, `Removing` | `finish_or_restore` returns the error directly; the tree stays partly removed under its quarantine name | `QuarantineCleanup::finish_or_restore` |
| restore refused (leaf occupied or rename failed) → StrandedAtQuarantine | both names are kept and the error names the quarantine path | `restore_quarantined_target` |
| file → Removed | `dir.remove_file(quarantine_name)`: an unlink **by name** after verification | `remove_path` |

**Invariants**, model-checked in `formal/Quarantine.tla`:

- only the approved object is deleted;
- no other object at the leaf or quarantine name is ever clobbered;
- no object vanishes except by approved deletion.

**Limit (`_LimitKnowsQuarantine`).** A same-user process that learns the
random name between verification and `remove_file` can swap the file.
Directories are not exposed to this, because they are removed through the
verified handle.

---

## 6. `trash-empty --only-devtrim` matching (`src/ops/mod.rs`, `src/journal.rs`)

**Kind: implicit.** Ownership is the join of two records, with no named state:

- the journal's `trash` records with `status == ok`, carrying `TrashedIdentity`
  (dev, ino, birth time; `journal.rs`) and `EntryChanged` (the entry's
  ctime just after the move);
- each Trash child's single `symlink_metadata` observation.

**States of a Trash entry:** `Foreign`, `MovedByDevtrim(ctime = c)`,
`PinnedInFinding(c)`, `Rechecked`, `Purged`. A `Restored` or `ReTrashed` entry
has a new ctime `c'`.

| Transition | Guard | Where |
|---|---|---|
| Devtrim moves an item (sink) | identity read from the approved observation (`apply_verified_finding`); a descriptor is held across the move and its ctime is journaled only on success | `remove_path`, `trash_entry_changed`, `finish_trashed` |
| History read | `read_complete_history`; any malformed, oversized or unreadable input refuses everything | `trash_findings_moved_by_devtrim` |
| Match | `(identity, ctime)` of the entry ∈ the set of ok `trash` records | `trash_findings_moved_by_devtrim` |
| Pin | the finding carries the identity and, with `pin_entry`, the entry ctime | `trash_findings_where` |
| Apply gate | `--only-devtrim --apply` is refused since 0.17.1 (preview only) | `app.rs` |
| Recheck at apply (only for a finding that carries a pin) | `require_trash_entry`: ctime still equals the pin. The plain `trash-empty` and the TUI (`tui.rs`) list with `pin_entry = false`, and the pinned list cannot be applied, so today only tests reach this recheck. It is defence in depth for the day `--only-devtrim --apply` returns. | `apply_trashed_finding`; `remove_path`; `safety.rs` |
| → Purged | permanent sink (machine 5), continuing past refusals | `purge_trash` |

**Model invariant.** In `formal/TrashOwnership.tla`, a hypothetical purge of
pinned entries removes only entries whose current incarnation devtrim moved.
Plain `trash-empty` does not filter by ownership.

**Limits.** There are two windows. The model checks one of them.

- **Recheck to quarantine (`_LimitApplyWindow`).** A restore-and-retrash
  between the apply-time ctime recheck and the quarantine rename is not
  caught. The rename resets ctime, so nothing can be compared after it.
- **Move to capture (not modelled).** The model's `DevtrimTrash` writes the
  move and its ctime in one step. In the code, the ctime is read just after
  the move. A rename in that gap would be recorded as devtrim's own.
  `app.rs` names this gap as the reason `--only-devtrim` is
  preview-only (CORE-TRASH-PROVENANCE-2).

---

## 7. Local Docker `buildx` pinning (`src/ops/docker.rs`, `src/ops/mod.rs`)

**Kind: implicit (`PrivateDockerConfigGuard` + `CommandAuthority::DockerBuildxPrune`).**
Each buildx prune finding captures a structural node fingerprint during scan,
re-verifies the live builder against that fingerprint at apply time, writes a
per-attempt `0700` `O_CREAT|O_EXCL` config tree isolated from ambient
`contexts/` and `buildx/` state, runs `docker buildx prune`, and cleans up the
pin directory on drop.

**States of one prune attempt:** `Idle → Scanned → Verified → Pinned → Pruned → Done`
(or `Refused` at `Verified`).

| Transition | Guard | Where |
|---|---|---|
| Idle → Scanned | `is_local_buildx_node` requires `status == "running"`, worker ID, and `is_local_docker_host` (`unix://` socket, no `.`/`..`); `builder_node_fingerprint` records resolved `(name, endpoint, ids)` | `docker.rs` |
| Scanned → Verified | `verify_local_buildx_builder` re-queries `buildx ls`, checks local `docker-container` eligibility, and asserts `current_nodes == expected_nodes` | `docker.rs` |
| Verified → Pinned | `write_pinned_buildx_config` validates local node endpoints again; `allocate_private_docker_config` creates an exclusive `0700` `attempt-<pid>-<seq>` dir (`mkdirat` `O_EXCL`) and `0600` `O_CREAT\|O_EXCL` JSON files | `docker.rs`; `ops/mod.rs` |
| Pinned → Pruned | `run_command_authority` executes `docker buildx prune` with `DOCKER_CONFIG` and `BUILDX_CONFIG` pointing at the private pin dir and `DOCKER_CONTEXT` / `BUILDX_BUILDER` removed | `ops/mod.rs` |
| Pruned → Done | `PrivateDockerConfigGuard::drop` removes the per-attempt dir via `cleanup_private_docker_config` (`validate_path_for_deletion` + `remove_path`) | `docker.rs`; `ops/mod.rs` |

**Invariants**, model-checked in `formal/BuildxPin.tla`:

- remote endpoints are never pruned (`NoRemotePrune`);
- concurrent attempts never collide on or overwrite a pin directory (`NoCrossAttemptCollision`);
- every prune runs only against backing nodes verified live at apply time (`NoUnverifiedNodePrune`).

**Known limit**, exhibited as a counterexample:

- **Same-selector container swap (`_LimitSameSelectorReplacement`).** The
  private buildx config (`write_pinned_buildx_config`) pins the node name
  and local socket. It cannot bind a container ID. A same-user replacement that swaps the
  backing container under the same name and local socket between
  `verify_local_buildx_builder` and `docker buildx prune` falls outside the
  runtime pin.

---

## 8. `uv` cache lock and stop admission (`src/ops/caches.rs`, `src/safety.rs`, `src/journal.rs`)

**Kind: implicit (`Admission` + `UvCacheLock`).** Because taking `uv`'s cache
lock creates `<cache>/.lock` before `journal::begin`, `journal::admit` decides
stop refusal first, `lock_uv_cache` acquires a non-blocking exclusive `flock`
blocking concurrent `uv` shared-`flock` holders, `journal::begin` consumes the
admission token (releasing the lock without moving if opening or appending the
journal fails), the Trash sink moves the cache, `attempt.finish_trashed` writes
the result, and dropping `UvCacheLock` runs `FlockGuard::drop` to unlock explicitly.

**States of one `uv` cache attempt:** `Idle → Admitted → Locked → Begun → Moving → Moved → Resulted → Done`
(or `Refused` at `Admitted`, `Locked`, or `Begun`).

| Transition | Guard | Where |
|---|---|---|
| Idle → Admitted | `journal::admit` checks `refuse_if_stopped` before touching `.lock` and sets `ApplyMonitor.admitted = true` inside `Admission` | `caches.rs`; `journal.rs` |
| Admitted → Locked | `lock_uv_cache` resolves symlink-free root, opens `.lock` with `O_CREAT\|O_NOFOLLOW`, and takes `NonBlockingLockExclusive` (`WOULDBLOCK` refuses and drops `Admission`) | `caches.rs`; `safety.rs` |
| Locked → Begun | `journal::begin` swaps `admitted` to `false`; if not admitted and stopped, or if opening/appending the journal fails, refuses and drops `UvCacheLock`; otherwise writes and syncs the attempt record | `ops/mod.rs`; `journal.rs` |
| Begun → Moving → Moved | `apply_uv_cache_finding` grants `uv` marker on proof of `UvCacheLock` and `remove_path` moves `.cache/uv` to Trash while exclusive `flock` is held | `caches.rs`; `ops/mod.rs` |
| Moved → Resulted → Done | `finish_trashed` records the outcome; `FlockGuard::drop` explicitly unlocks `flock` | `ops/mod.rs`; `safety.rs` |

**Invariants**, model-checked in `formal/UvLockStop.tla`:

- `.cache/uv` is never moved while a `uv` process holds its shared `flock` (`NoMoveWhileUvRunning`);
- after a stop request (`x`), `.lock` is never created or opened without an active admission obtained before stop (`NoLockWithoutAdmissionAfterStop`);
- a move in flight never overlaps with a running `uv` process (`NoConcurrentMoveAndUv`).

---

## 9. Cryptographic plan-digest & approval binding (`src/report.rs`, `src/app.rs`, `src/mcp.rs`, `desktop/src/model.rs`)

**Kind: explicit (`ConfirmPhase` + `plan_digest` + `--expect-digest`).** Both
the native `devtrim mcp` server and the `devtrim-desktop` GUI bind every apply
to a cryptographic SHA-256 `plan_digest` over the operation and each actionable
finding’s label, project, raw target bytes, preview identity `(dev, ino,
gen)`, action, danger and size (`report::plan_digest`).
In `devtrim-desktop`, `ConfirmPhase` (`Closed | Reviewing | Applying |
Finished`) additionally carries a monotonic `selection_epoch`; toggling any
finding, changing `--shred`, or rescanning increments `selection_epoch` and
closes any open confirmation review.

**States:** `Idle → Previewed → Reviewing → Applied` (or `Refused` on digest
drift, missing user approval, `danger >= 9` or a permanent action unattended, or selection-epoch
mismatch).

| Transition | Guard | Where |
|---|---|---|
| Idle → Previewed | Fresh read-only preview computes `plan_digest` and `plan_danger` | `report::plan_digest`; `mcp.rs`; `desktop/src/model.rs` |
| Previewed → Reviewing (Desktop) | `ConfirmPhase::Reviewing` snapshots `plan_digest`, `danger`, `shred`, `requires_typed_gb`, and `selection_epoch` | `desktop/src/model.rs` `open_confirm_category`, `open_confirm_free` |
| Reviewing → Closed (Desktop) | Any selection toggle, shred toggle, or rescan calls `invalidate_confirmation()`, incrementing `selection_epoch` and closing review | `desktop/src/model.rs` `invalidate_confirmation` |
| Reviewing → Applying (Desktop) | `can_confirm(selection_epoch)` requires matching epoch and exact typed GB when `danger >= 9` (effective shred raises danger to at least 9). The worker must accept the request to run `devtrim <op> --apply --expect-digest <sha256>` | `desktop/src/model.rs` `dispatch_confirmed_apply`; `app.rs` `run_plan` |
| Previewed → Applied (MCP) | Requires server launched with `--allow-apply`, `dry_run == false`, `approved_by_user == true`, `danger <= 8`, every actionable action a Trash move (`trash_only`: no `Shred`, no typed `Command`), `expected_digest == fresh_digest` (hashing full `CommandAuthority` including Buildx node identities), freshly reloaded config, and zero scan errors | `mcp.rs` `tool_apply` |

**Invariants**, model-checked in `formal/PlanApplyBinding.tla`:

- Unattended MCP apply never executes when `plan_danger >= 9` or the plan holds anything but Trash moves (`NoHighDangerUnattended`; the model's Trash mode is `mode = 0`, and the code also refuses a typed command, which the model does not represent);
- Apply executes only when the supplied cryptographic `plan_digest` matches the fresh preview (`NoDriftedApply`);
- An apply confirmed under an earlier selection epoch never runs after selection or mode drift (`NoStaleSelectionApply`).

---

## 10. Multi-category routed cleanup (`src/ops/mod.rs`, `src/app.rs`, `src/free.rs`, `src/mcp.rs`)

**Kind: explicit (`CleanAllPlan`, `FreePlan`, `ops::apply_routed`).** Both
unified `devtrim clean` (`devtrim clean all`) and goal-based `devtrim free
<SIZE>` share one preview/digest/gate/apply driver (`app::run_plan`) and
one category router (`ops::apply_routed`). Multi-category plans never create
deletion authority of their own: every actionable item is routed back to its
owning category's `Op::apply` for independent reassertion, liveness probing,
locking, and write-ahead journaling. Report-only `leftovers` and unknown
categories are refused at both preview and routing time.

**States:** `Init → Previewed → Applied` (with optional `Drift`, `ToolStarts`,
`ToolStops` interleavings between preview and apply).

**Invariants**, model-checked in `formal/CompositeClean.tla`:

- Report-only `leftovers` is never applied (`NoLeftoversApplied`; `_MutantLeftovers` fails);
- Digest-bound applies refuse any drift since preview (`NoDriftedApply`; `_MutantDigest` fails);
- Unattended MCP applies never execute permanent commands (`NoPermanentViaMcp`; `_MutantMcpCommand` fails);
- Owning category liveness is reasserted before mutation (`NoUnownedOrLiveApply`; `_MutantLiveness` fails).

---

## 11. Desktop Disk Explorer (`desktop/src/model.rs`, `main.rs`, `views.rs`)

The selected directory belongs to `Explorer`. Only `ExplorerPhase::Ready`
owns a listing, including its unread count. The worker carries the original
directory with its reply. At launch the Explorer is dormant, so it no
longer queues an unrequested walk of the user's home directory.

| Event | Guard | Transition |
|---|---|---|
| Poll | Explorer visible, worker available, Dormant | `take_request` enters Loading and queues one listing. A failed send enters Failed. |
| Enter folder | Ready, selected row is a directory | `navigate` drops the listing and enters Dormant at the child path. |
| Up | Selected directory has a parent | `navigate` selects the parent. While Loading, keep the one outstanding request. Otherwise enter Dormant. |
| Retry | Failed | Enter Dormant at the same path. |
| Reply | Loading, reply path differs from selected path | `finish` discards the result and enters Dormant. Only the latest selection is eligible for another request. |
| Reply | Loading, same path | Enter Ready on success or Failed on error. |
| Switch tabs | Any phase | Keep the selection and pending work. A hidden tab cannot start a request. |

For example, navigate from a populated folder to an unreadable one. The old
view kept the previous rows under the new path on failure. The new view drops
the rows when navigation begins and shows an error with Retry on failure.

`formal/Explorer.tla` uses a root, a home directory, and a child. Its controls
reach the child and recover after a stale reply. The model assumes one
reply per accepted request. It checks path selection. Filesystem identity
changes at the same path, task cancellation and worker liveness are outside it.

## 12. Growth snapshot publication (`src/growth.rs`)

**Kind: explicit.** `build_report` records only on request and after successful
probes. `append_snapshot` holds the exclusive `snapshots.lock` guard, and
`stage_snapshots` returns a `SyncedSnapshots` only after `sync_all`. That value
alone can be published, so publishing an unsynced file does not compile.

| Transition | Operation |
|---|---|
| Idle → Written | `append_snapshot` locks, rereads the latest history, appends a sample and keeps the newest `MAX_SAMPLES`; `stage_snapshots` opens the one staging file, refuses it unless its mode is 600 with no ACL grants, empties it and writes them. |
| Written → Synced | `sync_all` succeeds and `stage_snapshots` returns `SyncedSnapshots`. |
| Synced → Published | `publish` calls `renameat` to replace the visible file, then the lock guard drops. |
| Written or Synced → Failed | An error before publication leaves the previous visible file in place, and at most the one staging file, which the next attempt reuses. |

`formal/GrowthSnapshot.tla` starts empty with three single-append writers
and a retention limit of two so the third successful append exercises
eviction. The production limit is 720. Without writer exclusion, two writers
can both read an empty file and the second rename loses the first sample.
The model assumes atomic rename and gives each writer its own staged value; the
lock is what lets the code share one staging file. It omits directory
durability after power loss, and corrupt input.

## 13. Tracked-file index & HEAD gate (`src/ops/project.rs`)

**Kind: explicit.** `TrackedIndex::list` runs `git ls-files -z` and
`git ls-tree -r -z --name-only --full-tree HEAD` side by side and records the
second in `HeadTreeState`: `Committed` or `Unborn`. Both listings are always
combined, so an empty, missing, or partially repopulated index never hides a
folder committed in `HEAD`. A failed `ls-tree` is accepted as `Unborn` only when
`unborn_branch` confirms no commits and no references via a full `for-each-ref`
listing (never `--count=1`, requiring empty stdout). The one-process
`ls-files --with-tree=HEAD` gives the same list, but Git may then store trees in
a repository with a sparse index, which a preview must never do.

| Transition | Guard | Where |
|---|---|---|
| Query → `Committed` | both listings succeed | `TrackedIndex::list` |
| Query → `Unborn` | `ls-tree` fails and `unborn_branch` holds | `TrackedIndex::list`; `unborn_branch` |
| Query → Refused | `ls-files` fails, or `ls-tree` fails and `unborn_branch` does not hold | `TrackedIndex::list` |
| Listed → `Keep` / `Offer` | whether a tracked path's ancestor is the folder, by device and inode | `tracked_ancestors_at_depth`; `TrackedIndex::resolve` |

`formal/TrackedIndexGate.tla` models intact, empty, partially repopulated,
staged-removal, and target-tracking index states alongside unreadable trees and
non-commit refs (`BlobRefFirst`). Three mutants (`_MutantIndexOnly`,
`_MutantEmptyIndexFallbackOnly`, `_MutantUnbornCountOne`) fail their guarded
invariants (`NoCommittedFolderOffered` / `NoRefusedTreeTreatedAsUnborn`), and
`_ReachOffer` proves `Offer` remains reachable.

## 14. Dashboard list (`src/dashboard/app.js`)

**Kind: explicit `viewState`** (`current`, `described`, `limit`, `results`, `searchFrame`, `searchSeq`;
query text, sort selector, and the "Show more entries" button `disabled` state still live in the DOM).
The page is one thread, but a search of a large map runs in 40 ms slices, so any other event can run
between two of them.

| Event | Guard | Transition |
|---|---|---|
| Type | — | Every search under way becomes stale, the page count returns to one, the button is disabled and a frame is requested. |
| Frame | requested | `renderList`: an empty query lists at once; a typed one starts a search. |
| Slice ends | its number is the latest | Continue, or show the rows and enable the button. |
| Slice ends | a later search began | Stop and change nothing. |
| Open folder | the item is a directory | Clear the query, cancel the frame, list the folder and describe it. |
| Pick file | the item is not a directory | Describe it. The list stays. |
| Show more | the button is enabled | Append the next page of the same rows. |
| Sort, switch language | — | `renderList` with the same folder, query and page count. The description stays. |

`formal/DashboardList.tla` checks that rows match the folder, query and page
count whenever the button is enabled, that the list never waits for nothing, and
that switching language keeps the described item. The page failed the last one
until 0.26.0: pick a file, switch language, and the panel described the folder
again (`_MutantLanguageResetsDetail`). `_MutantStaleSearch` and
`_MutantMoreWhileTyping` remove the other two guards, and `_ReachDropped` shows
that a stale search is dropped before a later one is shown. Sizes, sorting order
and drawing are outside the model.

## 15. Process liveness gather (`src/liveness.rs`)

Models `gather` and `judged` with two processes: pid 1 may `exec` into a build
tool under the same process id (`D-33`, `D-42`), and pid 2 may fail to report
its command line past `HESITATION` (`D-43`, `D-47`). `passSnapVer` records pid
1's state at the start of the final pass so `ConsistentSnapshot` reflects the
exact snapshot point `gather` guarantees. `_MutantDropVersion` fails
`ConsistentSnapshot`; `_MutantSilentSafe` fails `FailClosedGradleSilent`;
`_ReachConverge` confirms termination is reachable.

## 16. Superproject `DISK_SPACE_KEEP` (`src/ops/project.rs`)

Models `keep_marker` and `refuse_kept` for a submodule below an optional paused
superproject (`D-30`, `D-44`). `_MutantDropRecheck` and
`_MutantIgnoreSubmodule` violate `RecordedSubmoduleSpared`;
`_ReachDeleteUnpaused` proves removal remains reachable.
`_LimitIndexChangeRace` records the documented limit where an existing
superproject's `.git/index` adds the submodule between `records_submodule` and
removal.

## 17. MCP framing & apply gate (`src/mcp.rs`)

Models `MAX_MCP_MESSAGE_BYTES` rejection (separating `reading`, `accepted`, and `rejected` frame states so `CallApply` cannot fire after an oversize rejection) and `apply` authorization (`--allow-apply` and fresh `plan_digest` invariants; `dangerOk` and `trashOnly` are modelled as preconditions on `CallApply`).
`_MutantAllowUnflaggedApply`, `_MutantSkipDigest`, and `_MutantNoByteCap` each
violate their invariant; `_ReachApplySuccess` proves apply remains reachable.

## 18. Desktop worker delivery

`ensure_live_started` moves `WorkerState` from Starting to Running. Fixture
never starts a worker. A disconnected response channel transitions to Stopped.
The shortcut and manual selection both use the confirmation in §9.

| Event | What the user sees |
|---|---|
| Worker rejects the send | Finished. The command did not start. |
| Worker accepts the send | Applying. Quit is held until the outcome is reported or the channel closes. |
| Reply delivered, including a queued reply before disconnect | Finished with the actual result. |
| Disconnect during review | Review closes. |
| Disconnect after acceptance without a reply | Finished with an unknown outcome. Check history and Trash. |

`dispatch_confirmed_apply` consumes a review exactly once. `drain_worker`
distinguishes empty from disconnected. The model covers one request and a
single reply. A connected worker that never returns remains outside the bound.

Counterexample paths for intentionally broken variants, reconstructed
from the transitions and the invariant name and depth reported by everystate:

| Failed invariant | Steps from the initial review | Depth including the initial state |
|---|---|---|
| OnlyAdmitted | Disconnect → Dispatch | 3 |
| LossReleasesQuit | Dispatch → Disconnect → Poll | 4 |
| KeepResult | Dispatch → Complete → Disconnect → Poll | 5 |
| OneAttempt | Dispatch → Disconnect → Poll → Dispatch | 5 |

`GrowthDetails` is a separate read-only state. A current overview and
visible Growth page allow Dormant → Loading on admission. A matching result
moves Loading → Ready. Another scan or worker loss returns it to Dormant.
Responses carrying a previous scan number are ignored.

## 19. Blood aggregate TUI scan

The aggregate scan in `blood/tui.blood` allows one request at a time.
The worker sends a `Progress` message per category, including the two
categories sharing one project walk. A single `Complete` carries findings
and errors. The channel has space for both the ten tallies and this reply.

| Model state | Event and guard | Next state and effect |
| --- | --- | --- |
| Ready | Start while idle | Watching, reset tallies |
| Watching | Progress | Watching, count the category |
| Watching | Back | Draining, preserve the previous report |
| Watching | Complete | Ready, publish and latch any error for the exit code |
| Draining | Progress | Draining, ignore the tally |
| Draining | Complete | Ready, discard the report |

`BloodTuiScan.tla` bounds the session at two scans. A FIFO counter
represents sent and received messages. The controls exercise a full queue,
a rescan and an abandoned scan. Mutations shorten the queue, reuse counts,
release the worker early, publish a tally, accept an abandoned reply or
hide a failure. The model assumes one producer in registry-sized batches.
It does not establish filesystem accuracy, OS signal handling or eventual
completion of a blocking call. The PTY checks cover the real renderer,
resize recovery and repeat scans in English and Portuguese.

Category results have a separate display mode. With eligible items marked,
`s` changes the displayed risk to permanent and a second `s` restores
Trash. Agent data cannot enter permanent mode. While it is active,
`tui_begin_review` clears the review and refuses to build a plan. The
paired terminal fixture in `scripts/tests/blood-features.py` exercises
both directions. The aggregate scan model does not cover this toggle.

## 20. Blood guarded Trash request

One directory goes through the paired Desktop CLI in `blood-desktop/approval.blood`,
`blood/desktop.blood`, `blood/apply.blood` and the journal writer. A complete plan, matching digest,
eligibility and confirmation are one admission decision. The model allows
one later manual request after a restart with the same retained journal.

| Event | Durable journal | Desktop outcome |
| --- | --- | --- |
| Sibling identity or version check fails | Unchanged | Not started, zero apply calls |
| CLI rejects a request before starting and returns an exact unapplied report | Unchanged | Refused, allow another review |
| Attempt saved, then recheck fails or the native boundary refuses | Error if the result is durable | Unknown to Desktop, no replay |
| Move returns a verified receipt and the result is saved | Success | Success only after a verified reply |
| Reply is lost after the result is saved | Success | Unknown, check history |
| Receipt is lost or the result cannot be saved | Pending | Unknown, the journal blocks a new attempt after restart |

The base configuration of `BloodGuardedMove.tla` reaches 32 distinct states.
Each of nine mutations fails its corresponding invariant. Nine reachability
controls include a mismatched selection, a failed pairing and the path from
review to a lost receipt and a blocked later request. Permanent removal and
installer moves fall outside this model. The model takes the native receipt and the result of each check as
inputs. It cannot establish filesystem identity, crash durability, concurrent
writer behavior or the correctness of Foundation.

## 21. Blood uv cache lock

The model covers one Trash attempt against one cache and one possible
competing lock holder. The journal and path checks in `blood/apply.blood`
precede the native lock in `blood/trash_move.c`. A normal preview creates
no lock file. The base configuration reached 34 distinct states.

| Starting point | Observation | Next step |
| --- | --- | --- |
| Admission | Journal or target check refused | Stop before creating a file |
| Open | The lock file is missing | Create it exclusively in the pinned directory |
| Acquire | A shared holder is present | Record a refusal and stop the batch |
| Inspect | The lock changed or the marker is unsafe | Refuse before dispatch |
| Dispatch | Valid snapshot and exclusive lock | Move once and inspect the receipt while still locked |
| Receipt | Missing, wrong destination or different lock identity | Leave the attempt pending and report an unknown outcome |
| Receipt | Destination and lock both match | Release the lock and finish the result record |

Five deliberate faults violate five separate invariants. Creating the
lock on denied admission leaves a side effect. Ignoring contention enters
inspection with a busy lock. Skipping inspection dispatches with invalid
evidence. Unlocking after dispatch leaves receipt processing unprotected.
Trusting a mismatched receipt reports false success. Three positive
controls reach success with a new lock, refusal with a competing reader
and an unknown outcome when the lock changes after dispatch.

The model treats identity comparisons and the lock as inputs. It omits
kernel scheduling, permanent removal and failure to persist the result.
The native harness exercises the lock against a second file descriptor
on a temporary APFS volume or directory.

## 22. Blood command execution

The model selects zero, one or two ordered items from a two-item plan.
It distinguishes images, builder cache, an unavailable device and a
filesystem move. Only the CLI may authorize a command. A stale digest,
declined prompt, invalid later item or request from another surface
must stop the batch before dispatch. After recording each attempt the
CLI checks the exact approved target again. An error stops the batch.
A missing reply leaves the attempt pending and blocks a later invocation.

The base model reached 459 states. Eight deliberate faults were detected,
including substituting a target, skipping the journal or fresh check,
continuing after failure, trusting a lost reply and replaying the action.
Six additional configurations establish that representative outcomes
are reachable. The model bounds restart to one further request. It cannot
exclude a change between the last check and an external command, or prove
physical persistence of a journal write.

## 23. Blood history and standalone releases

One approved Trash target enters the model. A cooperating installer must
yield a shared lock before a standalone release can enter the journal.
History can proceed without that lock. Both targets need a durable attempt,
a fresh check in Blood and an independent native check. The descriptor
stays open through the receipt. A failed check before dispatch records
a refusal. A missing receipt or changed eligibility after a move leaves the
attempt pending for inspection.

The base run reached 37 states. Five controls reached both kinds of success,
a busy installer, a changed selection and a late writer. Seven deliberate
faults violated an invariant each. The late-writer trace starts with an
eligible session day. The attempt syncs, both checks pass and the directory
moves. A transcript changes while its parent keeps the same inode. A
mutant that accepts identity alone records success. The native fixture
reproduced this on `155914b`. The corrected writer checks retention again
at the destination and stops the next attempt.

This models observations at specific checks. It cannot prevent an open
writer from resuming, make the directory-lock fallback atomic, detect
backdated writes or prove what happens after the last observation.

## 24. Blood Buildx

The model starts with a journaled CLI attempt on a fixed local socket.
The reviewed builder has one worker and at most one alias. Each observation
has the same byte estimate. The first listing must still select the reviewed
name. A second listing after the storage query must confirm the exact name
and worker ID. Prune requires a fresh configuration with that builder alone.

The base configuration reached 78 states. Six controls reached a stable
dispatch, an alias winner and four refusal paths. Six mutants violated the
intended invariants. In one trace the worker changes while the storage
query runs. A version that trusts the earlier listing sends the command
to the replacement. The recorder reproduces that change without a daemon.
The model ends at dispatch. It does not cover file parsing, plugin behavior
or a worker changing after the last observation. The command model covers
the pending journal and restart.

## Coverage boundaries

The finding, Trash matching, Buildx, uv and snapshot protocols still depend
on operation order or external resources. The models omit the real MCP byte-framing loop
(line or length header → body → dispatch → reply, and pre-allocation bounds), the other Desktop
data panels (request → result or error) and actual kernel timing. Review the
Rust mapping whenever a protocol changes.

## Running the models

Run the check with:

```
python3 -B scripts/formal/check.py <path-to-everystate-npm-package>
```

Use the extracted `everystate@0.4.13` npm package. The package directory can
also come from `EVERYSTATE_PKG`.

**What the script checks.** It verifies the SHA-256 hashes of the WASM engine and
both JavaScript loaders under `<pkg>/wasm/`. It runs up to four isolated
`node <pkg>/wasm/cli.mjs` processes at once, reports in file order, and
requires the result each configuration's first line declares.

- `\* expect: ok` needs exit 0 and status ok;
- `\* expect: <Invariant>` needs exit 12, naming that invariant.

**Variants.** Each variant name ends in one of these suffixes:

- `_Mutant*` puts a code mutation in a model; it must fail.
- `_Limit*` is a documented limit; it must fail.
- `_Reach*` is a positive control: its invariant claims an action never
  happens, so it must fail. This shows that the action is reachable and the
  pass is not vacuous.

The script starts from the `.tla` files and rejects an empty suite, missing
base configurations, orphan configurations, missing mutants or missing reach
controls. Only a base configuration can expect success.

**Local verification.** On 2026-12-30, all 175 configurations across 23 models
gave the declared outcomes under pinned `everystate@0.4.13`. The checker is optional and runs separately from CI and release gates. Handwritten
models can drift from the implementation.

### Film timelines

The repository's TypeScript renders two videos. `scripts/formal/timeline.cjs`
loads the actual compositions with esbuild and React, extracts their scene
intervals and writes temporary TLA-ts models. From frame zero each transition
advances one frame. The demo requires exactly one scene per frame. The older
film allows overlapping transitions and requires at least one scene.

With TLA-ts 0.0.36 and Remotion 4.0.552, those predicates hold for all 1,440
and 645 frame positions respectively. Moving the second demo scene from
150 to 151 leaves frame 150 uncovered. Moving it to 149 overlaps at frame
149. Both deliberate changes produced exit 12. No production timeline failed.
This checks scene scheduling only. It cannot prove pixel output, audio,
arbitrary React effects or the absence of other TypeScript bugs.

To repeat the run, use the pinned install and invocation in the first three
lines of `scripts/formal/timeline.cjs`. The model directory is temporary.

#### Confirmation inside a scene

The schedule check only counts mounted scenes. A separate TLA-ts 0.0.36
investigation examined the transition **within** `Confirm.tsx`. For each
global frame from 900 through 1109, the probe called the bundled React
component at local frame `frame - 900`. It recorded whether the cover was
opaque (`opacity === 1`), the dialog was visible (`opacity > 0`) and the
key legend was visible (`opacity > 0`). The model starts with all three
flags false and advances one frame at a time. TLA-ts `--trace` accepted
all 210 recorded states on each revision.

The rule is `!dialog || masked`. The original transition at `23a7290`
failed at state 66 (exit 12). The shortest trace begins at frame 900.

| Frame | Event | Cover opacity | Dialog opacity before | Dialog opacity after |
|---:|---|---:|---:|---:|
| 960 | Press `a` | 0 | 0 | 0 |
| 964 | Old dialog animation starts | 0.9718 | 0 | 0 |
| 965 | First violation | 0.9905 | 0.3808 | 0 |
| 966 | Overlap continues | 0.9977 | 0.6279 | 0 |
| 967 | Last overlap | 0.9998 | 0.7759 | 0 |
| 968 | Cover complete | 1 | 0.8642 | 0 |
| 969 | First visible dialog after the fix | 1 | 0.9180 | 0.4944 |
| 978 | Entrance complete | 1 | 1 | 1 |
| 1050 | Press `y` | 1 | 1 | 1 |

At `3353d43` the cover uses the first eight frames of the 18-frame
entrance. The dialog uses the remaining ten. Clamping keeps the dialog
at zero until the cover reaches one. The search visited all 210 states
with no violation. The key legend always had a visible dialog, and both
were visible over a fully covered preview at frame 1050. These predicates
describe the React styles. They do not measure what a viewer can perceive
after video compression.
