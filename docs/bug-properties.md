# Fixed bugs as properties

## Scope and evidence

At `680c8de` the repository had 271 reachable commits, 81 with a subject
beginning with `fix`. CI compares the two commit tables below to Git and
looks for at least one runnable test, planted case or script in the shared
workflow per commit. There are four exceptions. Two vendor facts need
human review (`d82c8af`, `af8d7b1`), one fix concerns a historical video
project (`4950841`) and one has offline film controls (`4d99624`).
This leaves 77/81 with a CI check. A check can cover only part of a commit.

The review also covered all 255 bullets in the changelog's Fixed sections
through `8964ee9`. These overlap and include retired implementations,
copy edits and changes shipped under other commit subjects. The separate
[incident ledger](incidents.md) groups observed breakages by failure mode.
Only its distinct negative controls count toward the 90% replay target.
Neither inventory predicts how often CI will prevent a future failure.

## Original inventory

Every commit with a subject starting with `fix` through `1e2299e` (71,
`git log --oneline 1e2299e | grep -E '^[0-9a-f]+ fix'`), plus pure security-hardening
and safety invariants (`docs/invariants.md` `F7`,
`src/volume.rs`, `src/safety.rs`, `src/report.rs`, `src/free.rs`, `src/growth.rs`, `src/engine.rs`, and `src/mcp.rs`), classified by what would catch the bug
again. The 38 properties live in `src/properties.rs`
(`cargo test --locked --lib properties`).

- **property**: a generated case guards a pure part of the change. The red
  evidence below identifies the properties replayed against older logic.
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
| property | 20 |
| covered | 6 |
| not-pure | 33 |
| docs/ci-only | 12 |
| **total** | **71** |

## Commits

| sha | subject | class | catcher | reason |
|---|---|---|---|---|
| 4950841 | fix(security): patch historical video build dependencies (#138) | docs/ci-only | `npm audit --package-lock-only` in `media/brag/source/remotion` | historical video tooling |
| 15f11a2 | fix(release): patch video dependencies for v0.20.1 (#136) | docs/ci-only | scripts/video-audit.py, every_lockfile_pins_the_version_cargo_toml_declares | video tooling and release metadata |
| 99eb991 | fix(worktrees): refuse a final `..` gitdir and align the security docs | property | worktree_gitdir_rejects_non_normal_endings (also worktrees/gitdir-trailing-slash, worktrees/commondir-symlink) | the trailing-segment predicate is pure; symlinked `commondir` is filesystem identity (incident D-16) |
| ce9f107 | fix(security): devtrim v0.19.1 hardening and full-audit fixes (#133) | property | source_packages_matches_apfs_full_casefold, non_normal_raw_paths_are_always_refused (also xcode/apfs-source-packages-fold, xcode/non-normal-target, artifacts/non-normal-target, git/config-no-fallback, git/local-env-vars, process/second-signal-kill) | `is_source_packages` and `reject_non_normal_raw_path` are pure; Git env/signals/canonical containment are process and filesystem state (incidents D-15, D-17, D-18) |
| 7186f00 | fix(release): give the planted table a budget that fits the release runner (#131) | docs/ci-only | workflow-policy/needs a limit of | release workflow budget and budget test only (incident D-14) |
| 06ddf0f | fix(safety): read Trash ancestor ACLs before modes and refuse a shared parent (#126) | not-pure | trash/parent-identity, trash/parent-sticky, refuse_shared_trash_ancestors | ACL and ownership of real folders above the Trash target |
| f744916 | fix(release): gate budget and Trash move ancestor check (#117) | not-pure | trash/ancestor-mode, trash/ancestor-acl, trash_refuses_a_folder_above_another_account_could_change | folder modes and ACLs read through descriptors; the gate budget is CI |
| 8452aca | fix: devtrim 0.17.1, the 0.17.0 gate's findings (#108) | not-pure | trash/apply-entry, trash/entry-time-record, trash/held-single-link, process/output-limit, git/probe-ownership | Trash entry times, link counts, pipe limits and probe-folder ownership are filesystem and process state |
| cf7962b | fix(journal): decide the uv stop once, before its lock (#98) | not-pure | journal-stop/model, journal-stop/uv-lock, the_stop_protocol_holds_in_every_bounded_interleaving | an interleaving race; the bounded model checks it exhaustively |
| 13ccd96 | fix: synchronize fuzz lock with release version (#81) | docs/ci-only | every_lockfile_pins_the_version_cargo_toml_declares | lockfile metadata only (incident D-06) |
| 0c761f8 | fix(apply): join each item's result by its exact path (#78) | property | apply_results_join_each_item_by_its_exact_path, apply_results_keep_plan_order_and_first_error | exact path and argv joins, repeated results, skipped items and plan order |
| e6792f3 | fix: sizes on disk, history truncation notice, per-item apply results (#77) | not-pure | sizes_are_allocated_bytes_like_du, eval_apply_json_reports_each_items_result | sizes are allocated blocks of real files; the per-item join it introduced is the property row 0c761f8 |
| 4d99624 | fix(video): the film's checks catch what they let through (#69) | docs/ci-only | scripts/tests/film-controls.py | film build scripts, not devtrim |
| b2bf8a2 | fix: bound subprocesses, count agents as builders, Trash via NSFileManager, skip unreadable caches (#31) | not-pure | process/command-timeout, process/descendants, liveness/agent-processes, sink/trash-no-finder, caches/unreadable-cache | timeouts, process groups, process names and the Trash API |
| adbadf4 | fix: ship verified cleanup and feature evals for 0.10.9 | not-pure | eval/caches-apply, eval/projects-apply, eval/drift-swapped-target, eval/hostile-repo | the feature evals run the real binary on planted fixtures |
| c933444 | fix(tui): make every action key explain itself; bump to 0.10.7 | covered | every_scan_category_routes_to_its_menu_entry_within_the_minimum_width, tui/confirmation-feedback | a fixed key table; the test walks every category |
| b8a6468 | fix: judge Xcode's open files by their device, not their name's shape | not-pure | eval/xcode-open-file, processes/cut-name, a_held_file_lies_in_a_folder_by_its_name_or_refuses | the kernel's own name for each file has replaced the `lsof` text these three were about |
| f59f326 | fix: match Xcode's open files past an earlier DerivedData component | not-pure | eval/xcode-open-file, a_held_file_lies_in_a_folder_by_its_name_or_refuses | the walk that compared inodes is gone |
| 5e1275f | fix: keep Terraform state; match Xcode's open files by identity | not-pure | artifacts/terraform-state-scan, artifacts/terraform-state-apply, a_folder_in_use_is_found_under_every_spelling | a walk of real trees and the kernel's name for a folder |
| a24a2c7 | fix: refuse incomplete evidence in the 0.10.6 guards | not-pure | a_folder_in_use_is_found_under_every_spelling, liveness/never-answers, caches/brew-entry-repository, trash/incomplete-history | the kernel's answers and repository markers on disk |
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
| d1b2748 | fix(agents): request lsof descriptors in 0.9.8 | not-pure | a_release_a_real_process_executes_is_refused | what a real process has mapped |
| 9d07549 | fix(agents): name every mapping and recheck liveness per release | property | a_held_file_lies_in_a_folder_by_its_name_or_refuses, liveness/unnamed-folder, apply_rechecks_liveness_at_each_release_not_once_per_plan | whether a name lies in a folder can be tested apart from the process timing |
| eb8efdf | fix(agents): never offer a Codex release a process still runs | property | codex_versions_parse_only_canonical_spellings (leading zero); agents/codex-running-release | the canonical-number rule is pure; the running-release check is covered by its planted case |
| cfd066c | fix: reject malformed Codex release versions | property | codex_versions_parse_only_canonical_spellings | pure version grammar |
| 038defe | fix: require Codex release integrity manifest | not-pure | a_tampered_main_executable_is_not_a_vendor_package | SHA-256 digests of real vendor files |
| f1ae56b | fix(simulators): refuse an overflowing disclosure total; prepare 0.9.7 | property | simulator_disclosure_is_the_exact_total_or_absent | pure sum over simctl's JSON; no test at HEAD covered the overflow |
| 2d00795 | fix(liveness): stop refusing when a build tool exits mid-probe; prepare 0.9.6 | covered | liveness/moving-build, liveness/never-answers, liveness/another-users | the decision takes the list and each answer as arguments, so a test tries every way a build can move on |
| d019459 | fix(scan): match what holds the disk on a real low-space Mac; prepare 0.9.5 | not-pure | xcode/non-directory-target, scan_offers_only_real_directories_as_xcode_support_children, apply_refuses_a_non_directory_xcode_support_child | file types of real directory entries |
| 728ec4f | fix(security): close preview execution and unread approval paths; prepare 0.9.4 | property | a_held_file_lies_in_a_folder_by_its_name_or_refuses, netstat_totals_are_exact_or_refused, terminal_sanitization_strips_all_controls_and_bidi; git/signature-program, git/lazy-fetch-transport, sink/rename-no-replace | the held-file rule, netstat width rule, and terminal escaping are pure; the Git and rename hardening is covered by planted cases (incident D-03) |
| d82c8af | fix(safety): the release that required evidence had shipped false evidence | not-pure | `evidence_is_present`, a compile-time assertion | the defect was a vendor fact (where `gh` keeps its cache); only review against vendor sources settles it |
| af8d7b1 | fix(agents): verify every closed-list entry against its vendor's documentation | not-pure | `evidence_is_present`, a compile-time assertion | as d82c8af: evidence truth is a vendor fact, not logic |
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
| 33fe4e2 | fix(docker,tui): unbreak clean docker apply and make installers reachable | covered | `docker/info-only`, `tui/installer-route` | incidents D-01, D-02 |
| 28336a0 | fix(docker): disclose the host-side VM disk image that guest pruning never reclaims | not-pure | allocated_bytes_measures_allocation_not_logical_length | allocated blocks of a sparse file |
| ecbd9c7 | fix(safety,ci): close case-insensitive namespace gaps and gate secret scans | property | repository_and_dependency_names_ignore_case_but_not_suffixes, deletion_validation_refuses_git_metadata_case_variants, apply_rejects_artifact_under_case_variant_node_modules_ancestor | generated casing and ancestor depth, with near-miss suffixes. Secret scans run in CI |
| 09b10a9 | fix: harden cleanup authority and release checks | property | terminal_sanitization_strips_all_controls_and_bidi (also apply_rejects_forged_nested_toolchain_target, human_command_action_escapes_controls_without_changing_json) | terminal escaping is pure; target-shape checks are pinned by unit tests |
| 5f8e505 | fix: harden cleanup authority boundaries | property | docker_builder_name_and_local_host_grammar (also docker_context_must_resolve_to_an_absolute_local_socket) | endpoint and builder-name predicates are pure |
| 2dcca48 | fix: retry concurrent journal creation | not-pure | concurrent_writers_preserve_every_record | two processes creating the journal at once |
| bf07ad0 | fix: avoid unsupported release settings check | docs/ci-only | scripts/tests/release-policy.sh | release workflow |
| 571152f | fix: harden cleanup and release boundaries | not-pure | journal_paths_never_follow_symlinks, rejects_malformed_docker_system_df_output, quarantine_rename_never_replaces_an_occupied_name | symlinks, rotation locks and device boundaries |
| 186856c | fix: repair manual call-to-action | docs/ci-only | `scripts/perf/site.py` | landing page links to the manual |
| 8873811 | fix(docs): repair manual desktop layout | docs/ci-only | `scripts/perf/site.py` | contents and text columns must not overlap |
| 49d3043 | fix(ci): select production beta safely | docs/ci-only | scripts/tests/release-policy.sh | release workflow |
| 15bf6af | fix: fail closed on uncertain cleanup inputs | property | docker_sizes_are_exact_or_refused; rejects_ambiguous_or_out_of_range_docker_sizes | pure size parser |

## Invariant and security-hardening properties

Properties covering uncovered pure safety invariants (`docs/invariants.md`)
and security fixes shipped outside `fix:`-prefixed commits:

| Source | Subject | Property | Scope |
|---|---|---|---|
| `docs/invariants.md` `F7` | `effective_actions` flag gating | `effective_actions_never_widens_or_adds_targets` | upgrades `F7` from `review-only`: `--shred` maps only `Trash -> Shred` (danger >= 9), never adds/widens `Info`/`None`/`Command`, never lowers danger |
| `9cfb9f7` (D-13) | Git `PATH` confinement | `confine_git_path_keeps_only_absolute_entries` | strips relative/empty `PATH` entries, removes `PATH` when none are absolute, preserves absolute entries in order |
| `src/volume.rs` | CLI byte-size grammar | `volume_size_parsing_roundtrips_and_rejects_malformed` | binary/decimal units round-trip without overflow; negative/blank/malformed/overflowing inputs refuse |
| `src/safety.rs` | path normalization & `protect` matching | `clean_path_eliminates_parent_and_current_components` | `clean` removes `.`/`..` and preserves root; `is_config_protected` is invariant to ASCII case and NFC/NFD normalization |
| `src/report.rs` (`A2`) | cryptographic `plan_digest` binding | `plan_digest_detects_any_target_size_danger_or_action_mutation` | deterministic 64-hex SHA-256 that changes on any target path, `(dev, ino, gen)` identity, action, danger, size, or operation mutation |
| `src/free.rs` | least-regret goal selection | `free_least_regret_is_monotone_in_rebuild_cost_and_bounded` | shortest ranked prefix reaching the target, or all candidates on shortfall. A `u128` oracle checks selected and available bytes at saturation. Filtering happens upstream of this property |
| `src/growth.rs` | disk runway & anomaly computation | `growth_runway_is_none_unless_free_space_shrank` | runway requires at least an hour, free space remaining and a loss above one byte per day. Alerts require a baseline and growth of at least 500 MiB and 25%, tested one byte below, at and above the larger threshold |
| `src/ops/project.rs` (`248307d`) | porcelain status header validation | `porcelain_status_requires_nonempty_branch_header_and_valid_entries` | requires non-empty branch description after `## ` and valid NUL-terminated entries; rejects `## \0` and malformed rows |
| `src/ops/leftovers.rs` (`7305e20`) | temporary pack stat byte accounting | `allocated_bytes_from_stat_matches_exact_blocks_or_refuses_overflow` | computes exact allocated bytes from `st_blocks * 512` using checked math; refuses negative counts and `u64` overflow |
| `src/ops/project.rs` (`6ad7bda`, `248307d`) | zero-alloc `TrackedIndex` ancestor union | `tracked_ancestors_union_matches_reference_for_index_and_head` | byte-prefix fast path plus `Path::components()` fallback matches the reference union over index and `HEAD` entries |
| `src/i18n.rs` (`0.24.0`) | locale precedence & BCP-47/POSIX parsing | `locale_detection_precedence_and_normalization` | enforces `DEVTRIM_LANG` > `LC_ALL` > `LC_MESSAGES` > `LANG`, ignores unknown tags, defaults to `en-US` |

## Ten further fixes through `680c8de`

| sha | subject | class | catcher | reason |
|---|---|---|---|---|
| 680c8de | Swiftly with only Xcode selected | not-pure | `toolchains/empty-directory` | D-50. An empty Toolchains directory is valid but a dangling selection still fails. |
| 8964ee9 | JVM argument files and worktree groups | property + not-pure | `started_jar_stops_at_main_class_module_and_option_values`, `eval_worktrees_lists_and_sizes_only_worktrees_that_lead_back_to_their_repository` | option values and checkout identity. Group retries need separate review |
| 8aca5e7 | JVM options, ACLs and Git metadata | property + not-pure | `liveness_started_jar_stops_at_non_option_boundaries`, `worktree_fast_path_rejects_malformed_head_and_missing_git_subdirs` | argument boundaries and incomplete repositories |
| 318dd94 | liveness, ACL fallback and process bounds | not-pure | `processes/unterminated-cmdline`, `path_has_acl_allow_matches_files_dirs_symlinks_and_fails_closed` | kernel responses and filesystem identities |
| 521e9eb | JVM main class and option values | property | `liveness/started-jar-boundary` | D-48 |
| 3c5c193 | bundles, simulator account, renamed Wrapper | not-pure | `agents/claude-bundles`, `simulators/other-home`, `caches/gradle-renamed` | D-45 to D-47 |
| aeac850 | submodules of paused checkouts | not-pure | `project/superproject-keep` | D-44 |
| 909949d | shell process changes and a bare Wrapper jar | not-pure | `liveness/same-id`, `caches/gradle-jar` | D-42 and D-43 |
| 2b74b4b | release from an incomplete ledger | docs/ci-only | `scripts/tests/release-policy.sh` | an unfinished row must stop tagging |
| f7671dc | paused projects, growth and plan binding | property + not-pure | `explain/unreadable-parent`, `growth/read-back`, `project/owner-recheck`, `preview/project-binding` | D-28 to D-31 |

### Branch history included in `ce84a62`

The three pre-squash references below add no extra commits to the count above.

| sha | subject | class | catcher | reason |
|---|---|---|---|---|
| 6ad7bda | fix(git): judge an empty index by the last commit | not-pure + property | `project/empty-index`, `tracked_ancestors_union_matches_reference_for_index_and_head` | Git index/`HEAD` querying is process/repo state; ancestor extraction and union are pure |
| 248307d | fix(git): consult HEAD tree alongside index and harden review findings | not-pure + property | `project/partial-index`, `project/unreadable-last-commit`, `project/unborn-every-ref`, `worktrees/uncounted-commits`, `porcelain_status_requires_nonempty_branch_header_and_valid_entries` | Git queries and worktree state are external; porcelain header parsing is pure |
| 650729c | fix(video): override semver 7.5.3 to 7.8.6 for GHSA-rfgr-cjwv-66j6 | docs/ci-only | `scripts/video-audit.py` | npm lockfile override for video tooling |

### Incidents since `1e2299e`

This list also includes failures fixed in commits with other subjects.
Each ID links the failure to a specific check in `docs/incidents.md`.

| Incidents | Class | Why |
|---|---|---|
| D-20, D-23, D-25, D-27, D-29 | not-pure | permissions, ACLs, volume types and leftover files are state of the filesystem |
| D-21 | property | `mcp_unattended_eligibility_forbids_non_trash_and_high_danger` generates plans; the call itself is mutation-proven by `mcp/trash-only` |
| D-22 | property | `terminal_sanitization_strips_all_controls_and_bidi` covers the escape; that each view calls it is a fact about the source (`desktop/escape-text`) |
| D-24, D-30 | not-pure | Git's index, commits and references, and a repository created between two questions |
| D-26, D-38, D-40 | covered | fixed layouts and labels; each test draws the real screen |
| D-28, D-34, D-36, D-37 | not-pure | folders that cannot be read, and a worker that dies |
| D-31 | property | `plan_digest_detects_any_target_size_danger_or_action_mutation` changes each field, the project included |
| D-32, D-33, D-41 | not-pure | which processes run, and when they are asked; `liveness/moving-build` tries every order of a simulated build |
| D-35 | covered | the text of the suggested commands |
| D-39 | covered | one cursor over one list |

### `0.26.1`–`0.27.0` incidents (`D-42`–`D-49`)

| Incident | Class | Catcher / property | Why |
|---|---|---|---|
| D-42 | model-checked + covered | `formal/ProcessLiveness.tla` (`_MutantDropVersion`), `liveness/same-id` | same-PID `exec` changing process `version` |
| D-43 | not-pure | `caches/gradle-jar`, `eval_gradle_caches_are_kept_while_gradle_runs` | live Gradle process launched via `java -jar` |
| D-44 | model-checked + not-pure | `formal/SuperprojectKeep.tla` (`_MutantIgnoreSubmodule`, `_MutantDropRecheck`), `project/superproject-keep` | `DISK_SPACE_KEEP` on a recording superproject |
| D-45 | property + not-pure | `codex_versions_parse_only_canonical_spellings` (shared by `claude_version`), `agents/claude-bundles` | Claude Code app-bundle layout on disk |
| D-46 | not-pure | `simulators/other-home` | `HOME` mismatch against `xcrun simctl` devices |
| D-47 | not-pure | `caches/gradle-renamed`, `eval_gradle_caches_are_kept_while_gradle_runs` | renamed Wrapper jar content read from disk |
| D-48 | property + mutation-proven | `liveness_started_jar_stops_at_non_option_boundaries`, `liveness/started-jar-boundary` (`started_jar_stops_at_main_class_module_and_option_values`) | pure JVM option-boundary parsing (`started_jar_args`) |
| D-49 | browser regression | `pageload/latepaint.html` | Feed three partial DevTools records before starting Chrome. Every sample must identify the delayed element and the probe must exit 1 for the budget violation. |

Additional `0.27.0` pure properties in `src/properties.rs`: `liveness_is_version_matches_three_part_semver_grammar` and `processes_parse_command_line_roundtrips_and_rejects_short_blocks` (fixed seed `0xB06_F1C5`). Red control for D-48 was captured directly via `started_jar_stops_at_main_class_module_and_option_values` failing on naive `.find("-jar")` (`Some("nonexistent.jar") != None`).

### 0.27.2 incidents

| Incident | Class | Catcher | Why |
|---|---|---|---|
| D-50 | not-pure | `toolchains/empty-directory` | Swiftly creates an empty user Toolchains directory even for Xcode. The CLI must distinguish that state from a dangling link. |

## Historical red evidence

Each property runs 256 cases from the fixed seed `0xB06_F1C5` with no
persistence file. The initial 22 properties passed on the fixed code.
For the corresponding negative controls, the pre-fix logic of each commit
or invariant mutant was put back temporarily in the working tree in isolated
disjoint-function batches (3 initial batches for the original 12 properties;
2 additional disjoint batches for the 10 new properties). In every batch each
mutation sits in a different function, so a failure belongs to one fix or
invariant. Then the tree was restored and `git diff --stat` was checked. The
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
| apply_results_join_each_item_by_its_exact_path | 0c761f8^: join by lossy text | three targets ending `aa`, `0xfe`, `0xff`; only the `0xff` one has a result | the `0xfe` item reported `ok` from the `0xff` record, since both are shown as `U+FFFD` |
| docker_sizes_are_exact_or_refused | `parse_size` at 15bf6af^ (permissive) | `-1B` | a negative size read as a byte count |
| simulator_disclosure_is_the_exact_total_or_absent | f1ae56b^: saturating total | sizes `[18446744073708551615, 1000001]` | disclosure shown with a saturated total |
| effective_actions_never_widens_or_adds_targets | mutant: `effective_actions` widens `Action::Info` alongside `Trash` | `specs = [(false, "0", 0, 1, Info)], shred = true` | `assertion failed: (left == right) left: Shred, right: Info` |
| source_packages_matches_apfs_full_casefold | `is_source_packages` at `ce9f107^` (ASCII case only) | `spelling = "ſourcepackages"` (long s `U+017F`) | `"ſourcepackages" is an APFS SourcePackages spelling but did not match` |
| non_normal_raw_paths_are_always_refused | pre-`ce9f107` absence of `reject_non_normal_raw_path` (`Ok(())`) | `segments = ["a"], absolute = false, damage = InsertCurDir(0)` (`"./a"`) | `non-normal path "./a" was accepted` |
| confine_git_path_keeps_only_absolute_entries | `confine_git_path` at `9cfb9f7^` without `.filter(\|entry\| entry.is_absolute())` | `entries = [Relative("")]` (`PATH=""`) | `assertion failed: (left == right) left: Some(Some("")), right: Some(None)` |
| terminal_sanitization_strips_all_controls_and_bidi | mutant: `escape_for_terminal` raw passthrough (`value.to_string()`) | `mixed = ["\0"], safe_only = []` | `raw control/bidi remained in terminal_safe("\0") -> "\0"` |
| docker_builder_name_and_local_host_grammar | mutant: `is_local_docker_host` without `CurDir`/`ParentDir` check | `socket_segments = ["0"]` (`"unix:///../0"`) | `non-local or non-normal docker host "unix:///../0" was accepted` |
| volume_size_parsing_roundtrips_and_rejects_malformed | mutant: `parse_size` clamps overflow via `u64::try_from(scaled).unwrap_or(u64::MAX)` | `whole = 0, fraction_digits = "", unit = ("", 1)` (`"16777216TiB"` check) | `assertion failed: crate::volume::parse_size("16777216TiB").is_err()` |
| clean_path_eliminates_parent_and_current_components | mutant: `protect_component_matches` without `.nfc()` (raw ASCII case bytes) | `protect_segments = ["Café"], use_nfd_in_protect = false` (`"/nonexistent-devtrim-properties/Cafe\u{301}"`) | `"/nonexistent-devtrim-properties/Cafe\u{301}" failed to match protect entry "/nonexistent-devtrim-properties/Café"` |
| worktree_gitdir_rejects_non_normal_endings | `ends_with_non_normal_component` at `99eb991^` (`/` or `/.` only) | `Path::new(".")` | `assertion failed: crate::worktrees::ends_with_non_normal_component(Path::new("."))` |
| byte_exact_confirm_renderers_are_injective_and_ascii_safe | pre-0.22 `terminal_safe` / space-joined argv (D-22) | `args_a = ["a b"]`, `args_b = ["a", "b"]` / raw RTL `\u{5d0}` | ambiguous space-joined argv collides and raw RTL violates `reads_left_to_right` |
| mcp_unattended_eligibility_forbids_non_trash_and_high_danger | pre-0.21.1 `unattended_eligible` allowing `Action::Command` (D-21) | `danger = 4`, `Action::Command` | command action admitted unattended |
| config_owner_trust_accepts_only_euid_or_root | mutant: trust any non-root UID (D-20 / A-1) | `owner = 502, euid = 501` | foreign account UID trusted |
| porcelain_status_requires_nonempty_branch_header_and_valid_entries | mutant: accept empty `## \0` branch header | `branch = "", records = [], trailing_nul = true` (`[35, 35, 32, 0]`) | `accepted malformed porcelain status` |
| allocated_bytes_from_stat_matches_exact_blocks_or_refuses_overflow | mutant: saturating `blocks * 512` | `blocks = 9223372036854775807` | `Some(u64::MAX) != None` |
| tracked_ancestors_union_matches_reference_for_index_and_head | mutant: `cut.map(\|end\| &entry[..end])` replaced with `Some(entry)` | `{"a/a/a"}` | `{"a/a/a"} != {"a"}` |
| locale_detection_precedence_and_normalization | mutant: drop `DEVTRIM_LANG` from precedence list | `DEVTRIM_LANG = Some("pt-BR")`, rest `None` | `EnUs != PtBr` |

The raw runs are kept outside the tree: `.scratch/props/red1.txt` (batch 1:
036a760, 0a1a9c2, 0e4e8aa, d03e320, cfd066c, 0c761f8, 15bf6af, f1ae56b, 43c0438,
and one for the `lsof` text devtrim no longer reads; 12 of 12 red), `red2.txt` (batch 2: acc53f9, d8d54ba,
728ec4f netstat, eb8efdf; those 4 plus the edge-space property red, the other
7 green) and `red3.txt` (batch 3: b0aa29a; only the edge-space property red).
In batch 2 the edge-space property also fails, because acc53f9^ predates that
rule; batch 3 is the isolating run.

## Fixes since `1e2299e`

| Change | Class | Catcher | Reason |
|---|---|---|---|
| tracked files hidden by a missing or partial Git index (0.24.0) | not-pure | project/empty-index, project/partial-index, project/unreadable-last-commit | what a real `git` lists (incident D-24) |
| settings refused in a busy home folder (0.25.0) | not-pure | safety/config-one-state | two reads of a folder another process changes (incident D-25) |
| Portuguese footer wider than the screen (0.25.0) | covered | every_footer_keeps_how_to_leave_at_the_minimum_size | a fixed set of footers in two languages (incident D-26) |
| one temporary file per failed `growth --record` (0.25.0) | not-pure | growth_snapshots_suggest_and_skill_honor_read_only_contracts | a write that fails in a real folder (incident D-27) |
| Gradle's caches offered while a Wrapper runs (0.26.0) | not-pure | caches/gradle-running-scan, caches/gradle-running-apply | what a real process was started with (incident D-32) |
| project cleanup refused on a busy Mac (0.26.0) | covered | liveness/moving-build, liveness/late-answer | every way a build can move on while it is looked for (incident D-33) |
| layout shifts and language marks on the pages (0.25.0) | docs/ci-only | `scripts/perf/pageload.mjs --slow-flows` | the site and the dashboard's page, no devtrim logic |

## Additional generated checks

- `normalized_roots_match_all_ancestor_checks` compares adjacent path
  deduplication with checking every possible ancestor, including relative
  paths, repeated separators, and sibling names that share a prefix.

- For `0c761f8`, the reference join scans generated events by an independent
  ID. Two paths render identically, two commands share a program, and a
  report-only row can appear anywhere. An earlier success or a later failure
  must never hide the first error for a target.
- For `9d07549`, a held file lies in a folder exactly when its name continues
  the folder's by whole components, and one without a name refuses its own
  volume only. The per-release timing check stays in the process test.
- For `ecbd9c7`, `.GiT` and `Node_Modules` must match while `.GiTignore`
  and `Node_Modules.old` must not. The leaf itself is never its own ancestor.

These additions have no historical red run recorded here. Real filesystem,
process and race checks remain necessary for the 33 `not-pure` rows.

## Limits

- A property is red only against the pre-fix logic as reconstructed. Where
  the function's signature changed since (Docker `parse_size` now returns
  `Result`), the old logic was
  wrapped in today's signature. That proves the property catches the old
  behaviour, not that the old commit compiles with it.
- 256 cases per property from one seed. Green is evidence, not proof, over
  the input space.
