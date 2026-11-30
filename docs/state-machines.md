# State machines

This page maps the six state machines devtrim's safety rests on. For each it
lists the states, the transitions, the guard on each transition and where the
transition happens in the code. It also says whether the machine is
**explicit** (an `enum` whose variants are the states) or **implicit** (the
state is spread over booleans, counters, `Option`s, files or the order of
statements).

The models in `formal/` check the consequential ones. You run them with
`python3 -B scripts/formal/check.py <everystate-package>`; "Running the
models" at the end of this page explains how. `docs/invariants.md` lists every
invariant and how each is proven.

Line numbers refer to the tree on branch `feat/0.19-formal` (base `06ddf0f`).

| Machine | Kind | Model |
|---|---|---|
| 1. Process registry | implicit | `formal/ProcessRegistry.tla` |
| 2. TUI screen and worker | explicit `Screen` plus implicit fields | `formal/PreviewApply.tla` (approval part) |
| 3. Finding lifecycle | implicit | `formal/PreviewApply.tla` |
| 4. Journal | implicit (files plus flocks) | `formal/JournalWAL.tla`; stop protocol: `journal::tests::stop_model` |
| 5. Permanent-deletion quarantine | implicit control flow | `formal/Quarantine.tla` |
| 6. `trash-empty --only-devtrim` matching | implicit | `formal/TrashOwnership.tla` |

---

## 1. Process registry (`src/process.rs`)

**Kind: implicit.** The state lives in one `Mutex<Registry>`: `LIVE` at 279,
with the struct at 272. It holds three fields:

- `groups: BTreeSet<i32>`, the process groups that are registered;
- `spawning: usize`, the number of spawns in flight;
- `interrupted: bool`.

There is also a `Condvar`, `SPAWNED` (286). For each command, the lifecycle
is the sequence of these fields' values. There is no `enum`.

**States of one command:** `Idle → Counted → Forked → Registered → Reaped`.
The exits are `Refused` and `Killed`.

**State of the process:** `Running → Interrupted → Exited`.

| Transition | Guard | Where |
|---|---|---|
| Idle → Counted (`spawning += 1`) | `!interrupted`, under the lock; otherwise `Refused` with `Interrupted` | `spawn_registered` 311-320 |
| Counted → Forked | `Command::spawn` runs with the lock released, so spawns run in parallel | 321 |
| Forked → Registered (`groups.insert`, `spawning -= 1`, `notify_all`) | re-takes the lock; the decrement and notify happen on success and on error alike | 322-338 |
| Registered → Reaped (`groups.remove`) | `try_wait` reaps, and the group is unregistered in the same critical section | `poll_exit` 344-353 |
| Registered → Killed (timeout) | the group is killed **before** the leader is reaped, so the id cannot be reused | `kill_and_reap` 441 |
| Running → Interrupted (`interrupted = true`) | the first stop signal | `kill_and_exit` 421-423 |
| Interrupted: wait | `wait_timeout_while(spawning > 0, SPAWN_GRACE = 2 s)` | 424-427 (`SPAWN_GRACE` 417) |
| Interrupted → Exited | `kill_all` (`SIGKILL` to every registered group), then `exit(128+sig)` **with the lock still held** | 428-431, `kill_all` 295 |
| CLI second signal → Exited | non-blocking `try_kill_registered` (`LIVE.try_lock()` -> `kill_all` if unlocked), then `std::process::exit` at once without waiting for in-flight spawns | `exit_on_interrupt` 395-402, `try_kill_registered` 439-448 |
| TUI second signal → Exited | `kill_and_exit`, which does kill | `forward_interrupts` 476-478 |
| TUI first signal | recorded, then acted on by the view's thread through `restore_and_exit`, which calls `kill_and_exit` | `received` 489; `tui.rs` 1523, 1669-1671 |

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

**Kind: explicit, plus implicit parts.** The `Screen` enum (252) has seven
states: `Menu`, `Loading`, `Results`, `Detail`, `Confirm`, `Outcome` and
`Error`. `Work { Scan, Apply }` (286) and `Intent { None, Load, Apply, Quit }`
(292) are explicit too.

The rest of the state is implicit fields on `App`:

- `working: Option<(Work, Instant)>`;
- `apply_monitor: Option<Arc<ApplyMonitor>>`;
- `confirmation: Option<ConfirmationKind>`;
- `excluded: BTreeSet<usize>`;
- `shred: bool`;
- `input: String`;
- `operation: Option<Operation>`.

The cumulative failure flag is implicit as well.

| Transition | Guard | Where |
|---|---|---|
| any → Loading (scan) | `Intent::Load`; clears the selection, `shred`, `confirmation` and `input`; `working = Scan` | `begin_load` 729-745; loop 1600-1608 |
| Loading → Results | the worker returns its findings | `finish_load` 809; `show_results` 915 |
| Loading → Error | the worker fails | `fail` 1072-1077 |
| Results: toggle the selection | the row is selectable; this only narrows (`excluded`) | `toggle_selected` 688, `toggle_all` 705 |
| Results: toggle `shred` | `can_toggle_shred` (646) | 1314-1325 |
| Results ↔ Detail | `Enter` / `Esc` | 1347, 1362 |
| Results → Confirm | an applying operation with at least one selected actionable finding; `confirmation` is computed from **the current** `effective_findings` | `begin_confirmation` 1081-1120 (`confirmation` set at 1103) |
| Confirm → Results | `Esc`, `n`, or a mismatching typed answer (which stays on Confirm with the input cleared) | `handle_confirm_key` 1386-1450 |
| Confirm → `Intent::Apply(plan)` | `y`, or the exact typed GB / `PURGE <gb>`; the plan is `effective_findings()` read **at that keystroke** | `approve` 1470-1478 |
| `Intent::Apply` → Loading (apply) | `approved_plan_matches`: the same operation, `effective_findings() == plan.findings`, and `approval_matches` recomputed; otherwise an error | loop 1609-1632; 1845-1867 |
| Loading (apply): `x` | `applying` and a bare `x`; `monitor.request_stop()` once | `in_background` 1685-1688; `request_stop` 762-769 |
| Loading (scan): `q` / Ctrl-C | `restore_and_exit(SIGINT)` | 1682-1684 |
| Loading (any): signal | `restore_and_exit(signal)` | 1669-1671 |
| Loading → Outcome | the apply returns; `working`, `apply_monitor` and `scan_board` are cleared | `in_background` 1695-1697; `finish_apply` 822-842 |
| any → Menu | `b`; clears the selection, `shred` and `confirmation` | `back_to_menu` 1133-1147 |

**How an approval is invalidated.** devtrim never stores an approval. `approve`
builds `ApprovedPlan` from the current selection and mode, and the loop
matches it against the same state before it spawns the worker.

Any change to the selection or to `shred` therefore needs a new trip through
Confirm. `shred` changes the danger and therefore `approval_matches`. These
tests cover it:

- `tui::tests::approval_is_invalidated_when_shred_mode_changes`
- `changing_the_selection_invalidates_an_earlier_approval`
- `approval_must_match_current_plan_and_operation`

**x-stop.** The stop takes effect only in `journal::begin` (machine 4). The
attempt in progress always finishes.

---

## 3. Finding lifecycle (`src/app.rs`, `src/ops/mod.rs`, `src/safety.rs`)

**Kind: implicit.** A `Finding` carries:

- an `Action` (an enum);
- an optional exact `PathBuf`;
- the preview `FileIdentity` (`with_identity`, `report.rs` 374);
- for `--only-devtrim`, a pinned Trash entry time (`with_trash_entry`, 380).

Its lifecycle is the order of the calls in `run_op`. No variable names the
phase.

**States:** `Scanned → Filtered → Effective → Gated → Journaled → Validated → Rechecked → Removed`.
The exits are `Refused` and `Unjournaled`.

| Transition | Guard | Where |
|---|---|---|
| Scanned | `Op::scan` captures each target's identity during its one observation | `app.rs` 611 |
| Scanned → Filtered | `filter_protected_findings` drops built-in, config and home-ancestor targets | `app.rs` 615; `ops/mod.rs` 492 |
| Filtered → Effective | `effective_actions` maps Trash to Shred under `--shred`; it never adds a target | `app.rs` 616; `report.rs` 621 |
| Effective → Gated | `safety::gate(plan_danger)`: y/N or typed GB, `-y` / `--yolo` | `app.rs` 679; `safety.rs` 1637 |
| Gated → apply | `check_writable` (rotation happens here only); **no rescan** | `app.rs` 684-687 |
| → Journaled | `journal::begin(attempt)` before any mutation; the stop check happens here | `ops/mod.rs` 558 |
| Journaled → Validated | `validate_path_for_deletion`, the only constructor of `VerifiedTarget` | 569; `safety.rs` 995 |
| Validated → Rechecked | `checked_removal_root(actual, expected)` through the parent `Dir` handle: the identity must equal the preview's and the device the parent's | `remove_path` 780-786 (`checked_removal_root` 1202) |
| Rechecked (Trash entry pinned) | the entry's ctime equals the pinned one | 787-797 |
| Rechecked → Removed (Trash) | ancestor ACL and mode checks, the handle identity, the final identity recheck, then a **path-based** `trash_context().delete` | 799-857 (window at 854-856) |
| Rechecked → Removed (permanent) | machine 5 | 859-1110 |
| → result | `attempt.finish_trashed`: the result is appended, then the rotation lock is dropped | 581; `journal.rs` 458-510 |

The TUI follows the same sink. Its plan is `approved_plan_matches`, from
machine 2. `run_apply` (1872) calls `check_writable` at 1887 and then
`Op::apply`.

---

## 4. Journal (`src/journal.rs`)

**Kind: implicit.** The state is three kinds of thing:

- **Files:** `journal.jsonl` and the rotated `.1` to `.3` (`KEEP_ROTATED` 19).
- **Locks:** a `journal.lock` sibling, held as a shared flock by an apply and
  as an exclusive flock by rotation and by a complete reader.
- **In-process state:** the `ApplyMonitor` stop flag (266) and an `Admission`
  token (403-411).

`JournalAttempt { record, location, rotation_lock }` (376) is the one typed
handle. Its existence means "attempt written, result pending".

**Per-attempt states:** `Admitted? → Locked(shared) → AttemptWritten → (mutation) → ResultWritten → Unlocked`.
A crash leaves `AttemptWritten` without a result. The reader shows that as
*interrupted*.

| Transition | Guard | Where |
|---|---|---|
| Stop check | an `Admission` is consumed by its own `begin`; otherwise `refuse_if_stopped` → `ApplyStopped`, before anything is opened | `begin` 422-430; `refuse_if_stopped` 384; `admit` 413 |
| → Locked(shared) | `acquire_apply_lock` (shared flock on `journal.lock`) | 898; used in `begin` |
| → AttemptWritten | `append_at`: exclusive flock on the file, a newline first if the tail lacks one, `write_all`, `sync_data` | 543-565 |
| monitor `began` | after the append | 345 |
| → ResultWritten | `finish` / `finish_trashed` → `finish_record_at`; a failed write keeps the operation's own result (`preserve_operation_result`) | 452-510, 512 |
| → Unlocked | `rotation_lock` is dropped with the `JournalAttempt`, **after** the result | 376, 492-510 |
| Rotate | only from `check_writable`, when the journal is over 10 MiB (16): non-blocking exclusive lock (skipped with a warning while any apply holds it shared), recheck, then shift `2→3`, `1→2`, `journal→1` | `check_writable` 585-601; `rotate_if_needed` 711-751; `try_acquire_rotation_lock` 889 |
| Complete read | exclusive history lock (retried `HISTORY_LOCK_RACE_RETRIES` = 3), current file plus 3 generations, a 64 KiB per-record ceiling, a 42,205,188-byte snapshot ceiling, refusing anything malformed | `acquire_history_lock` 910; `read_complete_history` 942; `read_history_snapshot` 952 |
| Leaf open | `open_regular_at`: no-follow, regular file, owned by the current user, single link | 843 |

**Invariants**, model-checked in `formal/JournalWAL.tla`:

- write-ahead: every mutation has an attempt;
- an attempt/result pair never spans two generations;
- a complete reader never sees a live attempt as an orphan.

The stop protocol is model-checked separately by the Rust bounded model
`journal::tests::stop_model`, with planted cases `journal-stop/*`.

---

## 5. Permanent-deletion quarantine and restore (`src/ops/mod.rs`)

**Kind: implicit control flow.** One `removal_started: bool` (890) is the only
named state. The rest is statement order inside `remove_path`.
`QUARANTINE_ATTEMPT` (33) is a static counter feeding `next_quarantine_name`
(1488-1517).

**States:** `AtLeaf → AtQuarantine(verified) → Removing → Removed`.
The exits are `RestoredAtLeaf` (refused before removal) and
`StrandedAtQuarantine` (restore impossible; the error names the path).

| Transition | Guard | Where |
|---|---|---|
| AtLeaf → AtQuarantine | `rename_no_replace` (`renameat_with` plus `RENAME_EXCL`) to a fresh random name in the same `Dir`; it refuses an occupied name atomically | 860-863; `rename_no_replace` 1118 |
| verify | `verify_quarantined_target`: the quarantined object has the expected identity and is not a link; on a mismatch, restore | 864-865; 1519-1584 |
| dir: open by handle | `open_dir(quarantine)`, handle identity == expected, `preflight_tree` (device, Git markers, writability) | 871-913; `preflight_tree` 1354 |
| → Removing | the first actual unlink or rmdir sets `removal_started = true` | 1030, 1060 |
| error, `!removal_started` → RestoredAtLeaf | put back the modes it repaired, then `restore_quarantined_target`: the leaf must be `NotFound`, then `rename_no_replace(Q → L)` | 1067-1098; 1604-1631 |
| error, `removal_started` | the error is returned and the tree is left partly removed under its quarantine name | 1068-1070 |
| restore refused (leaf occupied or rename failed) → StrandedAtQuarantine | both names are kept and the error names the quarantine path | 1076-1081 (`quarantine_restore_failure_preserves_both_names_and_reports_quarantine_path`) |
| file → Removed | `dir.remove_file(quarantine_name)`: an unlink **by name** after verification | 1100-1109 |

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
  (dev, ino, birth time; `journal.rs` 35) and `EntryChanged` (the entry's
  ctime just after the move; 53);
- each Trash child's single `symlink_metadata` observation.

**States of a Trash entry:** `Foreign`, `MovedByDevtrim(ctime = c)`,
`PinnedInFinding(c)`, `Rechecked`, `Purged`. A `Restored` or `ReTrashed` entry
has a new ctime `c'`.

| Transition | Guard | Where |
|---|---|---|
| Devtrim moves an item (sink) | identity read from the approved observation (`apply_verified_finding` 553-557); a descriptor is held across the move and its ctime is journaled only on success | 806-857; `journal.rs` 458-473 |
| History read | `read_complete_history`; any malformed, oversized or unreadable input refuses everything | 1650-1651 |
| Match | `(identity, ctime)` of the entry ∈ the set of ok `trash` records | 1652-1670 |
| Pin | the finding carries the identity and, with `pin_entry`, the entry ctime | `trash_findings_where` 1686-1748 (1737-1741) |
| Apply gate | `--only-devtrim --apply` is refused since 0.17.1 (preview only) | `app.rs` 460-470 |
| Recheck at apply (only for a finding that carries a pin) | `require_trash_entry`: ctime still equals the pin. The plain `trash-empty` and the TUI (`tui.rs` 1816) list with `pin_entry = false`, and the pinned list cannot be applied, so today only tests reach this recheck. It is defence in depth for the day `--only-devtrim --apply` returns. | `apply_trashed_finding` 526-531; `remove_path` 787-797; `safety.rs` 877 |
| → Purged | permanent sink (machine 5), continuing past refusals | `purge_trash` 1750-1781 |

**Invariant**, model-checked in `formal/TrashOwnership.tla`: a purge removes
only entries whose current incarnation devtrim itself moved.

**Limits.** There are two windows. The model checks one of them.

- **Recheck to quarantine (`_LimitApplyWindow`).** A restore-and-retrash
  between the apply-time ctime recheck and the quarantine rename is not
  caught. The rename resets ctime, so nothing can be compared after it.
- **Move to capture (not modelled).** The model's `DevtrimTrash` writes the
  move and its ctime in one step. In the code, the ctime is read just after
  the move. A rename in that gap would be recorded as devtrim's own.
  `app.rs` 455-459 names this gap as the reason `--only-devtrim` is
  preview-only (CORE-TRASH-PROVENANCE-2).

---

## Running the models

Run the check with:

```
python3 -B scripts/formal/check.py <path-to-everystate-npm-package>
```

The package can also come from `EVERYSTATE_PKG`.

**What the script checks.** It verifies the sha256 of
`<pkg>/wasm/everystate.wasm` and runs every
`formal/<Model>[_<Variant>].cfg` through `node <pkg>/wasm/cli.mjs`. It
requires the result each cfg's first line declares:

- `\* expect: ok` needs exit 0 and status ok;
- `\* expect: <Invariant>` needs exit 12, naming that invariant.

**Variants.** Each variant name ends in one of these suffixes:

- `_Mutant*` puts a code mutation in a model; it must fail.
- `_Limit*` is a documented limit; it must fail.
- `_Reach*` is a positive control: its invariant claims an action never
  happens, so it must fail. This shows that the action is reachable and the
  pass is not vacuous.

The script fails when any model lacks an ok cfg, a mutant or a reach control.

**Not a gate.** It is not part of any CI or release gate. It was run on 2026-11-29 with everystate 0.4.1 (wasm sha256 pinned in the script) and all 29 configurations of the 5 models gave their declared result; the models are hand-written from the code at that date, so a later code change can drift from them until someone reruns the check and rereads the cited lines.
