# Fixed bugs as properties

Every `fix` commit reachable from `main` (66 at `5806b4e`,
`git log --oneline main | grep -E '^[0-9a-f]+ fix'`), classified by what
would catch the bug again. The properties live in `src/properties.rs`
(`cargo test --locked --lib properties`).

- **property**: a property in `src/properties.rs` guards it, and was run red
  against the commit's pre-fix logic (evidence below).
- **covered**: the logic is deterministic and an existing test, planted case
  (`scripts/tests/planted-violations.py`) or eval already pins it; a property
  would add nothing the named catcher lacks.
- **not-pure**: the bug lives in filesystem, process, Git or race behaviour
  that a property over generated inputs cannot reach; the covering test or
  planted case is named.
- **docs/ci-only**: the commit changed documentation, a lockfile, the site, the
  video, or CI, and no devtrim logic.

A catcher named by a planted case is mutation-proven; a test name is a
regression test, not proof that it can still fail. Several early commits'
own tests were later merged or renamed; the catcher given is the one that
exists at HEAD.

## Totals

| Class | Commits |
|---|---|
| property | 14 |
| covered | 9 |
| not-pure | 34 |
| docs/ci-only | 9 |
| **total** | **66** |

## Commits

| sha | subject | class | catcher | reason |
|---|---|---|---|---|
| 06ddf0f | fix(safety): read Trash ancestor ACLs before modes and refuse a shared parent (#126) | not-pure | trash/parent-identity, trash/parent-sticky, refuse_shared_trash_ancestors | ACL and ownership of real folders above the Trash target |
| f744916 | fix(release): gate budget and Trash move ancestor check (#117) | not-pure | trash/ancestor-mode, trash/ancestor-acl, trash_refuses_a_folder_above_another_account_could_change | folder modes and ACLs read through descriptors; the gate budget is CI |
| 8452aca | fix: devtrim 0.17.1, the 0.17.0 gate's findings (#108) | not-pure | trash/apply-entry, trash/entry-time-record, trash/held-single-link, process/output-limit, git/probe-ownership | Trash entry times, link counts, pipe limits and probe-folder ownership are filesystem and process state |
| cf7962b | fix(journal): decide the uv stop once, before its lock (#98) | not-pure | journal-stop/model, journal-stop/uv-lock, the_stop_protocol_holds_in_every_bounded_interleaving | an interleaving race; the bounded model checks it exhaustively |
| 13ccd96 | fix: synchronize fuzz lock with release version (#81) | docs/ci-only | every_lockfile_pins_the_version_cargo_toml_declares | lockfile metadata only (incident D-06) |
| 0c761f8 | fix(apply): join each item's result by its exact path (#78) | property | apply_results_join_each_item_by_its_exact_path | pure join of findings to journal records |
| e6792f3 | fix: sizes on disk, history truncation notice, per-item apply results (#77) | not-pure | sizes_are_allocated_bytes_like_du, eval_apply_json_reports_each_items_result | sizes are allocated blocks of real files; the per-item join it introduced is the property row 0c761f8 |
| 4d99624 | fix(video): the film's checks catch what they let through (#69) | docs/ci-only | scripts/tests/film-controls.py | film build scripts, not devtrim |
| b2bf8a2 | fix: bound subprocesses, count agents as builders, Trash via NSFileManager, skip unreadable caches (#31) | not-pure | process/command-timeout, process/descendants, liveness/agent-processes, sink/trash-no-finder, caches/unreadable-cache | timeouts, process groups, `pgrep` and the Trash API |
| adbadf4 | fix: ship verified cleanup and feature evals for 0.10.9 | not-pure | eval/caches-apply, eval/projects-apply, eval/drift-swapped-target, eval/hostile-repo | the feature evals run the real binary on planted fixtures |
| c933444 | fix(tui): make every action key explain itself; bump to 0.10.7 | covered | every_scan_category_routes_to_its_menu_entry_within_the_minimum_width, tui/confirmation-feedback | a fixed key table; the test walks every category |
| b8a6468 | fix: judge Xcode's open files by their device, not their name's shape | not-pure | liveness/xcode-open-file-device, xcode/active-mount-fallback, a_mount_fallback_name_on_the_folders_volume_refuses_the_folder | devices of open files and `statfs` mount sources |
| f59f326 | fix: match Xcode's open files past an earlier DerivedData component | not-pure | xcode/active-identity-every-component, the_identity_match_looks_past_an_earlier_derived_data_component | device and inode identity of real folders |
| 5e1275f | fix: keep Terraform state; match Xcode's open files by identity | not-pure | artifacts/terraform-state-scan, artifacts/terraform-state-apply, xcode/active-identity | a walk of real trees and inode identity |
| a24a2c7 | fix: refuse incomplete evidence in the 0.10.6 guards | not-pure | xcode/active-canonical, liveness/xcode-open-files, caches/brew-entry-repository, trash/incomplete-history | canonical paths, `lsof` output completeness and repository markers on disk |
| 78654aa | fix(video): update fast-uri past three high advisories | docs/ci-only | scripts/video-audit.py | npm lockfile of the video |
| f593b54 | fix: an object listing that complains proves nothing | not-pure | project/unborn-complete-listing | Git's object listing and stderr |
| e6501bb | fix: a new repository holds no commit object, not no object | not-pure | project/unborn-no-commit | a real Git object store |
| 0bbf918 | fix: recognize a new repository by its empty object store | not-pure | project/unborn-dangling, an_unborn_branch_is_recognized_and_a_dangling_head_is_not | real Git references and objects |
| feee420 | fix: veto the repository on a late candidate failure; narrow new repos | not-pure | node_modules/owner-veto, a_failure_after_the_owner_is_known_blocks_the_whole_repository | failure order during a walk of real repositories |
| 057835f | fix: refuse broken reference storage as an unborn branch | not-pure | project/unborn-broken-refs | Git's `refs verify` on damaged storage |
| b118350 | fix: contain each project-scan failure to where it happened | not-pure | node_modules/unread-folders-reported, project/unborn-branch, artifacts/repository-contained | unreadable folders and Git failures (incidents D-04, D-05) |
| f642f8a | fix: recognize the home folder by the volume's identity in default roots | not-pure | roots/default-home-identity, the_home_folder_is_recognized_under_any_spelling | firmlink and device/inode identity |
| 43c0438 | fix: match keypair names as APFS folds them | property | keypair_names_match_as_the_volume_folds_them | pure name predicate |
| 4bc5231 | fix: recognize tracked trees by the volume, never split a repository folder | not-pure | project/tracked-case-spelling, project/tracked-unicode-spelling, project/tracked-alias-spelling, xcode/repository-folder-scan | the volume resolves names; only a real APFS volume answers |
| 7f3e709 | fix: skip build trees holding a repository, continue past sink refusals | not-pure | artifacts/nested-repository-scan, artifacts/continue-past-refusal, node_modules/continue-past-refusal | repository markers on disk and sink refusals |
| 0a1a9c2 | fix(tui): stop claiming an apply stopped when it continued past a refusal | property | a_failed_apply_never_claims_it_stopped | pure status wording; the commit's own test no longer exists at HEAD |
| b0aa29a | fix: continue Xcode apply past refusals, name Playwright's reinstall, keep edge spaces visible; release 0.10.1 | property | a_continued_row_never_ends_in_a_space_at_the_edge (also xcode/continue-past-refusal) | the edge-space rule is pure; the Xcode continuation is covered by its planted case |
| acc53f9 | fix(tui): break detail rows only at the edge so every space stays visible | property | every_wrapped_row_fits_the_width | pure wrapping |
| 036a760 | fix(tui): wrap the detail pane by grapheme, as the renderer measures | property | wrapping_never_divides_a_grapheme | pure wrapping |
| 093d67e | fix(tui): show the highlighted finding whole in the detail pane | covered | the_detail_pane_grows_to_show_the_highlighted_finding_whole, a_terminal_too_short_for_the_details_says_how_many_lines_it_hides | layout of one rendered screen; the wrapping it introduced is guarded by the three wrap properties |
| 55ac10f | fix: address review findings and release 0.10.0 | not-pure | caches/uv-lock-ancestor, purge/misroute-corroboration, sink/uv-marker-regular-file | symlinked ancestors, files beside targets and marker files |
| d1b2748 | fix(agents): request lsof descriptors in 0.9.8 | not-pure | a_release_a_real_process_executes_is_refused_through_lsof | which fields the installed `lsof` prints unless asked |
| 9d07549 | fix(agents): name every mapping and recheck liveness per release | covered | liveness/lsof-mapping-names, executable_mappings_refuse_any_mapping_they_cannot_name, apply_rechecks_liveness_at_each_release_not_once_per_plan | the mapping parser is planted-case proven; the per-release recheck is process timing |
| eb8efdf | fix(agents): never offer a Codex release a process still runs | property | codex_versions_parse_only_canonical_spellings (leading zero); agents/codex-running-release | the canonical-number rule is pure; the running-release check is `lsof` and covered by its planted case |
| cfd066c | fix: reject malformed Codex release versions | property | codex_versions_parse_only_canonical_spellings | pure version grammar |
| 038defe | fix: require Codex release integrity manifest | not-pure | evidence/agents-codex-releases, a_tampered_main_executable_is_not_a_vendor_package | SHA-256 digests of real vendor files |
| f1ae56b | fix(simulators): refuse an overflowing disclosure total; prepare 0.9.7 | property | simulator_disclosure_is_the_exact_total_or_absent | pure sum over simctl's JSON; no test at HEAD covered the overflow |
| 2d00795 | fix(liveness): stop refusing when a build tool exits mid-probe; prepare 0.9.6 | not-pure | liveness/lsof-unreported-running, liveness/lsof-successor, lsof_exit_one_passes_only_when_every_unreported_process_is_gone | a process exiting between `pgrep` and `lsof` |
| d019459 | fix(scan): match what holds the disk on a real low-space Mac; prepare 0.9.5 | not-pure | xcode/non-directory-target, scan_offers_only_real_directories_as_xcode_support_children, apply_refuses_a_non_directory_xcode_support_child | file types of real directory entries |
| 728ec4f | fix(security): close preview execution and unread approval paths; prepare 0.9.4 | property | lsof_names_decode_to_their_bytes_or_refuse, netstat_totals_are_exact_or_refused; git/signature-program, git/lazy-fetch-transport, sink/rename-no-replace | the lsof name decoding and netstat width rule are pure; the Git and rename hardening is covered by planted cases (incident D-03) |
| d82c8af | fix(safety): the release that required evidence had shipped false evidence | not-pure | every_agent_entry_carries_evidence | the defect was a vendor fact (where `gh` keeps its cache); only review against vendor sources settles it |
| af8d7b1 | fix(agents): verify every closed-list entry against its vendor's documentation | not-pure | every_agent_entry_carries_evidence | as d82c8af: evidence truth is a vendor fact, not logic |
| ad1047a | fix(agents): retire the ~/.claude/projects root instead of narrowing it | not-pure | the_retired_claude_trees_can_never_become_roots_again | which trees on disk are history roots |
| 79182a7 | fix(agents): drop live supervisor state and stop aborting the plan on refusal | not-pure | eval/safety-agents-continue, the_retired_claude_trees_can_never_become_roots_again | live supervisor state on disk and sink refusals |
| 6fa2c8d | fix: harden cleanup and verification for 0.8.1 | not-pure | allocated_bytes_measures_allocation_not_logical_length, eval/installers-drift | block allocation and installer ages of real files |
| ab512e4 | fix: correct three claim/behaviour mismatches found by the confirming review | covered | an_unread_metric_reads_as_a_warning_not_a_failure, eval/report-status-unavailable | a failed probe renders as unavailable; the README/manual parts are docs |
| 9e946a7 | fix: close the autoreview findings across uninstall, optimize and watch | covered | root_requiring_tasks_stay_out_of_the_catalog, eval/optimize-refusal, eval/report-uninstall | the task catalog and the identifier match are fixed tables the tests and evals pin |
| 1c747ff | fix(video): clear four high-severity fast-uri advisories | docs/ci-only | scripts/video-audit.py | npm lockfile of the video |
| 27355b0 | fix(release): pin devtrim 0.7.0 in the fuzz lockfile | docs/ci-only | every_lockfile_pins_the_version_cargo_toml_declares | lockfile metadata |
| d8d54ba | fix(status): require the CPU-specific note before calling thermal nominal | property | thermal_is_nominal_only_on_the_cpu_note | pure parser |
| 0e4e8aa | fix: close the autoreview findings across status, analyze, installers and the TUI | property | thermal_is_nominal_only_on_the_cpu_note; eval/installers-drift, monochrome_theme_leaves_no_colored_cell_on_any_screen | the thermal parser is pure; the installer drift recheck reads real files, and the TUI parts are render tests |
| 0674a13 | fix(analyze): re-check the entry type immediately before entering it | not-pure | a_symlinked_child_is_not_followed | an entry swapped for a link between listing and descent |
| d03e320 | fix: close the review findings across docker, status, analyze and theme | property | netstat_totals_are_exact_or_refused; the_monochrome_danger_ladder_is_strictly_ordered | the netstat sum is pure; the theme part is covered by its ordering test |
| 33fe4e2 | fix(docker,tui): unbreak clean docker apply and make installers reachable | covered | eval_clean_docker_prunes_images_and_build_cache_never_volumes, every_home_row_names_its_effect_in_words_and_every_operation_fits | incidents D-01, D-02 |
| 28336a0 | fix(docker): disclose the host-side VM disk image that guest pruning never reclaims | not-pure | allocated_bytes_measures_allocation_not_logical_length | allocated blocks of a sparse file |
| ecbd9c7 | fix(safety,ci): close case-insensitive namespace gaps and gate secret scans | covered | deletion_validation_refuses_git_metadata_case_variants, apply_rejects_artifact_under_case_variant_node_modules_ancestor | the ASCII-case name predicates are pinned case by case; the secret scans are CI |
| 09b10a9 | fix: harden cleanup authority and release checks | covered | apply_rejects_forged_nested_toolchain_target, human_command_action_escapes_controls_without_changing_json | target-shape checks and terminal escaping, pinned by those tests |
| 5f8e505 | fix: harden cleanup authority boundaries | covered | docker_context_must_resolve_to_an_absolute_local_socket | a pure endpoint predicate with a table test |
| 2dcca48 | fix: retry concurrent journal creation | not-pure | concurrent_writers_preserve_every_record | two processes creating the journal at once |
| bf07ad0 | fix: avoid unsupported release settings check | docs/ci-only | scripts/tests/release-policy.sh | release workflow |
| 571152f | fix: harden cleanup and release boundaries | not-pure | journal_paths_never_follow_symlinks, rejects_malformed_docker_system_df_output, quarantine_rename_never_replaces_an_occupied_name | symlinks, rotation locks and device boundaries |
| 186856c | fix: repair manual call-to-action | docs/ci-only | none (site) | landing page markup |
| 8873811 | fix(docs): repair manual desktop layout | docs/ci-only | none (site) | manual layout |
| 49d3043 | fix(ci): select production beta safely | docs/ci-only | scripts/tests/release-policy.sh | release workflow |
| 15bf6af | fix: fail closed on uncertain cleanup inputs | property | docker_sizes_are_exact_or_refused; rejects_ambiguous_or_out_of_range_docker_sizes | pure size parser |

## Red evidence

Each property runs 256 cases from the fixed seed `0xB06_F1C5` with no
persistence file, so a run is reproducible. Green: all 12 pass on the fixed
code (`test result: ok. 12 passed`). Red: the pre-fix logic of each commit was
put back in a throwaway tree, `git show <fix>^:<file>`, in three batches. In
every batch each mutation sits in a different function, so a failure belongs to
one fix. Then the tree was restored and `git diff --stat` was checked. The
counterexamples below are proptest's shrunk minimal inputs.

| Property | Reverted to | Minimal counterexample | Failure |
|---|---|---|---|
| wrapping_never_divides_a_grapheme | `wrap_columns` at 036a760^ (char loop) | `text = "é日 a/👨\u{200d}👩", max = 1` | the losslessness/grapheme equality assertion failed: the char loop splits a grapheme |
| every_wrapped_row_fits_the_width | `wrap_columns` at acc53f9^ (spaces hang past the edge) | `text = "日aaa ", max = 5` | `"日aaa "` is 6 columns wide |
| a_continued_row_never_ends_in_a_space_at_the_edge | `wrap_columns` at b0aa29a^ (no edge-space rule) | `text = "aa日aaaaa aaaaaaa", max = 5` | row `"aaaa "` ends in a space at column 5 |
| a_failed_apply_never_claims_it_stopped | 0a1a9c2^ wording | `touched = 1` | "Apply stopped after an error; earlier successes remain reported." |
| keypair_names_match_as_the_volume_folds_them | `is_program_keypair_name` at 43c0438^ (ASCII case only) | `-keypair.jſon` (long s) | opens as a keypair on APFS but did not match |
| thermal_is_nominal_only_on_the_cpu_note | 0e4e8aa^: no `CPU_Speed_Limit` meant nominal | empty `pmset -g therm` output | no CPU reading taken, yet read as nominal |
| thermal_is_nominal_only_on_the_cpu_note | d8d54ba^: any "has been recorded" note | only `Note: No performance warning level has been recorded` | read as nominal without the CPU note |
| netstat_totals_are_exact_or_refused | `parse_netstat` at d03e320^ (saturating sums) | two link rows, obytes `18446744073708551615` and `1000001` | overflowing sum accepted as `u64::MAX` |
| netstat_totals_are_exact_or_refused | `parse_netstat` at 728ec4f^ (any width) | two zero link rows, the first cut to 10 fields | the undocumented-width row was accepted as `(0, 0)` |
| codex_versions_parse_only_canonical_spellings | cfd066c^: trailing dash allowed | `0.0.0-` | read as release `[0, 0, 0]` |
| codex_versions_parse_only_canonical_spellings | eb8efdf^: leading zero allowed | `00.0.0` | read as release `[0, 0, 0]` |
| lsof_names_decode_to_their_bytes_or_refuse | 728ec4f^: lsof name taken as displayed | name byte `[10]` (newline), shown as `\n` | decoded to `[92, 110]` rather than `[10]` |
| apply_results_join_each_item_by_its_exact_path | 0c761f8^: join by lossy text | three targets ending `aa`, `0xfe`, `0xff`; only the `0xff` one has a result | the `0xfe` item reported `ok` from the `0xff` record, since both are shown as `U+FFFD` |
| docker_sizes_are_exact_or_refused | `parse_size` at 15bf6af^ (permissive) | `-1B` | a negative size read as a byte count |
| simulator_disclosure_is_the_exact_total_or_absent | f1ae56b^: saturating total | sizes `[18446744073708551615, 1000001]` | disclosure shown with a saturated total |

The raw runs are kept outside the tree: `.scratch/props/red1.txt` (batch 1:
036a760, 0a1a9c2, 0e4e8aa, d03e320, cfd066c, 728ec4f lsof, 0c761f8, 15bf6af,
f1ae56b, 43c0438; 12 of 12 red), `red2.txt` (batch 2: acc53f9, d8d54ba,
728ec4f netstat, eb8efdf; those 4 plus the edge-space property red, the other
7 green) and `red3.txt` (batch 3: b0aa29a; only the edge-space property red).
In batch 2 the edge-space property also fails, because acc53f9^ predates that
rule; batch 3 is the isolating run.

No property was dropped: every one went red against the fix it guards.

## Candidates not made properties

- `parse_lsof_mappings` (9d07549): pure, but the planted case
  `liveness/lsof-mapping-names` already mutation-proves it.
- The ASCII-case Git and `node_modules` name predicates (ecbd9c7) and the
  Docker endpoint predicate (5f8e505): pure, but closed table tests already
  enumerate the whole input space that matters.
- Every not-pure row: the bug's input is filesystem, process, Git or timing
  state. A property over generated strings would test a model of that state,
  not the state.

## Limits

- A property is red only against the pre-fix logic as reconstructed. Where
  the function's signature changed since (Docker `parse_size` now returns
  `Result`, the lsof decoder did not exist before 728ec4f), the old logic was
  wrapped in today's signature. That proves the property catches the old
  behaviour, not that the old commit compiles with it.
- 256 cases per property from one seed. Green is evidence, not proof, over
  the input space.
