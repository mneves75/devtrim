# Invariants

This page lists the safety invariants behind the state machines in
`docs/state-machines.md`. For each invariant it gives:

- what it says;
- where the code enforces it (file:line on `feat/0.19-formal`, base `06ddf0f`);
- how it is proven.

## Status legend

The **primary** status is the strongest evidence tied to the invariant, in
this order:

1. **COUNTEREXAMPLE** — a model run (`_Limit*` cfg) shows a reachable
   violation. Every counterexample below is a documented limit, not a new
   defect.
2. **model-checked (formal/X)** — a passing `formal/X.cfg`. At least one
   mutant of the guarded step fails it, so the pass is not vacuous.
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
| P1 | No process group is signalled after its leader was reaped, so a reused id is never killed. | `poll_exit` 344-353 (reap and unregister under one lock); `kill_and_reap` 441 (kill before reap) | model-checked (formal/ProcessRegistry `NoSignalAfterReap`; `_MutantSplitReap` fails) | mutation-proven `process/unregister` |
| P2 | On an interrupt with no spawn outliving `SPAWN_GRACE` and no second CLI signal, every child still alive at exit was killed. | `kill_and_exit` 421-431; `kill_all` 295 | model-checked (formal/ProcessRegistry `NoOrphanOnExit`; `_MutantNoSpawnCount` fails) | mutation-proven `process/interrupt-kill`, `process/hangup` |
| P3 | No command starts after the interrupt flag is set. | `spawn_registered` 313-318; exit holds the lock (431) | model-checked (formal/ProcessRegistry `NoStartAfterInterrupt`; `_MutantNoInterruptCheck` fails) | — |
| P4 | Every child alive at a signal exit was killed, unconditionally. | — | COUNTEREXAMPLE (formal/ProcessRegistry_LimitGraceExpires: a spawn outliving the 2 s grace; formal/ProcessRegistry_LimitCliSecondSignal: the CLI's second signal exits at 398 without `kill_all`) | documented in AGENTS.md ("a second signal exits at once") |
| P5 | A timed-out command is killed with its whole group and reported as `TimedOut`, never `NotFound` or empty. | `output_within` 84; `kill_and_reap` 441 | mutation-proven `process/command-timeout`, `process/descendants` | — |
| P6 | Each output stream holds at most `OUTPUT_LIMIT`. | `output_within` 84 | mutation-proven `process/output-limit` | — |
| P7 | An interrupt exits without writing to stderr, which could block. | 428-431 | mutation-proven `process/interrupt-prompt` | — |

## TUI (`src/tui.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| T1 | An apply runs only the plan approved at that keystroke, and only while it still equals the displayed selection, operation and mode. | `approve` 1470-1478; `approved_plan_matches` 1863-1867; loop 1609-1632 | model-checked (formal/PreviewApply `RemovesOnlySelected`; `_MutantNoPlanMatch` fails) | unit-tested `approval_must_match_current_plan_and_operation` |
| T2 | A deselected finding never reaches the approved plan. | `effective_findings` 624 | mutation-proven `tui/selection-plan` | — |
| T3 | Changing the selection or the permanent mode invalidates an earlier approval. | 1863-1867 (recomputed, never stored) | unit-tested `changing_the_selection_invalidates_an_earlier_approval`, `approval_is_invalidated_when_shred_mode_changes` | — |
| T4 | A key with a modifier other than Shift never approves. | `handle_key` 1149 | mutation-proven `tui/modified-key-approval` | — |
| T5 | A typed answer stops at 32 characters; a mismatch is reported on the confirmation itself. | `type_answer` 1452; 1419-1446 | mutation-proven `tui/input-limit`, `tui/confirmation-feedback` | — |
| T6 | A scan failure stays a failure on every results route for the session. | `show_results` 892-915 | mutation-proven `review013/tui-scan-error` | — |
| T7 | During an apply no key quits; a bare `x` asks for a stop once, and the stop acts only between attempts. | `in_background` 1680-1690; `request_stop` 762-769 | unit-tested `only_a_bare_x_during_an_apply_stops_it`, `a_stopped_apply_reports_what_was_not_attempted`; PTY `scripts/tests/tui.py` | stop semantics: J10 |
| T8 | Keys typed before a plan is displayed never toggle permanent mode or approve. | `settle` 1725-1731 | unit-tested (PTY `scripts/tests/tui.py`, with a positive control) | — |

## Finding lifecycle (`src/app.rs`, `src/ops/mod.rs`, `src/safety.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| F1 | Apply consumes only the previewed findings and never rescans after consent. | `run_op` `app.rs` 611-687 | model-checked (formal/PreviewApply `RemovesOnlyPreviewed`; `_MutantRescan` fails) | mutation-proven `eval/drift-new-target` |
| F2 | The sink removes only the object with the preview identity, rechecked through the parent handle. | `remove_path` 780-786; `checked_removal_root` 1202 | model-checked (formal/PreviewApply; `_MutantPathOnly` fails) | mutation-proven `eval/drift-swapped-target` |
| F3 | A Trash move removes only the previewed object. | 839-856 (last identity check, then a path-based move) | COUNTEREXAMPLE (formal/PreviewApply_LimitTrashWindow: a same-user rename between 841 and 856) | documented in SECURITY.md and at 854-855 |
| F4 | A filesystem finding without a preview identity is refused. | `apply_verified_finding` 572-574 | unit-tested `shared_sink_refuses_finding_without_preview_identity` | — |
| F5 | Protected targets are dropped at preview and refused at the sink. | `filter_protected_findings` 492; `validate_path_for_deletion` `safety.rs` 995 | mutation-proven `protect/built-in-preview`, `protect/home-ancestors` | — |
| F6 | Only `validate_path_for_deletion` makes a `VerifiedTarget`, and only the sink deletes. | type privacy; ast-grep `no-direct-filesystem-delete` | unit-tested (`rule-tests/no-direct-filesystem-delete-test.yml`) | — |
| F7 | A confirmation flag never adds or widens an action; `--shred` only maps Trash to Shred. | `effective_actions` `report.rs` 621 | review-only | — |
| F8 | A removal root on a device other than its parent's is refused in both modes. | `checked_removal_root` 1202 | mutation-proven `sink/removal-root-device` | — |
| F9 | An unwritable journal refuses an apply before anything starts. | `check_writable` `app.rs` 650, 684, 509 | mutation-proven `eval/safety-journal-preflight`, `eval/trash-journal-preflight` | — |

## Journal (`src/journal.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| J1 | Write-ahead: every mutation has a synced attempt record before it. | `begin` 422-449 before the sink (`ops/mod.rs` 558 then 569); `append_at` 543-565 | model-checked (formal/JournalWAL `WriteAhead`; `_MutantMutateFirst` fails) | — |
| J2 | An attempt and its result never land in two rotation generations. | `JournalAttempt.rotation_lock` 376, held until `finish_record_at` 492-510; `rotate_if_needed` 711-751 | model-checked (formal/JournalWAL `PairInOneGeneration`; `_MutantEarlyUnlock`, `_MutantRotationNoLock` fail) | unit-tested `attempt_guard_keeps_a_pair_in_one_rotation_generation` |
| J3 | A complete history read never shows a live attempt as interrupted. | `acquire_history_lock` 910; `read_complete_history` 942 | model-checked (formal/JournalWAL `NoLiveOrphanRead`; `_MutantReaderNoLock` fails) | assumes nobody deletes `journal.lock` by hand (display only, fails safe) |
| J4 | Rotation shifts generations and drops only the oldest, never truncating, and only from `check_writable`. | `check_writable` 585-601; `rotate_if_needed` 711-751 | unit-tested `rotation_shifts_files_and_clobbers_the_oldest_generation` | model: JournalWAL `Rotate` |
| J5 | Concurrent writers never interleave or lose records. | `append_at` exclusive flock 543-565 | unit-tested `concurrent_writers_preserve_every_record` | — |
| J6 | A record after a torn tail starts on its own line. | `append_at` 543-565 | unit-tested `a_record_after_a_truncated_line_starts_on_its_own_line` | — |
| J7 | A failed result write keeps the operation's own result. | `preserve_operation_result` 512 | unit-tested `finish_keeps_successful_result_when_journal_write_fails` | — |
| J8 | A result's failure text is cut to an 8 KiB excerpt. | `error_excerpt` 214 | mutation-proven `journal/bounded-error` | — |
| J9 | Journal and lock leaves are regular files, owned by the user and singly linked, never followed. | `open_regular_at` 843 | mutation-proven `journal/foreign-owner`, `eval/safety-journal-symlink`, `eval/safety-hardlink-journal` | — |
| J10 | After a stop, no later attempt opens, creates or writes anything; the one in progress finishes; one admission lets exactly one attempt through. | `refuse_if_stopped` 384; `admit` 413; `begin` 422-430 | mutation-proven `journal-stop/begin`, `/command`, `/before-open`, `/uv-lock`, `/one-admission`, `/dropped-admission`, `/model`, `/model-admit` | property-tested `journal::tests::stop_model::the_stop_protocol_holds_in_every_bounded_interleaving` |

## Permanent-deletion quarantine (`src/ops/mod.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| Q1 | Only the approved object is deleted; a mismatch at the quarantine name restores the original name. | `verify_quarantined_target` 1519-1584 | model-checked (formal/Quarantine `DeletesOnlyApproved`; `_MutantNoVerify` fails) | unit-tested `quarantine_identity_mismatch_restores_the_original_name` |
| Q2 | Quarantine and restore renames never replace an occupied name. | `rename_no_replace` 1118 (`RENAME_EXCL`) | model-checked (formal/Quarantine `NothingClobbered`; `_MutantPlainRename` fails) | mutation-proven `sink/rename-no-replace` |
| Q3 | A removal refused before anything was removed puts the target back at its name. | `removal_started` 890, 1030, 1060; 1067-1098 | mutation-proven `sink/refused-removal-restored` | model: Quarantine `NoObjectVanishes` |
| Q4 | That restore also puts back every permission it added. | 1071-1075 | mutation-proven `sink/restored-modes` | — |
| Q5 | A restore that cannot happen keeps both names and reports the quarantine path. | `restore_quarantined_target` 1604-1631 | unit-tested `quarantine_restore_failure_preserves_both_names_and_reports_quarantine_path` | — |
| Q6 | A file's final unlink removes the verified object. | `dir.remove_file(quarantine_name)` 1103 | COUNTEREXAMPLE (formal/Quarantine_LimitKnowsQuarantine: a same-user process that learns the random name swaps the file between 865 and 1103) | stated in the comment at 1100-1102 |
| Q7 | Directory recursion stays bound to the verified tree. | open handle 871-904; walk 926-1064 | review-only (AGENTS.md: the walk's repeated checks are not deterministically reachable; not to be described as proven) | — |

## `trash-empty --only-devtrim` matching (`src/ops/mod.rs`, `src/journal.rs`)

| ID | Invariant | Enforced | Primary | Also |
|---|---|---|---|---|
| O1 | Only entries whose current incarnation devtrim moved (identity **and** entry ctime) are listed. | `trash_findings_moved_by_devtrim` 1652-1670 | model-checked (formal/TrashOwnership `PurgesOnlyOwnEntries`; `_MutantIdentityOnly` fails) | mutation-proven `trash/only-devtrim-identity`, `trash/move-provenance` |
| O2 | A pinned entry whose ctime changed after the preview is refused at apply. | `remove_path` 787-797; `require_trash_entry` `safety.rs` 877 | model-checked (formal/TrashOwnership; `_MutantNoApplyRecheck` fails) | mutation-proven `trash/apply-entry`; reached only by tests today (see O9) |
| O3 | The sink journals only the identity of the object the finding approved. | `apply_verified_finding` 553-557 | mutation-proven `trash/journal-approved-identity`, `trash/journal-identity` | — |
| O4 | An entry ctime is recorded only on an ok result that carries an identity. | `finish_trashed` 458-473 | mutation-proven `trash/entry-time-record` | — |
| O5 | A history that cannot be read whole (malformed, oversized, unreadable) refuses everything. | `read_complete_history` 942 | mutation-proven `trash/incomplete-history`, `review013/trash-complete-owned`, `-malformed`, `-budget` | — |
| O6 | The held-descriptor ctime counts only for a folder or a single-link file. | 806-822 | mutation-proven `trash/single-link`, `trash/held-single-link` | — |
| O7 | An item replaced after it was judged is never purged; each item is read once. | `trash_findings_where` 1710-1737 | mutation-proven `trash/judged-identity` | — |
| O8 | A Trash move is refused under a folder another account could change (mode, ACL, sticky shared parent, parent identity). | `refuse_shared_trash_ancestors` 670 | mutation-proven `trash/ancestor-mode`, `trash/ancestor-acl`, `trash/parent-sticky`, `trash/parent-identity` | — |
| O9 | `--only-devtrim` never purges. | `app.rs` 460-470 | mutation-proven `eval/trash-only-apply` | — |
| O10 | A purge on the narrowed list would remove only devtrim's own entries, unconditionally. | — | COUNTEREXAMPLE (formal/TrashOwnership_LimitApplyWindow: a re-trash between the recheck and the quarantine rename) | a second gap, between the move and the ctime capture, is not modelled; it is why O9 exists |
| O11 | One refused Trash item does not block the rest. | `purge_trash` 1771-1777 | mutation-proven `trash/continue-past-refusal` | — |

## Counts by primary status

| Status | Count | IDs |
|---|---|---|
| model-checked | 13 | P1 P2 P3 T1 F1 F2 J1 J2 J3 Q1 Q2 O1 O2 |
| mutation-proven | 23 | P5 P6 P7 T2 T4 T5 T6 F5 F8 F9 J8 J9 J10 Q3 Q4 O3 O4 O5 O6 O7 O8 O9 O11 |
| property-tested | 0 | (`stop_model` backs J10, which is mutation-proven) |
| unit-tested | 10 | T3 T7 T8 F4 F6 J4 J5 J6 J7 Q5 |
| review-only | 2 | F7 Q7 |
| COUNTEREXAMPLE | 4 | P4 F3 Q6 O10 |
| **total** | **52** | |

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
