#!/usr/bin/env python3
"""Prove that named safety assertions actually guard what they claim to guard.

A passing test says a boundary held. It does not say the test would notice if
the boundary were removed — devtrim has already shipped an assertion that could
not fail, because its fixture sat under a root retired earlier in the same work
and the scan returned before ever reaching the check under test. Nothing caught
that for several commits.

This gate breaks each guarded branch on a throwaway copy of the source and
requires the *named* assertion to fail. Two properties matter and both are
enforced: the mutant must compile, so a build error is never mistaken for
proof; and the failure must come from the tagged assertion, so an unrelated
refusal cannot stand in for the boundary.

Deliberately a fixed, named set rather than a mutation framework. `cargo-mutants`
reports a mutant as caught when *a* test fails, which is exactly the confusion
this exists to remove, and its cost is unbounded. Review still owns every
assertion these cases do not name.

The mutation stage runs on isolated workers: each further worker starts from
a clone of the built baseline, holds its own source copy and cargo target
directory, and restores the file it mutated before its next case, because
several cases share one replacement site. A worker exception or a case left
without a result is a reported failure, never a pass, and the run finishes
every case before it reports.

Marker names must stay mutually non-prefixing: the check is a substring match,
so `PV evidence/agents` would also accept a failure tagged
`PV evidence/agents-history` and attribute it to the wrong guard.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
from collections import deque
from pathlib import Path

REPOSITORY = Path(__file__).resolve().parents[2]
TOOLCHAIN = re.search(
    r'^channel = "([^"]+)"$', (REPOSITORY / "rust-toolchain.toml").read_text(), re.MULTILINE
).group(1)
# Every mutant recompiles the devtrim crate; a feature-eval mutant also relinks
# the binary and runs it against real fixtures. A case takes about 5 s of a
# hosted arm64 runner and took 18 s of a slow Intel one, so each selected case
# is allowed 25 s. workflow-policy.rb holds the CI job's limit to these two
# numbers, so the table cannot outgrow the job unnoticed.
SECONDS_PER_CASE = 25
# The unmutated build and the baseline tests, paid once however few cases run.
BASELINE_SECONDS = 600
# Unit fixtures can also build and query many real Git repositories. Give
# them the same bounded budget as feature evals; a timeout is never proof.
TEST_TIMEOUT_SECONDS = 120
# Isolated workers in the mutation stage. Each holds its own source copy and
# cargo target directory, so memory and disk, not cores, set the ceiling.
JOBS_CAP = 6

# `crates` holds the workspace member devtrim depends on (`apfs-size`).
# `desktop/src` is here for `tests/desktop_text.rs`, which reads the companion's
# views as text; the companion itself is never built in the copy.
SOURCE_INPUTS = ("src", "tests", "crates", "desktop/src", "Cargo.toml", "Cargo.lock")

# One shared journal opener guards both the journal and its lock; each case
# selects the test for one leaf, so a hardlinked lock and journal stay distinct.
JOURNAL_SINGLE_LINK_GUARD = '''    if metadata.nlink() != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "journal path must have exactly one hard link",
        ));
    }
'''

# The owner check on the same opener; a unit test proves it against a real
# handle on a file another user owns, not mocked metadata.
JOURNAL_OWNER_GUARD = '''    if metadata.uid() != rustix::process::geteuid().as_raw() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "journal path is not owned by the current user",
        ));
    }
'''

# Both guards must permit an existing leaf: disabling only the preflight would
# leave exclusive creation refusing it, hiding whether data preservation holds.
DASHBOARD_OUTPUT_GUARDS = '''    match fs::symlink_metadata(&path) {
        Ok(_) => bail!(
            "output already exists (never overwritten): {}",
            path.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(path),
        Err(error) => {
            Err(error).with_context(|| format!("cannot inspect output {}", path.display()))
        }
    }
}

fn create_output(explicit: Option<&Path>) -> Result<(File, PathBuf)> {
    if let Some(path) = explicit {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
'''
DASHBOARD_OUTPUT_OVERWRITE = DASHBOARD_OUTPUT_GUARDS.replace(
    '''        Ok(_) => bail!(
            "output already exists (never overwritten): {}",
            path.display()
        ),''',
    "        Ok(_) => Ok(path),",
).replace(".create_new(true)", ".create(true).truncate(true)")


class Case:
    """One production branch, the edit that disables it, and the proof."""

    def __init__(
        self,
        name: str,
        relative_path: str,
        before: str,
        after: str,
        tests: tuple[str, ...],
        marker: str,
        target: str = "lib",
        package: str = "devtrim",
    ) -> None:
        self.name = name
        self.relative_path = relative_path
        self.before = before
        self.after = after
        self.tests = tests
        self.marker = marker
        # "lib" selects a unit test; any other value names an integration test
        # file in tests/, whose binary runs the freshly rebuilt devtrim.
        self.target = target
        self.package = package


CASES = (
    Case(
        name="dashboard-preview/inert-roots",
        relative_path="src/dashboard.rs",
        before=r'''        return format!("'{}'", value.replace('\'', "'\\''"));''',
        after=r'''        return format!("\"{value}\"");''',
        tests=("copied_project_preview_preserves_explicit_roots_and_inert_shell_data",),
        marker="PV dashboard-preview/inert-roots",
        target="dashboard",
    ),
    Case(
        name="dashboard/existing-output",
        relative_path="src/dashboard.rs",
        before=DASHBOARD_OUTPUT_GUARDS,
        after=DASHBOARD_OUTPUT_OVERWRITE,
        tests=("existing_output_is_preserved_without_scanning",),
        marker="PV dashboard/existing-output",
        target="dashboard",
    ),
    Case(
        name="dashboard/symlink-output",
        relative_path="src/dashboard.rs",
        before=DASHBOARD_OUTPUT_GUARDS,
        after=DASHBOARD_OUTPUT_OVERWRITE,
        tests=("symlink_output_is_preserved_without_scanning",),
        marker="PV dashboard/symlink-output",
        target="dashboard",
    ),
    Case(
        name="dashboard/apply-flag",
        relative_path="src/app.rs",
        before='Some(cli::Command::Dashboard { .. }) => ("dashboard", false, false, false, false),',
        after='Some(cli::Command::Dashboard { .. }) => ("dashboard", true, false, false, false),',
        tests=("dashboard_mutation_flags_refuse_before_any_work",),
        marker="PV dashboard/mutation-flags",
        target="dashboard",
    ),
    Case(
        name="dashboard/yes-flag",
        relative_path="src/app.rs",
        before='Some(cli::Command::Dashboard { .. }) => ("dashboard", false, false, false, false),',
        after='Some(cli::Command::Dashboard { .. }) => ("dashboard", false, true, false, false),',
        tests=("dashboard_mutation_flags_refuse_before_any_work",),
        marker="PV dashboard/mutation-flags",
        target="dashboard",
    ),
    Case(
        name="dashboard/yolo-flag",
        relative_path="src/app.rs",
        before='Some(cli::Command::Dashboard { .. }) => ("dashboard", false, false, false, false),',
        after='Some(cli::Command::Dashboard { .. }) => ("dashboard", false, false, true, false),',
        tests=("dashboard_mutation_flags_refuse_before_any_work",),
        marker="PV dashboard/mutation-flags",
        target="dashboard",
    ),
    Case(
        name="dashboard/shred-flag",
        relative_path="src/app.rs",
        before='Some(cli::Command::Dashboard { .. }) => ("dashboard", false, false, false, false),',
        after='Some(cli::Command::Dashboard { .. }) => ("dashboard", false, false, false, true),',
        tests=("dashboard_mutation_flags_refuse_before_any_work",),
        marker="PV dashboard/mutation-flags",
        target="dashboard",
    ),
    Case(
        name="liveness/lsof-silent-omission",
        relative_path="src/safety.rs",
        # An lsof exit 0 that leaves a running PID out is trusted again.
        before="        if unreported.is_empty() {\n",
        after="        if unreported.is_empty() || answer.complete {\n",
        tests=("safety::tests::lsof_exit_one_passes_only_when_every_unreported_process_is_gone",),
        marker="PV liveness/lsof-silent-omission",
    ),
    Case(
        name="caches/gradle-repository",
        relative_path="src/ops/caches.rs",
        # A Gradle user home inside a Git repository is judged a Gradle home.
        before="    Ok(super::project::has_git_marker(gradle)?\n",
        after="    Ok(false && super::project::has_git_marker(gradle)?\n",
        tests=("eval_gradle_caches_need_gradle_and_no_repository",),
        marker="PV eval/gradle-authority", target="eval_safety",
    ),
    Case(
        name="caches/install-cache-scan",
        relative_path="src/ops/caches.rs",
        # Without the scan's filter, a cache holding npm's or pnpm's cache
        # folder is offered (apply still refuses it).
        before="        findings.retain(|finding| {\n",
        after="        findings.retain(|finding| true || {\n",
        tests=("eval_no_cache_holds_an_install_cache",),
        marker="PV eval/holds-install-cache", target="eval_safety",
    ),
    Case(
        name="caches/install-cache-apply",
        relative_path="src/ops/caches.rs",
        # Without apply's check, a finding whose target holds an install
        # cache is authorized under every authority.
        before="    if let Some(install) = installs.reached_by(target, finding.authority())? {\n",
        after="    if let Some(install) = installs.reached_by(target, finding.authority())?.filter(|_| false) {\n",
        tests=("ops::caches::tests::a_target_holding_an_install_cache_is_refused_at_apply",),
        marker="PV caches/install-cache-apply",
    ),
    Case(
        name="caches/install-cache-holder",
        relative_path="src/ops/caches.rs",
        # A cache holding pnpm's linked cache (Corepack's, pip's, Homebrew's)
        # is offered, `dlx` inside it.
        before="            if holds || inside {\n",
        after="            if (holds && false) || inside {\n",
        tests=("eval_no_cache_holds_an_install_cache",),
        marker="PV eval/holds-install-cache", target="eval_safety",
    ),
    Case(
        name="caches/install-cache-inside",
        relative_path="src/ops/caches.rs",
        # A GOMODCACHE inside npm's or pnpm's cache, holding Go's layout, is
        # offered and deleted as Go's: `_npx`, `dlx` or pnpm's cache whole.
        before="            if holds || inside {\n",
        after="            if holds || (inside && false) {\n",
        tests=("eval_no_other_owner_claims_npm_or_pnpm_installs",),
        marker="PV eval/go-install-cache", target="eval_safety",
    ),
    Case(
        name="caches/install-cache-identity",
        relative_path="src/ops/caches.rs",
        # Compared by spelling, npm's cache folder created as `~/.NPM` is
        # not `~/.npm`, so a GOMODCACHE in it escapes; identity folds it.
        before="                    .any(|folder| identity(folder).is_ok_and(|id| id == cache_id));\n",
        after="                    .any(|folder| folder == cache.as_path() && identity(folder).is_ok_and(|id| id == cache_id));\n",
        tests=("eval_no_other_owner_claims_npm_or_pnpm_installs",),
        marker="PV eval/go-install-cache", target="eval_safety",
    ),
    Case(
        name="caches/install-cache-link",
        relative_path="src/ops/caches.rs",
        # Walking the spelled `~/.npm` instead of its real folder, a Go module
        # cache holding npm's linked cache is offered whole.
        before="            let holds = real\n",
        after="            let holds = cache\n",
        tests=("eval_a_linked_install_cache_keeps_its_holder",),
        marker="PV eval/install-cache-link", target="eval_safety",
    ),
    Case(
        name="caches/install-cache-reported",
        relative_path="src/ops/caches.rs",
        # Judging npm's default folders alone, a Go module cache holding the
        # cache folder `npm config get cache` reports is offered.
        before="        npm.extend(npm_reported);\n",
        after="        npm.extend(npm_reported.filter(|_| false));\n",
        tests=("eval_no_cache_holds_an_install_cache",),
        marker="PV eval/holds-install-cache", target="eval_safety",
    ),
    Case(
        name="caches/install-cache-xdg",
        relative_path="src/ops/caches.rs",
        # Ignoring `XDG_CACHE_HOME`, a Go module cache holding pnpm's cache
        # there is offered.
        before="                .filter(|xdg| xdg.is_absolute())\n",
        after="                .filter(|xdg| false && xdg.is_absolute())\n",
        tests=("eval_no_cache_holds_an_install_cache",),
        marker="PV eval/holds-install-cache", target="eval_safety",
    ),
    Case(
        name="caches/install-cache-owned",
        relative_path="src/ops/caches.rs",
        # Denying npm's store its place inside npm's own cache folder, the
        # store is never offered.
        before="            .map(|cache| (cache, authority == TargetAuthority::NpmCacheStore));\n",
        after="            .map(|cache| (cache, false));\n",
        tests=("eval_no_cache_holds_an_install_cache",),
        marker="PV eval/owned-install-cache", target="eval_safety",
    ),
    Case(
        name="caches/gradle-layout",
        relative_path="src/ops/caches.rs",
        # A folder that only shares Gradle's name is judged Gradle's cache.
        before="        \"caches\" => real_directory(&path.join(\"modules-2\")),\n",
        after="        \"caches\" => Ok(true),\n",
        tests=("eval_gradle_caches_need_gradle_and_no_repository",),
        marker="PV eval/gradle-authority", target="eval_safety",
    ),
    Case(
        name="sink/trash-permission-repair",
        relative_path="src/ops/mod.rs",
        # A confirmed Trash purge no longer gives a read-only folder its
        # owner's write permission, so a trashed Go module cache stays.
        before="    if writability != Writability::RepairOwned || removable_now(dir, path)? {\n",
        after="    if true {\n",
        tests=("eval_trash_empty_purges_a_read_only_tree_it_owns",),
        marker="PV eval/trash-empty-read-only", target="eval_system",
    ),
    Case(
        name="liveness/current-user-only",
        relative_path="src/safety.rs",
        # The probe counts every user's build processes again, so a root-owned
        # `node` whose directory lsof cannot read refuses every project cleanup.
        before='            .args(["-U", &uid])\n',
        after="",
        tests=("eval_another_users_build_process_does_not_refuse_project_cleanup",),
        marker="PV liveness/current-user-only", target="eval_system",
    ),
    Case(
        name="liveness/repository-identity",
        relative_path="src/ops/project.rs",
        # Liveness compares spellings only, so a root typed through the
        # data-volume firmlink or in another case offers a busy repository.
        before="        cwd.ancestors()\n            .any(|folder| identity_of(folder) == Some(identity))\n",
        after="        cwd.ancestors()\n            .take(0)\n            .any(|folder| identity_of(folder) == Some(identity))\n",
        tests=("eval_build_liveness_matches_the_repository_under_any_spelling",),
        marker="PV eval/busy-repository-spelling", target="eval_safety",
    ),
    Case(
        name="liveness/superproject-build",
        relative_path="src/ops/project.rs",
        # A build working in a superproject no longer keeps its submodules.
        before="                if folder == superproject || identity_of(folder) == Some(identity) {\n                    return true;\n",
        after="                if folder == superproject || identity_of(folder) == Some(identity) {\n                    return false;\n",
        tests=("eval_a_build_in_the_superproject_keeps_its_submodules",),
        marker="PV eval/superproject-build", target="eval_safety",
    ),
    Case(
        name="liveness/superproject-nested-repository",
        relative_path="src/ops/project.rs",
        # A build in a worktree nested in the superproject keeps its submodules.
        before="                if matches!(has_git_marker(folder), Ok(true)) {\n",
        after="                if matches!(has_git_marker(folder), Ok(false)) {\n",
        tests=("eval_a_build_in_the_superproject_keeps_its_submodules",),
        marker="PV eval/superproject-build", target="eval_safety",
    ),
    Case(
        name="protect/built-in-preview",
        relative_path="src/ops/mod.rs",
        # The preview filter checks configured entries only, so a target in a
        # built-in protected folder is offered and then refused at apply.
        before="            crate::safety::is_protected(target, &ctx.home)\n                || crate::safety::is_config_protected(target, &ctx.protect)\n",
        after="            crate::safety::is_config_protected(target, &ctx.protect)\n",
        tests=("ops::tests::a_built_in_protected_target_is_never_previewed",),
        marker="PV protect/built-in-preview",
    ),
    Case(
        name="protect/home-ancestors",
        relative_path="src/safety.rs",
        # Only the home folder itself is protected again, not the folders above it.
        before="    if path_starts_with_ignore_ascii_case(home, path)\n",
        after="    if path_eq_ignore_ascii_case(path, home)\n",
        tests=("safety::tests::folders_above_the_home_folder_are_protected",),
        marker="PV protect/home-ancestors",
    ),
    Case(
        name="protect/unicode-casefold",
        relative_path="src/safety.rs",
        # Reverts protect matching to pre-0.20 NFC + ASCII-only comparison,
        # which misses CafÉ/CafE\u{301} and APFS full-casefold equivalents.
        before="        (Some(actual), Some(expected)) => {\n            fold_protect_component(actual) == fold_protect_component(expected)\n        }\n",
        after="        (Some(actual), Some(expected)) => {\n            use unicode_normalization::UnicodeNormalization;\n            let actual: String = actual.nfc().collect();\n            let expected: String = expected.nfc().collect();\n            actual.as_bytes().eq_ignore_ascii_case(expected.as_bytes())\n        }\n",
        tests=("safety::tests::configured_protect_matches_across_unicode_normalization_forms",),
        marker="PV protect/unicode-casefold",
    ),
    Case(
        name="journal/bounded-error",
        relative_path="src/journal.rs",
        # A result record keeps the whole failure message again, so a long
        # stderr makes it too large to write.
        before="                record.error = Some(error_excerpt(format!(\"{error:#}\")));\n",
        after="                record.error = Some(format!(\"{error:#}\"));\n",
        tests=("journal::tests::a_long_failure_message_is_journaled_as_an_excerpt",),
        marker="PV journal/bounded-error",
    ),
    Case(
        name="tui/modified-key-approval",
        relative_path="src/tui.rs",
        # Keys with Alt, Control or Super count as their letter again, so
        # `ESC y` approves a plan.
        before="        if !modified.is_empty() {\n",
        after="        if false {\n",
        tests=("tui::tests::modified_keys_never_approve_a_plan",),
        marker="PV tui/modified-key-approval",
    ),
    Case(
        name="tui/confirmation-feedback",
        relative_path="src/tui.rs",
        # The popup covers the footer at 64x18, so a mismatch said only there
        # is never seen.
        before="        Line::styled(app.status.as_str(), app.theme.style(Token::Warning)),\n    ]);\n",
        after="    ]);\n",
        tests=("tui::tests::a_mismatch_is_reported_on_the_confirmation_at_the_minimum_size",),
        marker="PV tui/confirmation-feedback",
    ),
    Case(
        name="tui/input-limit",
        relative_path="src/tui.rs",
        before="        if self.input.len() < MAX_CONFIRMATION_INPUT {\n",
        after="        if true {\n",
        tests=("tui::tests::a_typed_answer_stops_at_its_length_limit",),
        marker="PV tui/input-limit",
    ),
    Case(
        name="tui/small-esc",
        relative_path="src/tui.rs",
        before="        KeyCode::Char('q') => Intent::Quit,\n        _ => Intent::None,\n",
        after="        KeyCode::Char('q') | KeyCode::Esc => Intent::Quit,\n        _ => Intent::None,\n",
        tests=("tui::tests::small_terminal_blocks_hidden_confirmation_input",),
        marker="PV tui/small-esc",
    ),
    Case(
        name="tui/outcome-rescan",
        relative_path="src/tui.rs",
        before="                KeyCode::Char('r') => self.operation.map_or(Intent::None, Intent::Load),\n",
        after="                KeyCode::Char('r') if self.screen == Screen::Error => {\n                    self.operation.map_or(Intent::None, Intent::Load)\n                }\n",
        tests=("tui::tests::r_on_the_outcome_scans_again",),
        marker="PV tui/outcome-rescan",
    ),
    Case(
        name="process/hangup",
        relative_path="src/process.rs",
        before="    signal_hook::consts::SIGHUP,\n];\n",
        after="    signal_hook::consts::SIGUSR2,\n];\n",
        tests=("sighup_kills_every_command_a_scan_started_and_exits_129",),
        marker="PV process/interrupt-status", target="cli",
    ),
    Case(
        name="report/quotes-literal",
        relative_path="src/report.rs",
        before="    escape_for_terminal(value, |character| matches!(character, '\\'' | '\"'))\n",
        after="    escape_for_terminal(value, |_| false)\n",
        tests=("report::tests::finding_preserves_json_text_and_escapes_only_for_terminals",),
        marker="PV report/quotes-literal",
    ),
    Case(
        name="tui/row-keeps-effect",
        relative_path="src/tui.rs",
        before="    let room = width.saturating_sub(used + tail_width);\n",
        after="    let room = width.saturating_sub(used);\n",
        tests=("tui::tests::every_result_row_ends_with_its_danger_and_effect_whole",),
        marker="PV tui/row-keeps-effect",
    ),
    Case(
        name="status/health-missing",
        relative_path="src/status.rs",
        before="    if health.missing_inputs.is_empty() {\n",
        after="    if true {\n",
        tests=("status::tests::a_score_never_claims_a_band_over_signals_it_could_not_read",),
        marker="PV status/health-missing",
    ),
    Case(
        name="liveness/no-process-asks-nothing",
        relative_path="src/ops/project.rs",
        # With no build process, a superproject Git cannot read withholds its
        # submodules as an error.
        before="    if process_cwds.is_empty() {\n        return Ok(false);\n    }\n",
        after="",
        tests=("eval_a_superproject_git_failure_is_an_error_not_a_busy_build",),
        marker="PV eval/superproject-failure", target="eval_safety",
    ),
    Case(
        name="liveness/superproject-error",
        relative_path="src/ops/project.rs",
        # A superproject Git cannot read is read as recording the submodule.
        before="        if !records_submodule(&superproject, &submodule)? {\n",
        after="        if !records_submodule(&superproject, &submodule).unwrap_or(true) {\n",
        tests=("eval_a_superproject_git_failure_is_an_error_not_a_busy_build",),
        marker="PV eval/superproject-failure", target="eval_safety",
    ),
    Case(
        name="sink/restored-modes",
        relative_path="src/ops/mod.rs",
        # A refused removal hands back folders whose permissions it repaired.
        before="            .filter(|(dir, _, mode)| rustix::fs::fchmod(dir, *mode).is_err())\n",
        after="            .filter(|(_, _, _)| false)\n",
        tests=("ops::tests::a_refused_removal_restores_the_permissions_it_repaired",),
        marker="PV sink/restored-modes",
    ),
    Case(
        name="trash/unmeasurable-item",
        relative_path="src/ops/mod.rs",
        before="            Err(error) => {\n                unread.push(project::UnreadFolder::new(&path, &error));\n                continue;\n            }\n",
        after="            Err(_) => 0.into(),\n",
        tests=("eval_trash_empty_purges_what_it_can_measure_past_an_unreadable_item",),
        marker="PV eval/trash-empty-unreadable", target="eval_system",
    ),
    Case(
        name="worktrees/common-dir",
        relative_path="src/worktrees.rs",
        before="        Some(found) if found == common => Ok(()),\n",
        after="        Some(_) => Ok(()),\n",
        tests=("eval_worktrees_lists_and_sizes_only_worktrees_that_lead_back_to_their_repository",),
        marker="PV eval/worktrees-common-dir", target="evals",
    ),
    Case(
        name="leftovers/scratch-ignored",
        relative_path="src/ops/leftovers.rs",
        before="    if !project::ignores_path(repository, \".scratch/\")?\n",
        after="    if false\n",
        tests=("eval_leftovers_reports_ignored_scratch_folders_only",),
        marker="PV eval/leftovers-scratch", target="evals",
    ),
    Case(
        name="review013/build-cwd-preview",
        relative_path="src/safety.rs",
        before="        if !path.is_absolute() {\n",
        after="        if path.as_os_str().is_empty() {\n",
        tests=("eval_unreadable_build_cwd_refuses_project_cleanup",),
        marker="PV eval/build-cwd-unreadable", target="eval_system",
    ),
    Case(
        name="review013/build-cwd-apply",
        relative_path="src/safety.rs",
        before="        if !path.is_absolute() {\n",
        after="        if path.as_os_str().is_empty() {\n",
        tests=("eval_build_cwd_that_becomes_unreadable_after_preview_refuses_apply",),
        marker="PV eval/build-cwd-drift", target="eval_system",
    ),
    Case(
        name="review013/trash-complete-owned",
        relative_path="src/ops/mod.rs",
        before="crate::journal::read_complete_history(&ctx.journal_path)",
        after="crate::journal::read_history(&ctx.journal_path, 1000)",
        tests=("eval_trash_owned_identity_beyond_display_limit_across_retained_generations",),
        marker="PV eval/trash-retained-owned", target="eval_safety",
    ),
    Case(
        name="review013/trash-complete-malformed",
        relative_path="src/ops/mod.rs",
        before="crate::journal::read_complete_history(&ctx.journal_path)",
        after="crate::journal::read_history(&ctx.journal_path, 1000)",
        tests=("eval_trash_malformed_retained_record_beyond_display_limit_refuses_everything",),
        marker="PV eval/trash-retained-malformed", target="eval_safety",
    ),
    Case(
        name="review013/trash-complete-budget",
        relative_path="src/journal.rs",
        before="            if total > MAX_COMPLETE_HISTORY_BYTES as u64 {\n",
        after="            if false {\n",
        tests=("eval_trash_retained_snapshot_over_resource_budget_refuses_everything",),
        marker="PV eval/trash-retained-budget", target="eval_safety",
    ),
    Case(
        name="review013/tui-scan-error",
        relative_path="src/tui.rs",
        before="            || self\n                .findings\n                .iter()\n                .any(|finding| finding.scan_error().is_some())\n",
        after="",
        tests=("tui::tests::scan_error_results_preserve_failure_across_every_route",),
        marker="PV tui/scan-error-results",
    ),
    Case(
        name="review013/status-unreadable-layout",
        relative_path="src/status.rs",
        before='        Err(error) => Err(error).context("cannot inspect /System/Volumes/Data"),\n',
        after="        Err(_) => Ok(SystemTool::RootFilesystem),\n",
        tests=("status::tests::disk_layout_selection_fails_closed_except_for_absence",),
        marker="PV status/disk-layout",
    ),
    Case(
        name="review013/status-nondirectory-layout",
        relative_path="src/status.rs",
        before='        Ok(false) => anyhow::bail!("/System/Volumes/Data is not a directory"),\n',
        after="        Ok(false) => Ok(SystemTool::RootFilesystem),\n",
        tests=("status::tests::disk_layout_selection_fails_closed_except_for_absence",),
        marker="PV status/disk-layout",
    ),
    Case(
        name="review013/status-data-failure",
        relative_path="src/status.rs",
        before="        Ok(tool) => read(&mut unavailable, tool, |output| parse_df(&output)),\n",
        after="        Ok(tool) => capture(tool).and_then(|output| parse_df(&output)).ok().or_else(|| read(&mut unavailable, SystemTool::RootFilesystem, |output| parse_df(&output))),\n",
        tests=("eval_status_data_failure_never_uses_sealed_root",),
        marker="PV eval/status-data-failure", target="eval_reports",
    ),
    Case(
        name="review013/artifacts-dependency-root",
        relative_path="src/ops/artifacts.rs",
        before="    if has_node_modules_ancestor(root)\n        || root\n",
        after="    if root\n",
        tests=("eval_project_roots_below_dependency_namespaces_offer_nothing",),
        marker="PV eval/excluded-roots-dependencies", target="evals",
    ),
    Case(
        name="review013/node-modules-dependency-root",
        relative_path="src/ops/node_modules.rs",
        before="    if has_node_modules_ancestor(root)\n        || root\n",
        after="    if root\n",
        tests=("eval_project_roots_below_dependency_namespaces_offer_nothing",),
        marker="PV eval/excluded-roots-dependencies", target="evals",
    ),
    Case(
        name="review013/artifacts-git-root",
        relative_path="src/ops/artifacts.rs",
        before="    if has_node_modules_ancestor(root)\n        || root\n            .components()\n            .any(|component| is_git_metadata_name(component.as_os_str()))\n",
        after="    if has_node_modules_ancestor(root)\n",
        tests=("eval_project_roots_below_git_metadata_offer_nothing",),
        marker="PV eval/excluded-roots-git", target="evals",
    ),
    Case(
        name="review013/node-modules-git-root",
        relative_path="src/ops/node_modules.rs",
        before="    if has_node_modules_ancestor(root)\n        || root\n            .components()\n            .any(|component| is_git_metadata_name(component.as_os_str()))\n",
        after="    if has_node_modules_ancestor(root)\n",
        tests=("eval_project_roots_below_git_metadata_offer_nothing",),
        marker="PV eval/excluded-roots-git", target="evals",
    ),
    Case(
        name="eval/report-leftovers",
        relative_path="src/ops/leftovers.rs",
        before="        && suffix.len() == 6\n",
        after="        && suffix.len() == 7\n",
        tests=("eval_leftovers_reports_exact_hints_and_sizes",),
        marker="PV eval/leftovers-hints", target="eval_reports",
    ),
    Case(
        name="eval/report-history-limit",
        relative_path="src/journal.rs",
        before="    let limit = limit.clamp(1, 1000);\n",
        after="    let limit = limit.max(1000);\n",
        tests=("eval_history_limit_selects_newest_results_across_rotation",),
        marker="PV eval/history-limit", target="eval_reports",
    ),
    Case(
        name="eval/report-status-unavailable",
        relative_path="src/status.rs",
        before="    Ok(if report.unavailable.is_empty() {\n",
        after="    Ok(if true {\n",
        tests=("eval_status_uses_resident_memory_and_names_unavailable_metrics",),
        marker="PV eval/status-unavailable", target="eval_reports",
    ),
    Case(
        name="eval/report-completions",
        relative_path="src/app.rs",
        before='    clap_complete::generate(shell, &mut command, "devtrim", &mut output);\n',
        after="    let _ = (shell, &mut command);\n",
        tests=("eval_generated_docs_expose_commands_and_refuse_json",),
        marker="PV eval/generated-commands", target="eval_reports",
    ),
    Case(
        name="eval/report-manpage",
        relative_path="src/app.rs",
        before="    clap_mangen::Man::new(cli::Cli::command()).render(&mut output)?;\n",
        after="",
        tests=("eval_generated_docs_expose_commands_and_refuse_json",),
        marker="PV eval/generated-commands", target="eval_reports",
    ),
    Case(
        name="eval/report-largest",
        relative_path="src/largest.rs",
        before="    let limit = top.unwrap_or(20).clamp(1, 100);",
        after="    let limit = 100; let _ = top;",
        tests=("eval_largest_ranks_fixture_totals_and_honors_top",),
        marker="PV eval/largest-ranking", target="eval_reports",
    ),
    Case(
        name="eval/report-icloud",
        relative_path="src/ops/icloud.rs",
        before="if logical < 100 * 1024 * 1024 {",
        after="if logical <= 100 * 1024 * 1024 {",
        tests=("eval_icloud_reports_large_logical_files_with_local_allocation",),
        marker="PV eval/icloud-threshold", target="eval_reports",
    ),
    Case(
        name="eval/report-uninstall",
        relative_path="src/uninstall.rs",
        before="    name == identifier\n",
        after="    name.starts_with(identifier)\n",
        tests=("eval_uninstall_attributes_only_exact_bundle_identifier",),
        marker="PV eval/uninstall-identifier", target="eval_reports",
    ),
    Case(
        name="eval/report-scan-summary",
        relative_path="src/report.rs",
        before="const SCAN_LARGEST: usize = 5;",
        after="const SCAN_LARGEST: usize = 6;",
        tests=("eval_scan_human_summarizes_large_categories_and_all_lists_every_target",),
        marker="PV eval/scan-summary", target="eval_reports",
    ),
    Case(
        name="eval/report-scan-all",
        relative_path="src/report.rs",
        before="if all || part.len() <= SCAN_FULL_LISTING {",
        after="if part.len() <= SCAN_FULL_LISTING {",
        tests=("eval_scan_human_summarizes_large_categories_and_all_lists_every_target",),
        marker="PV eval/scan-all", target="eval_reports",
    ),
    Case(
        name="eval/report-status-memory",
        relative_path="src/status.rs",
        before="        .checked_add(wired)\n",
        after="        .checked_add(wired.saturating_add(inactive))\n",
        tests=("eval_status_uses_resident_memory_and_names_unavailable_metrics",),
        marker="PV eval/status-memory", target="eval_reports",
    ),
    Case(
        name="eval/report-analyze-partial",
        relative_path="src/analyze.rs",
        before="    Ok(if errors.is_empty() {\n",
        after="    Ok(if true {\n",
        tests=("eval_analyze_measures_children_and_discloses_partial_lower_bounds",),
        marker="PV eval/analyze-partial", target="eval_reports",
    ),
    Case(
        name="eval/safety-uv-busy",
        relative_path="src/safety.rs",
        before="        match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {\n",
        after="        match Ok::<(), rustix::io::Errno>(()) {\n",
        tests=("eval_busy_uv_cache_is_kept_while_later_caches_are_removed",),
        marker="PV eval/uv-busy", target="eval_safety",
    ),
    Case(
        name="eval/safety-caches-continue",
        relative_path="src/ops/caches.rs",
        before="                outcome.fail(error);\n                continue;\n",
        after="                outcome.fail(error);\n                break;\n",
        tests=("eval_busy_uv_cache_is_kept_while_later_caches_are_removed",),
        marker="PV eval/caches-continue", target="eval_safety",
    ),
    Case(
        name="eval/safety-agents-continue",
        relative_path="src/ops/agents.rs",
        before="                outcome.fail(error);\n                continue;\n",
        after="                outcome.fail(error);\n                break;\n",
        tests=("eval_agents_continues_after_a_cache_holding_a_repository_is_refused",),
        marker="PV eval/agents-continue", target="eval_safety",
    ),
    Case(
        name="eval/safety-journal-preflight",
        relative_path="src/app.rs",
        # The journal is first opened by the sink, after the apply has begun,
        # so a refused journal reports `applied: true`.
        before="    if let Err(error) = crate::journal::check_writable(ctx) {\n",
        after="    if let Err(error) = Ok::<(), anyhow::Error>(()) {\n",
        tests=("eval_an_unwritable_journal_refuses_before_the_apply_starts",),
        marker="PV eval/journal-preflight", target="eval_safety",
    ),
    Case(
        name="eval/unconfirmed-journal-preflight",
        relative_path="src/app.rs",
        # An empty or report-only plan has no confirmation to come after.
        before="    if !actionable && let Err(error) = crate::journal::check_writable(ctx) {\n",
        after="    if !actionable && let Err(error) = Ok::<(), anyhow::Error>(()) {\n",
        tests=("eval_an_unwritable_journal_refuses_a_plan_with_nothing_to_confirm",),
        marker="PV eval/unconfirmed-journal-preflight", target="eval_safety",
    ),
    Case(
        name="eval/trash-journal-preflight",
        relative_path="src/app.rs",
        before="            if let Err(error) = crate::journal::check_writable(&ctx) {\n",
        after="            if let Err(error) = Ok::<(), anyhow::Error>(()) {\n",
        tests=("eval_trash_empty_refuses_an_unwritable_journal_before_the_purge",),
        marker="PV eval/trash-journal-preflight",
        target="eval_safety",
    ),
    Case(
        name="eval/tilde-root",
        relative_path="src/safety.rs",
        # A bare `~` is taken as written again: a relative folder named `~`.
        before='    if value == "~" {\n',
        after="    if false {\n",
        tests=("eval_a_bare_tilde_root_is_the_home_folder_and_is_disclosed",),
        marker="PV eval/tilde-root", target="evals",
    ),
    Case(
        name="eval/home-root-warning",
        relative_path="src/safety.rs",
        # An explicit root holding the home folder is scanned without a word.
        before="                if holds_home(&resolved, home) {\n",
        after="                if false {\n",
        tests=("eval_a_bare_tilde_root_is_the_home_folder_and_is_disclosed",),
        marker="PV eval/home-root-warning", target="evals",
    ),
    Case(
        name="eval/safety-journal-symlink",
        relative_path="src/journal.rs",
        before="            flags | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,\n",
        after="            flags | OFlags::NONBLOCK | OFlags::CLOEXEC,\n",
        tests=("eval_a_symlinked_journal_refuses_apply_without_touching_its_destination",),
        marker="PV eval/journal-symlink", target="eval_safety",
    ),
    Case(
        name="eval/safety-hardlink-journal",
        relative_path="src/journal.rs",
        before=JOURNAL_SINGLE_LINK_GUARD,
        after="",
        tests=("eval_a_hardlinked_journal_refuses_apply_without_touching_the_sentinel",),
        marker="PV eval/journal-hardlink", target="eval_safety",
    ),
    Case(
        name="eval/safety-hardlink-lock",
        relative_path="src/journal.rs",
        before=JOURNAL_SINGLE_LINK_GUARD,
        after="",
        tests=("eval_a_hardlinked_journal_lock_refuses_apply_without_touching_the_sentinel",),
        marker="PV eval/lock-hardlink", target="eval_safety",
    ),
    Case(
        name="journal/foreign-owner",
        relative_path="src/journal.rs",
        before=JOURNAL_OWNER_GUARD,
        after="",
        tests=("journal::tests::the_shared_opener_refuses_a_leaf_another_user_owns",),
        marker="PV journal/foreign-owner",
    ),
    Case(
        name="eval/safety-noninteractive",
        relative_path="src/safety.rs",
        before='                bail!(\n                    "non-interactive run: re-run with -y to confirm danger-{max_danger} operations"\n                )\n',
        after="                return Ok(())\n",
        tests=("eval_noninteractive_apply_requires_explicit_consent",),
        marker="PV eval/noninteractive-consent", target="eval_safety",
    ),
    Case(
        name="eval/safety-build-busy",
        relative_path="src/ops/project.rs",
        before="    if process_cwds.is_empty() {\n        return Ok(false);\n    }\n",
        after="    if true {\n        let _ = (repo, process_cwds, home);\n        return Ok(false);\n    }\n",
        tests=("eval_build_process_liveness_keeps_only_the_busy_repository",),
        marker="PV eval/build-busy", target="eval_safety",
    ),
    Case(
        name="sink/removal-root-device",
        relative_path="src/ops/mod.rs",
        before="    ensure_same_device(actual, parent_device, path)?;\n",
        after="    let _ = (actual, path);\n",
        tests=("ops::tests::both_removal_modes_refuse_a_root_on_a_foreign_parent_device",),
        marker="PV sink/removal-root-device",
    ),
    Case(
        name="agents/history-symlink",
        relative_path="src/ops/agents.rs",
        # Deleting the symlink branch is NOT enough: the file-type check below
        # also rejects a link, so the test would stay green while the branch was
        # gone. The mutation must make a symlink positively eligible.
        before="    if file_type.is_symlink() {\n        return Ok(None);\n    }",
        after="    if file_type.is_symlink() {\n        return Ok(Some((400, 4.into())));\n    }",
        tests=("ops::agents::tests::a_symlinked_history_child_is_refused",),
        marker="PV agents/history-symlink",
    ),
    # The const assertion rejects empty and ASCII-whitespace evidence while
    # compiling, so the only thing the runtime loops can catch is a non-ASCII
    # blank. Each list gets its own case: they are three separate guards, and
    # deleting one loop must not be covered by another list's proof. The whole
    # entry is replaced, because splicing into a multi-line evidence string
    # leaves a dangling literal and the mutant fails to compile.
    Case(
        name='evidence/library-caches',
        relative_path='src/safety.rs',
        before='DeletionEntry {\n        label: "Playwright browser cache",\n        relative: "ms-playwright",\n        evidence: "Playwright\'s own docs describe this as the downloaded browser \\\n                   location, re-created by `npx playwright install`.",\n    },\n',
        after='DeletionEntry {\n        label: "Playwright browser cache",\n        relative: "ms-playwright",\n        evidence: "\\u{a0}",\n    },\n',
        tests=('safety::tests::every_managed_library_cache_carries_evidence',),
        marker="PV evidence/library-caches",
    ),
    Case(
        name='evidence/built-in-caches',
        relative_path='src/ops/caches.rs',
        before='DeletionEntry {\n        label: "huggingface model cache",\n        relative: ".cache/huggingface/hub",\n        evidence: "Model snapshots re-downloaded on next use. Scoped to `hub` \\\n                   so the sibling tokens and settings are never authority.",\n    },\n',
        after='DeletionEntry {\n        label: "huggingface model cache",\n        relative: ".cache/huggingface/hub",\n        evidence: "\\u{a0}",\n    },\n',
        tests=('ops::caches::tests::every_built_in_cache_carries_evidence',),
        marker="PV evidence/built-in-caches",
    ),
    Case(
        name='evidence/agents-regenerable',
        relative_path='src/ops/agents.rs',
        before='DeletionEntry {\n        label: "Claude Code metadata cache",\n        relative: ".claude/cache",\n        evidence: "Vendor-documented: the `.claude` directory reference lists \\\n                   `cache/changelog.md` as refreshed in the background. The \\\n                   observed siblings (`model-catalog/`, `my-closed-issues.json`) \\\n                   are re-fetched the same way.",\n    },\n',
        after='DeletionEntry {\n        label: "Claude Code metadata cache",\n        relative: ".claude/cache",\n        evidence: "\\u{a0}",\n    },\n',
        tests=('ops::agents::tests::every_agent_entry_carries_evidence',),
        marker="PV evidence/agents-regenerable",
    ),
    Case(
        name='evidence/agents-history',
        relative_path='src/ops/agents.rs',
        before='HistoryRoot {\n        label: "Claude Code shell snapshots",\n        relative: ".claude/shell-snapshots",\n        depth: 1,\n        evidence: "Vendor-documented: one snapshot per session, applied by the \\\n                   Bash tool to each command, and swept by Claude Code\'s own \\\n                   `cleanupPeriodDays` retention since v2.1.117 — so age is the \\\n                   vendor\'s own criterion here. Not rewritten if removed \\\n                   mid-session.",\n    },\n',
        after='HistoryRoot {\n        label: "Claude Code shell snapshots",\n        relative: ".claude/shell-snapshots",\n        depth: 1,\n        evidence: "\\u{a0}",\n    },\n',
        tests=('ops::agents::tests::every_agent_entry_carries_evidence',),
        marker="PV evidence/agents-history",
    ),
    Case(
        name="agents/apply-namespace",
        relative_path="src/ops/agents.rs",
        before="                authorize(target, ctx, &extra, release_context, mappings)?;\n",
        after="                let _ = (&extra, release_context, mappings);\n",
        tests=(
            "ops::agents::tests::the_retired_claude_trees_can_never_become_roots_again",
        ),
        marker="PV agents/apply-namespace",
    ),
    Case(
        name="agents/codex-current-executable",
        relative_path="src/ops/agents.rs",
        before='        || !codex_executable(&path.join("bin/codex-code-mode-host"))?\n',
        after="",
        tests=(
            "ops::agents::tests::codex_releases_fail_closed_without_a_valid_current_link_or_install_lock",
        ),
        marker="PV agents/codex-current-executable",
    ),
    # Preview reads each owning repository's activity with git, and git will
    # run programs a hostile `.git/config` names. Each hardening flag closes one
    # path and is proven separately, against a fixture that arms exactly it.
    Case(
        name="git/signature-program",
        relative_path="src/ops/project.rs",
        # Either setting alone suppresses the display, so both go together.
        before='        .args([\n            "-c",\n            "log.showSignature=false",\n            "log",\n            "--no-show-signature",\n            "-1",\n        ])\n',
        after='        .args(["log", "-1"])\n',
        tests=("ops::project::tests::activity_probe_never_runs_a_repository_configured_signature_program",),
        marker="PV git/signature-program",
    ),
    Case(
        name="git/lazy-fetch-transport",
        relative_path="src/ops/project.rs",
        before='            "--no-lazy-fetch",\n',
        after="",
        tests=("ops::project::tests::activity_probe_never_lazily_fetches_through_a_repository_configured_transport",),
        marker="PV git/lazy-fetch-transport",
    ),
    Case(
        name="git/reflog-activity",
        relative_path="src/ops/project.rs",
        before="    if reflog.is_empty() {\n",
        after="    if !reflog.is_empty() || reflog.is_empty() {\n",
        tests=("ops::project::tests::a_fresh_checkout_of_an_old_commit_is_active_not_stale",),
        marker="PV git/reflog-activity",
    ),
    Case(
        name="git/head-commit",
        relative_path="src/ops/project.rs",
        before="        Some(entry) => commit.max(entry),\n",
        after="        Some(entry) => {\n            let _ = commit;\n            entry\n        }\n",
        tests=("ops::project::tests::a_recent_head_commit_counts_even_when_the_reflog_does_not_name_it",),
        marker="PV git/head-commit",
    ),
    Case(
        name="sink/rename-no-replace",
        relative_path="src/ops/mod.rs",
        before="    rustix::fs::renameat_with(dir, from, dir, to, rustix::fs::RenameFlags::NOREPLACE)\n",
        after="    dir.rename(from, dir, to)\n",
        tests=("ops::tests::quarantine_rename_never_replaces_an_occupied_name",),
        marker="PV sink/rename-no-replace",
    ),
    Case(
        name="sink/refused-removal-restored",
        relative_path="src/ops/mod.rs",
        # The sink counts a removal as started before anything is removed, so
        # a refusal at the first entry leaves the target under its quarantine name.
        before="        let mut cleanup = QuarantineCleanup::new();\n",
        after="        let mut cleanup = QuarantineCleanup::Removing;\n",
        tests=("ops::tests::a_removal_refused_before_anything_is_deleted_is_restored",),
        marker="PV sink/refused-removal-restored",
    ),
    Case(
        name="liveness/lsof-escape",
        relative_path="src/safety.rs",
        before="decode_lsof_name(path)?",
        after="path.to_vec()",
        tests=("safety::tests::lsof_cwd_names_are_decoded_or_refused_never_taken_literally",),
        marker="PV liveness/lsof-escape",
    ),
    Case(
        name="liveness/lsof-unreported-running",
        relative_path="src/safety.rs",
        before="unreported.intersection(&running).next()",
        after="None::<&u32>",
        tests=("safety::tests::lsof_exit_one_passes_only_when_every_unreported_process_is_gone",),
        marker="PV liveness/lsof-unreported-running",
    ),
    Case(
        name="liveness/lsof-successor",
        relative_path="src/safety.rs",
        before="    if !answer.complete {\n",
        after="    if false {\n",
        tests=("safety::tests::build_processes_started_during_the_probe_are_judged_until_the_list_settles",),
        marker="PV liveness/lsof-successor",
    ),
    Case(
        name="evidence/agents-codex-releases",
        relative_path="src/ops/agents.rs",
        before='const CODEX_RELEASES: DeletionEntry = DeletionEntry {\n    label: "Codex standalone release",\n    relative: ".codex/packages/standalone/releases",\n    evidence: "Owner source: OpenAI\'s standalone installer at commit \\\n               0a2eb4696c26ac33204bcd255721ab30220a4774 \\\n               (`scripts/install/install.sh`) writes each release to \\\n               `releases/<version>-<target>`, points `current` at one, and \\\n               serializes itself on `install.lock` with macOS `lockf(1)`, \\\n               which is BSD `flock(2)`. It removes only its own `.staging.*` \\\n               directories, never an older release. Observed 2026-09-23: six \\\n               old releases (1.68 GiB) beside `current`; moving them to Trash \\\n               left the current release, sessions, auth and configuration \\\n               working. The vendor does not promise removal is safe while an \\\n               older binary still runs, so a release any process is executing \\\n               is refused.",\n};\n',
        after='const CODEX_RELEASES: DeletionEntry = DeletionEntry {\n    label: "Codex standalone release",\n    relative: ".codex/packages/standalone/releases",\n    evidence: "\\u{a0}",\n};\n',
        tests=("ops::agents::tests::every_agent_entry_carries_evidence",),
        marker="PV evidence/agents-codex-releases",
    ),
    Case(
        name="agents/codex-running-release",
        relative_path="src/ops/agents.rs",
        before="        if executes(&mappings, target)? {\n",
        after="        if false {\n",
        tests=(
            "ops::agents::tests::a_release_a_process_still_executes_is_neither_offered_nor_removed",
        ),
        marker="PV agents/codex-running-release",
    ),
    Case(
        name="liveness/lsof-mapping-names",
        relative_path="src/safety.rs",
        before='    }\n    if awaiting_name {\n        bail!("lsof reported an executable mapping without a name");',
        after='    }\n    if false {\n        bail!("lsof reported an executable mapping without a name");',
        tests=("safety::tests::executable_mappings_refuse_any_mapping_they_cannot_name",),
        marker="PV liveness/lsof-mapping-names",
    ),
    Case(
        name="xcode/non-directory-target",
        relative_path="src/ops/xcode.rs",
        before="if !metadata.file_type().is_dir() {",
        after="if false {",
        tests=("ops::xcode::tests::apply_refuses_a_non_directory_xcode_support_child",),
        marker="PV xcode/non-directory-target",
    ),
    # uv's own empty `.git` is the one nested Git marker the sink tolerates.
    # Each condition of that exception is broken on its own, and the matching
    # shape must then be refused by name; a mutant that tolerated a real
    # worktree pointer, a case variant, an untagged root, or a marker at the
    # wrong depth or in the wrong bucket would otherwise pass unnoticed.
    Case(
        name="sink/uv-marker-empty",
        relative_path="src/ops/mod.rs",
        before="            && metadata.st_size == 0,\n",
        after="            && metadata.st_size >= 0,\n",
        tests=("ops::tests::only_the_exact_uv_marker_shape_is_tolerated",),
        marker="PV sink/uv-marker-nonempty",
    ),
    Case(
        name="sink/uv-marker-spelling",
        relative_path="src/ops/mod.rs",
        before='fn is_uv_source_distribution_marker(dir: &cap_std::fs::Dir, name: &OsStr) -> Result<bool> {\n    if name.as_bytes() != b".git" {\n',
        after='fn is_uv_source_distribution_marker(dir: &cap_std::fs::Dir, name: &OsStr) -> Result<bool> {\n    if !is_git_metadata_name(name) {\n',
        tests=("ops::tests::only_the_exact_uv_marker_shape_is_tolerated",),
        marker="PV sink/uv-marker-case",
    ),
    # Both deletion paths build their marker rules through `MarkerRules::new`,
    # so one reading of the tag serves them both, and one case breaks it.
    Case(
        name="sink/uv-marker-tag",
        relative_path="src/ops/mod.rs",
        before="            uv_exception: markers.uv() && has_cachedir_tag(dir),\n",
        after="            uv_exception: markers.uv(),\n",
        tests=("ops::tests::only_the_exact_uv_marker_shape_is_tolerated",),
        marker="PV sink/uv-marker-untagged: Trash preflight",
    ),
    # A directory or symlink already fails the size test on APFS, so only a
    # zero-length FIFO shows the file-type test doing work of its own.
    Case(
        name="sink/uv-marker-regular-file",
        relative_path="src/ops/mod.rs",
        before="        rustix::fs::FileType::from_raw_mode(metadata.st_mode) == rustix::fs::FileType::RegularFile\n",
        after="        rustix::fs::FileType::from_raw_mode(metadata.st_mode) != rustix::fs::FileType::Directory\n",
        tests=("ops::tests::only_the_exact_uv_marker_shape_is_tolerated",),
        marker="PV sink/uv-marker-special-file",
    ),
    Case(
        name="sink/uv-marker-depth",
        relative_path="src/ops/mod.rs",
        before="    if rules.uv_exception && depth == 1 && uv_bucket {\n",
        after="    if rules.uv_exception && depth >= 1 && uv_bucket {\n",
        tests=("ops::tests::only_the_exact_uv_marker_shape_is_tolerated",),
        marker="PV sink/uv-marker-depth",
    ),
    Case(
        name="sink/uv-marker-bucket",
        relative_path="src/ops/mod.rs",
        before="    if rules.uv_exception && depth == 1 && uv_bucket {\n",
        after="    if rules.uv_exception && depth == 1 && (uv_bucket || !uv_bucket) {\n",
        tests=("ops::tests::only_the_exact_uv_marker_shape_is_tolerated",),
        marker="PV sink/uv-marker-other-bucket",
    ),
    Case(
        name="sink/uv-marker-grant",
        relative_path="src/ops/mod.rs",
        before="            uv_exception: markers.uv() && has_cachedir_tag(dir),\n",
        after="            uv_exception: has_cachedir_tag(dir),\n",
        tests=("ops::tests::a_uv_cache_without_uv_s_lock_keeps_its_marker_refused",),
        marker="PV sink/uv-marker-grant",
    ),
    Case(
        name="sink/uv-grant-root",
        relative_path="src/safety.rs",
        before="        if lock.root != self.path {\n",
        after="        if false {\n",
        tests=("ops::tests::a_uv_lock_grants_only_its_own_root",),
        marker="PV sink/uv-grant-root",
    ),
    Case(
        name="caches/uv-lock",
        relative_path="src/safety.rs",
        before="        match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {\n",
        after="        match Ok::<(), rustix::io::Errno>(()) {\n",
        tests=("ops::caches::tests::uv_cache_is_refused_while_a_uv_process_holds_its_lock",),
        marker="PV caches/uv-lock",
    ),
    Case(
        name="caches/uv-lock-ancestor",
        relative_path="src/safety.rs",
        before="    if resolved != root {\n",
        after="    if false {\n",
        tests=("ops::caches::tests::uv_lock_is_never_created_through_a_symlinked_ancestor",),
        marker="PV caches/ancestor-lock",
    ),
    Case(
        name="project/keep-preview",
        relative_path="src/ops/project.rs",
        # A paused checkout's output is offered like any other.
        before="        Ok(_) => Ok(Some(marker)),\n",
        after="        Ok(_) => Ok(None),\n",
        tests=("project_keep_marker_spares_both_kinds_of_output_without_hiding_other_projects",),
        marker="PV project/keep-preview", target="cli",
    ),
    Case(
        name="project/keep-recheck",
        relative_path="src/ops/project.rs",
        # A checkout paused after the preview still loses its output.
        before="    if let Some(marker) = keep_marker(owner)? {\n",
        after="    if let Some(marker) = keep_marker(owner)?.filter(|_| false) {\n",
        tests=("ops::purge::tests::a_keep_marker_added_after_preflight_spares_each_project_target",),
        marker="PV project/keep-recheck",
    ),
    Case(
        name="project/owner-recheck",
        relative_path="src/ops/project.rs",
        # A checkout created around the target during its last check loses its output.
        before="    if owning_repo(target, home)?.as_deref() != Some(owner) {\n",
        after="    if owning_repo(target, home)?.as_deref() != Some(owner) && false {\n",
        tests=("a_checkout_created_during_the_last_check_keeps_its_output",),
        marker="PV project/owner-recheck", target="cli",
    ),
    Case(
        name="growth/read-back",
        relative_path="src/growth.rs",
        # A history its owner cannot read replaces the one they could.
        before="    openat(dir, STAGING_FILE, read, Mode::empty())\n",
        after="    openat(dir, STAGING_FILE, read | OFlags::WRONLY, Mode::empty())\n",
        tests=("growth_snapshots_suggest_and_skill_honor_read_only_contracts",),
        marker="PV growth/read-back", target="eval_poo_features",
    ),
    # `purge` routes by leaf name and relies on the receiving category to
    # refuse a shape it does not own; the repository in the test is stale, so
    # without this check the misrouted source directory would be deleted.
    Case(
        name="purge/misroute-corroboration",
        relative_path="src/ops/artifacts.rs",
        before="            if artifact_evidence(path)?.is_none() {\n",
        after="            if false {\n",
        tests=("ops::purge::tests::a_misrouted_finding_is_refused_by_the_category_that_receives_it",),
        marker="PV purge/misroute-refused",
    ),
    Case(
        name="trash/continue-past-refusal",
        relative_path="src/ops/mod.rs",
        before="            outcome.fail(error);\n            continue;\n        }\n        outcome.record(finding, format!(\"permanently deleted {}\", finding.label));\n",
        after="            outcome.fail(error);\n            break;\n        }\n        outcome.record(finding, format!(\"permanently deleted {}\", finding.label));\n",
        tests=("ops::tests::a_refused_trash_item_does_not_block_the_rest_of_the_purge",),
        marker="PV trash/continue-past-refusal",
    ),
    Case(
        name="xcode/continue-past-refusal",
        relative_path="src/ops/xcode.rs",
        before="                Err(error) => outcome.fail(error),\n",
        after="                Err(error) => {\n                    outcome.fail(error);\n                    break;\n                }\n",
        tests=("ops::xcode::tests::a_refused_derived_data_folder_does_not_block_the_rest_of_the_plan",),
        marker="PV xcode/continue-past-refusal",
    ),
    Case(
        name="xcode/unreadable-folder",
        relative_path="src/ops/xcode.rs",
        # One folder that cannot be measured fails the whole category again.
        before="                    Err(error) => unread.push(UnreadFolder::new(&path, &error)),\n",
        after="                    Err(error) => return Err(error),\n",
        tests=("eval_an_unreadable_xcode_folder_blocks_only_itself",),
        marker="PV eval/xcode-unreadable",
        target="evals",
    ),
    Case(
        name="tui/selection-plan",
        relative_path="src/tui.rs",
        before="            .filter(|(index, _)| !self.excluded.contains(index))\n",
        after="            .filter(|(index, _)| !self.excluded.contains(index) || true)\n",
        tests=("tui::tests::deselected_findings_never_reach_the_approved_plan",),
        marker="PV tui/selection-plan",
    ),
    Case(
        name="tui/shred-off",
        relative_path="src/tui.rs",
        before="        self.shred\n            || matches!(self.operation, Some(Operation::Clean(_) | Operation::Purge))\n",
        after="        matches!(self.operation, Some(Operation::Clean(_) | Operation::Purge))\n",
        tests=("tui::tests::every_results_footer_fits_the_minimum_width",),
        marker="PV tui/shred-off",
    ),
    # CORE-GIT-1: the dirty count's `git status` reads no repository config,
    # so a filter added while devtrim reads the repository can never run.
    Case(
        name="git/isolated-status",
        relative_path="src/ops/project.rs",
        before="        .arg(isolated_git_dir(&std::env::temp_dir(), sha256)?)\n",
        after="        .arg(&dot_git)\n",
        tests=("eval_worktrees_dirty_count_never_runs_a_filter_added_during_the_probe",),
        marker="PV git/isolated-status", target="evals",
    ),
    Case(
        name="git/probe-parent",
        relative_path="src/ops/project.rs",
        before="            metadata.is_dir() && metadata.uid() == uid && !others_write\n",
        after="            metadata.is_dir() && metadata.uid() == uid\n",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_anything_it_did_not_write_alone",),
        marker="PV git/probe-parent",
    ),
    Case(
        name="process/output-limit",
        relative_path="src/process.rs",
        before="        Ok(_) if bytes.len() as u64 > limit => {\n",
        after="        Ok(_) if false => {\n",
        tests=("process::tests::a_stream_past_its_limit_fails_and_one_at_it_passes",),
        marker="PV process/output-limit",
    ),
    Case(
        name="git/probe-acl",
        relative_path="src/ops/project.rs",
        before="    if listed.stdout.split(|byte| *byte == b'\\n').any(acl_allows) {\n",
        after="    if false {\n",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_anything_it_did_not_write_alone",),
        marker="PV git/probe-acl",
    ),
    Case(
        name="trash/ancestor-mode",
        relative_path="src/ops/mod.rs",
        # Without it an account that can write a folder above the target
        # renames it between the identity check and the path-based Trash move.
        before="        && (!others_write || (!is_parent && sticky));\n",
        after="        && (others_write || !others_write);\n",
        tests=("ops::tests::trash_refuses_a_folder_above_another_account_could_change",),
        marker="PV trash/ancestor-mode",
    ),
    Case(
        name="trash/ancestor-acl",
        relative_path="src/ops/mod.rs",
        before=(
            "    if apfs_size::fd_has_acl_allow(descriptor)\n"
            '        .with_context(|| format!("cannot read the ACLs of {}", folder.display()))?\n'
            "    {\n"
        ),
        after=(
            "    if false\n"
            "        && apfs_size::fd_has_acl_allow(descriptor)\n"
            '            .with_context(|| format!("cannot read the ACLs of {}", folder.display()))?\n'
            "    {\n"
        ),
        tests=("ops::tests::trash_refuses_a_folder_above_another_account_could_change",),
        marker="PV trash/ancestor-acl",
    ),
    Case(
        name="trash/parent-sticky",
        relative_path="src/ops/mod.rs",
        # Without it a `delete` grant on the target lets another account that
        # can write the sticky parent replace the target before the move.
        before="        && (!others_write || (!is_parent && sticky));\n",
        after="        && (!others_write || sticky);\n",
        tests=("ops::tests::trash_refuses_a_folder_above_another_account_could_change",),
        marker="PV trash/parent-sticky",
    ),
    Case(
        name="trash/parent-identity",
        relative_path="src/ops/mod.rs",
        # Without it a chain validated from `/` could resolve to a different
        # directory than the parent descriptor holding the verified leaf.
        before="    if current_identity != expected_parent {\n",
        after="    if false {\n",
        tests=("ops::tests::trash_refuses_a_folder_above_another_account_could_change",),
        marker="PV trash/parent-identity",
    ),
    Case(
        name="git/reused-acl-before-write",
        relative_path="src/ops/project.rs",
        # Without it a reused probe shared by an ACL is written into before the
        # late check refuses it.
        before="        refuse_acl_grants([part.as_path()], &dir)?;\n",
        after="",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_anything_it_did_not_write_alone",),
        marker="PV git/reused-acl-before-write",
    ),
    Case(
        name="git/acl-before-create",
        relative_path="src/ops/project.rs",
        # Reading the chain's ACLs only after the probe exists lets a shared
        # folder hold its parts before the refusal.
        before="    refuse_acl_grants(base.ancestors(), &base)?;\n",
        after="",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_anything_it_did_not_write_alone",),
        marker="PV git/acl-before-create",
    ),
    Case(
        name="git/probe-ownership",
        relative_path="src/ops/project.rs",
        before="        if ignores_ownership(folder)? {\n",
        after="        if false {\n",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_a_volume_that_ignores_ownership",),
        marker="PV git/probe-ownership",
    ),
    Case(
        name="git/damaged-head",
        relative_path="src/ops/project.rs",
        before=" && unborn_branch(worktree)",
        after="",
        tests=("ops::project::tests::worktree_dirty_count_counts_each_path_once_and_refuses_a_damaged_head",),
        marker="PV git/damaged-head",
    ),
    Case(
        name="git/utc-dates",
        relative_path="src/ops/project.rs",
        before='        .env("TZ", "UTC0")\n',
        after="",
        tests=("ops::project::tests::activity_dates_are_read_in_utc_like_the_cutoff",),
        marker="PV git/utc-dates",
    ),
    # Mole V1.56.0 refuses a purge target holding files Git tracks or a
    # `*-keypair.json` (`lib/clean/project.sh`). Scan and apply each check on
    # their own, so each check is proven on its own.
    Case(
        name="project/tracked-files",
        relative_path="src/ops/project.rs",
        before="            .is_some_and(|identities| identities.contains(&(wanted.dev(), wanted.ino()))))\n",
        after="            .is_some_and(|_| false))\n",
        tests=(
            "ops::artifacts::tests::a_tree_its_repository_tracks_is_never_offered_or_removed",
            "ops::node_modules::tests::a_committed_node_modules_is_never_offered_or_removed",
        ),
        marker="PV project/tracked-files",
    ),
    # Trackedness is decided by the volume's identity of each tracked path's
    # ancestor, not by its spelling: comparing spellings instead must lose a
    # case-only rename, a Unicode case rename, and an ASCII alias alike.
    Case(
        name="project/tracked-case-spelling",
        relative_path="src/ops/project.rs",
        before="            .is_some_and(|identities| identities.contains(&(wanted.dev(), wanted.ino()))))\n",
        after="            .is_some_and(|_| self.listed.split(|byte| *byte == 0).any(|entry| std::path::Path::new(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(entry)).starts_with(relative))))\n",
        tests=("ops::artifacts::tests::a_tracked_tree_renamed_only_in_case_is_never_offered",),
        marker="PV project/tracked-case-rename",
    ),
    Case(
        name="project/tracked-unicode-spelling",
        relative_path="src/ops/project.rs",
        before="            .is_some_and(|identities| identities.contains(&(wanted.dev(), wanted.ino()))))\n",
        after="            .is_some_and(|_| self.listed.split(|byte| *byte == 0).any(|entry| std::path::Path::new(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(entry)).starts_with(relative))))\n",
        tests=("ops::artifacts::tests::a_tracked_tree_renamed_only_in_unicode_case_is_never_offered",),
        marker="PV project/tracked-unicode-case",
    ),
    Case(
        name="project/tracked-alias-spelling",
        relative_path="src/ops/project.rs",
        before="            .is_some_and(|identities| identities.contains(&(wanted.dev(), wanted.ino()))))\n",
        after="            .is_some_and(|_| self.listed.split(|byte| *byte == 0).any(|entry| std::path::Path::new(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(entry)).starts_with(relative))))\n",
        tests=("ops::artifacts::tests::a_tracked_tree_renamed_to_an_ascii_alias_is_never_offered",),
        marker="PV project/tracked-ascii-alias",
    ),
    Case(
        name="artifacts/tracked-apply",
        relative_path="src/ops/artifacts.rs",
        before="            if tracks_files_under(&owner, path)? {\n",
        after="            if false && tracks_files_under(&owner, path)? {\n",
        tests=("ops::artifacts::tests::a_tree_its_repository_tracks_is_never_offered_or_removed",),
        marker="PV artifacts/tracked-apply",
    ),
    Case(
        name="node_modules/tracked-apply",
        relative_path="src/ops/node_modules.rs",
        before="            if tracks_files_under(&owner, path)? {\n",
        after="            if false && tracks_files_under(&owner, path)? {\n",
        tests=("ops::node_modules::tests::a_committed_node_modules_is_never_offered_or_removed",),
        marker="PV node_modules/tracked-apply",
    ),
    Case(
        name="artifacts/keypair-scan",
        relative_path="src/ops/artifacts.rs",
        before="                            keypairs_here += 1;\n                            continue;\n",
        after="                            keypairs_here += 1;\n",
        tests=("ops::artifacts::tests::a_tree_holding_a_program_keypair_is_never_offered_or_removed",),
        marker="PV artifacts/keypair-scan",
    ),
    Case(
        name="artifacts/keypair-apply",
        relative_path="src/ops/artifacts.rs",
        before="                Some(Authored::ProgramKeypair(keypair)) => anyhow::bail!(\n",
        after="                Some(Authored::ProgramKeypair(keypair)) if false => anyhow::bail!(\n",
        tests=("ops::artifacts::tests::a_tree_holding_a_program_keypair_is_never_offered_or_removed",),
        marker="PV artifacts/keypair-apply",
    ),
    # The keypair name matches as APFS folds it: a key under a spelling with
    # the Kelvin sign or the long s still opens by its usual name.
    Case(
        name="artifacts/keypair-alias-kelvin",
        relative_path="src/ops/artifacts.rs",
        before="                '\\u{212a}' => 'k',\n",
        after="",
        tests=("ops::artifacts::tests::program_keypair_names_match_the_solana_suffix_as_the_volume_does",),
        marker="PV artifacts/keypair-alias",
    ),
    Case(
        name="artifacts/keypair-alias-long-s",
        relative_path="src/ops/artifacts.rs",
        before="                '\\u{17f}' => 's',\n",
        after="",
        tests=("ops::artifacts::tests::program_keypair_names_match_the_solana_suffix_as_the_volume_does",),
        marker="PV artifacts/keypair-alias",
    ),
    # Mole also refuses a purge target holding a `.git` anywhere inside; the
    # scan skips such a tree and the apply preflight refuses it.
    Case(
        name="artifacts/nested-repository-scan",
        relative_path="src/ops/artifacts.rs",
        before="                            repositories_here += 1;\n                            continue;\n",
        after="                            repositories_here += 1;\n",
        tests=("ops::artifacts::tests::a_tree_holding_a_git_repository_is_never_offered_or_removed",),
        marker="PV artifacts/nested-repository-scan",
    ),
    Case(
        name="artifacts/nested-repository-apply",
        relative_path="src/ops/artifacts.rs",
        before="                Some(Authored::Repository(marker)) => anyhow::bail!(\n",
        after="                Some(Authored::Repository(marker)) if false => anyhow::bail!(\n",
        tests=("ops::artifacts::tests::a_tree_holding_a_git_repository_is_never_offered_or_removed",),
        marker="PV artifacts/nested-repository-apply",
    ),
    # A finding the sink refuses after preflight costs only itself.
    Case(
        name="artifacts/continue-past-refusal",
        relative_path="src/ops/artifacts.rs",
        before="                Err(error) => outcome.fail(error),\n",
        after="                Err(error) => {\n                    outcome.fail(error);\n                    break;\n                }\n",
        tests=("ops::artifacts::tests::a_refused_artifact_does_not_block_the_rest_of_the_plan",),
        marker="PV artifacts/continue-past-refusal",
    ),
    Case(
        name="node_modules/continue-past-refusal",
        relative_path="src/ops/node_modules.rs",
        before="                Err(error) => outcome.fail(error),\n",
        after="                Err(error) => {\n                    outcome.fail(error);\n                    break;\n                }\n",
        tests=("ops::node_modules::tests::a_refused_node_modules_does_not_block_the_rest_of_the_plan",),
        marker="PV node_modules/continue-past-refusal",
    ),
    # A node_modules inside build output (`.next/standalone`, a repository
    # left in a Cargo `target`) belongs to that output: the walk never enters
    # it, the scan refuses one its root lies in, and apply rechecks.
    Case(
        name="node_modules/build-output-walk",
        relative_path="src/ops/node_modules.rs",
        before="            Ok(true) => entries.skip_current_dir(),\n",
        after="            Ok(true) => {}\n",
        tests=("ops::node_modules::tests::a_node_modules_inside_build_output_belongs_to_that_output",),
        marker="PV node_modules/build-output-walk",
    ),
    Case(
        name="node_modules/build-output-scan",
        relative_path="src/ops/node_modules.rs",
        before="                    if build_output_between(&owner, &path)?.is_some() {\n",
        after="                    if false && build_output_between(&owner, &path)?.is_some() {\n",
        tests=("ops::node_modules::tests::a_node_modules_inside_build_output_belongs_to_that_output",),
        marker="PV node_modules/build-output-scan",
    ),
    Case(
        name="node_modules/build-output-apply",
        relative_path="src/ops/node_modules.rs",
        before="            if let Some(output) = build_output_between(&owner, path)? {\n",
        after="            if let Some(output) = build_output_between(&owner, path)?.filter(|_| false) {\n",
        tests=("ops::node_modules::tests::a_node_modules_inside_build_output_belongs_to_that_output",),
        marker="PV node_modules/build-output-apply",
    ),
    # A node_modules is an install only beside the package.json it was
    # installed from: an app bundle's `assets/node_modules` and a packaged
    # tool's `dist/node_modules` have none, and no install recreates them.
    Case(
        name="node_modules/manifest-scan",
        relative_path="src/ops/node_modules.rs",
        before="                    if !has_manifest(&path)? {\n",
        after="                    if false && !has_manifest(&path)? {\n",
        tests=("ops::node_modules::tests::a_node_modules_without_a_manifest_beside_it_is_not_an_install",),
        marker="PV node_modules/manifest-scan",
    ),
    Case(
        name="node_modules/manifest-apply",
        relative_path="src/ops/node_modules.rs",
        before="            if !has_manifest(path)? {\n",
        after="            if false && !has_manifest(path)? {\n",
        tests=("ops::node_modules::tests::a_node_modules_without_a_manifest_beside_it_is_not_an_install",),
        marker="PV node_modules/manifest-apply",
    ),
    # A repository whose checks fail offers nothing, not even a finding judged
    # before the failure; only the repository's error is reported.
    Case(
        name="node_modules/repository-contained",
        relative_path="src/ops/node_modules.rs",
        before="                Err(error) => findings.push(unjudged_finding(\"node_modules\", &owner, &error)),\n",
        after="                Err(error) => {\n                    findings.append(&mut judged);\n                    findings.push(unjudged_finding(\"node_modules\", &owner, &error));\n                }\n",
        tests=("ops::node_modules::tests::a_failing_repository_blocks_only_its_own_findings",),
        marker="PV node_modules/repository-contained",
    ),
    Case(
        name="artifacts/repository-contained",
        relative_path="src/ops/artifacts.rs",
        before="                Err(error) => findings.push(unjudged_finding(\"artifacts\", &owner, &error)),\n",
        after="                Err(error) => {\n                    findings.append(&mut judged);\n                    findings.push(unjudged_finding(\"artifacts\", &owner, &error));\n                }\n",
        tests=("ops::artifacts::tests::an_unreadable_tree_refuses_its_repository_rather_than_offers",),
        marker="PV artifacts/repository-contained",
    ),
    # A folder the walk cannot read is reported, never silently dropped from
    # the plan (CODING_STANDARDS.md S8).
    Case(
        name="node_modules/unread-folders-reported",
        relative_path="src/ops/node_modules.rs",
        before="            findings.push(unread_folders_finding(\"node_modules\", &unread));\n",
        after="            let _ = &unread;\n",
        tests=("ops::node_modules::tests::an_unreadable_folder_is_reported_and_blocks_only_itself",),
        marker="PV node_modules/unread-folders-reported",
    ),
    Case(
        name="artifacts/unread-folders-reported",
        relative_path="src/ops/artifacts.rs",
        before="            findings.push(unread_folders_finding(\"artifacts\", &unread));\n",
        after="            let _ = &unread;\n",
        tests=("ops::artifacts::tests::an_unreadable_folder_is_reported_and_blocks_only_itself",),
        marker="PV artifacts/unread-folders-reported",
    ),
    # Only Git's own unborn state is skipped: HEAD symbolic and resolving to
    # nothing. A HEAD naming a missing commit must keep its error.
    Case(
        name="project/unborn-branch",
        relative_path="src/ops/project.rs",
        before="    git_output(&[\"symbolic-ref\", \"-q\", \"HEAD\"]).is_some_and(|symbolic| symbolic.status.success())\n",
        after="    git_output(&[\"symbolic-ref\", \"-q\", \"HEAD\"]).is_some_and(|symbolic| !symbolic.status.success())\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
        marker="PV project/unborn-branch",
    ),
    Case(
        name="project/unborn-dangling",
        relative_path="src/ops/project.rs",
        before="            .is_some_and(|references| references.status.success() && references.stdout.is_empty())\n",
        after="            .is_some_and(|_| true)\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
        marker="PV project/unborn-dangling",
    ),
    Case(
        name="project/unborn-every-ref",
        relative_path="src/ops/project.rs",
        before="        && git_output(&[\"for-each-ref\"])\n            .is_some_and(|references| references.status.success() && references.stdout.is_empty())\n",
        after="        && git_output(&[\"for-each-ref\", \"--count=1\"]).is_some_and(|references| references.status.success())\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
        marker="PV project/unborn-every-ref",
    ),
    Case(
        name="project/unborn-broken-refs",
        relative_path="src/ops/project.rs",
        before="        && git_output(&[\"refs\", \"verify\"]).is_some_and(|verified| verified.status.success())\n",
        after="        && git_output(&[\"refs\", \"verify\"]).is_some()\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
        marker="PV project/unborn-broken-refs",
    ),
    Case(
        name="node_modules/owner-veto",
        relative_path="src/ops/node_modules.rs",
        before="            groups.remove(&owner);\n",
        after="            let _ = &owner;\n",
        tests=("ops::node_modules::tests::a_failure_after_the_owner_is_known_blocks_the_whole_repository",),
        marker="PV node_modules/owner-veto",
    ),
    Case(
        name="project/unborn-no-commit",
        relative_path="src/ops/project.rs",
        before="            listed.status.success() && listed.stderr.is_empty() && holds_no_commit(&listed.stdout)\n",
        after="            listed.status.success() && listed.stderr.is_empty()\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
        marker="PV project/unborn-no-commit",
    ),
    Case(
        name="project/unborn-complete-listing",
        relative_path="src/ops/project.rs",
        before="            listed.status.success() && listed.stderr.is_empty() && holds_no_commit(&listed.stdout)\n",
        after="            listed.status.success() && holds_no_commit(&listed.stdout)\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
        marker="PV project/unborn-complete-listing",
    ),
    # 0.10.6: the Homebrew split, the three newer names, the Trash identity
    # selection and per-folder DerivedData liveness.
    Case(
        name="caches/brew-clone-scan",
        relative_path="src/ops/caches.rs",
        before="        if file_type.is_dir() && has_git_marker(&entry.path())? {\n",
        after="        if false && file_type.is_dir() && has_git_marker(&entry.path())? {\n",
        tests=("ops::caches::tests::a_homebrew_cache_holding_a_git_clone_is_offered_around_it",),
        marker="PV caches/brew-clone-scan",
    ),
    Case(
        name="caches/brew-entry-apply",
        relative_path="src/ops/caches.rs",
        before="    if metadata.file_type().is_symlink() {\n        return Ok(false);\n    }\n    Ok(!(metadata.is_dir()",
        after="    if false {\n        return Ok(false);\n    }\n    Ok(!(metadata.is_dir()",
        tests=("ops::caches::tests::a_homebrew_cache_holding_a_git_clone_is_offered_around_it",),
        marker="PV caches/brew-entry-apply",
    ),
    Case(
        name="artifacts/newer-names",
        relative_path="src/ops/artifacts.rs",
        before="        Some(\".cxx\") => sibling_evidence(path, &[\"build.gradle\", \"build.gradle.kts\"]),\n",
        after="        Some(\".cxx\") => Ok(Some(\"directory name .cxx\".into())),\n",
        tests=("ops::artifacts::tests::newer_names_are_offered_only_beside_their_owners_file",),
        marker="PV artifacts/newer-names",
    ),
    Case(
        name="trash/only-devtrim-identity",
        relative_path="src/ops/mod.rs",
        before="        let ours = TrashedIdentity::from_metadata(metadata)\n            .zip(crate::journal::EntryChanged::of(metadata))\n            .is_some_and(|entry| moved.contains(&entry));\n",
        after="        let ours = TrashedIdentity::from_metadata(metadata).is_some() || moved.is_empty();\n",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
        marker="PV trash/only-devtrim-identity",
    ),
    Case(
        name="trash/move-provenance",
        relative_path="src/ops/mod.rs",
        # Matching the object alone lets an entry someone else trashed again
        # after devtrim's move stand in for that move.
        before="            .is_some_and(|entry| moved.contains(&entry));\n",
        after="            .is_some_and(|entry| moved.iter().any(|known| known.0 == entry.0));\n",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
        marker="PV trash/move-provenance",
    ),
    Case(
        name="trash/single-link",
        relative_path="src/journal.rs",
        # A hard link shares its status time with every other name of the file.
        before="        (metadata.is_dir() || metadata.nlink() == 1).then(|| Self {\n",
        after="        true.then(|| Self {\n",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
        marker="PV trash/single-link",
    ),
    Case(
        name="trash/entry-time-record",
        relative_path="src/journal.rs",
        # Written unconditionally, the time lands on records the reader refuses.
        before="            changed.filter(|_| result.is_ok() && attempt.identity.is_some());\n",
        after="            changed;\n",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
        marker="PV trash/entry-time-record",
    ),
    Case(
        name="trash/apply-entry",
        relative_path="src/ops/mod.rs",
        # Without the recheck the sink judges the object alone, so an entry
        # restored and trashed again after the preview is removed.
        before="        if found != Some(required) {\n",
        after="        if found.is_none() && found == Some(required) {\n",
        tests=("ops::tests::a_trash_entry_moved_again_after_the_preview_is_refused_at_apply",),
        marker="PV trash/apply-entry",
    ),
    Case(
        name="trash/held-single-link",
        relative_path="src/ops/mod.rs",
        before="        || (kind == rustix::fs::FileType::RegularFile && stat.st_nlink == 1);\n",
        after="        || kind == rustix::fs::FileType::RegularFile;\n",
        tests=("ops::tests::the_held_entry_time_is_kept_only_for_a_folder_or_a_single_link",),
        marker="PV trash/held-single-link",
    ),
    Case(
        name="trash/judged-identity",
        relative_path="src/ops/mod.rs",
        # Dropping the pin lets the finding read its identity again after the
        # item was judged, so a later item at that name takes its place.
        before="        )\n        .with_identity(FileIdentity::from_std_metadata(&metadata));\n",
        after="        );\n",
        tests=("ops::tests::a_trash_item_replaced_after_it_was_judged_is_never_purged",),
        marker="PV trash/judged-identity",
    ),
    Case(
        name="trash/journal-approved-identity",
        relative_path="src/ops/mod.rs",
        before="        .filter(|metadata| finding.identity() == Some(FileIdentity::from_std_metadata(metadata)))\n",
        after="        .filter(|metadata| finding.identity().is_some() || metadata.is_dir())\n",
        tests=("ops::tests::the_sink_journals_no_identity_for_an_item_swapped_in_after_preview",),
        marker="PV trash/journal-approved-identity",
    ),
    Case(
        name="trash/journal-identity",
        relative_path="src/ops/mod.rs",
        before="        .with_trashed_identity(trashed),\n",
        after="        .with_trashed_identity(None.or(trashed.filter(|_| false))),\n",
        tests=("ops::tests::the_sink_journals_the_identity_of_what_it_moves_to_the_trash",),
        marker="PV trash/journal-identity",
    ),
    Case(
        name="xcode/active-open",
        relative_path="src/ops/xcode.rs",
        before="        return Ok(Some(InUse::Open));\n",
        after="        return Ok(None);\n",
        tests=("ops::xcode::tests::while_xcode_runs_only_old_closed_derived_data_is_offered",),
        marker="PV xcode/active-folders",
    ),
    Case(
        name="xcode/active-recent",
        relative_path="src/ops/xcode.rs",
        before="    Ok((newest > cutoff).then_some(InUse::Recent))\n",
        after="    Ok((newest > cutoff).then_some(InUse::Recent).filter(|_| false))\n",
        tests=("ops::xcode::tests::while_xcode_runs_only_old_closed_derived_data_is_offered",),
        marker="PV xcode/active-folders",
    ),
    Case(
        name="xcode/active-apply",
        relative_path="src/ops/xcode.rs",
        before="                            match derived_data_in_use(folder, activity, ctx.active_days)? {\n",
        after="                            match derived_data_in_use(folder, activity, ctx.active_days)?.filter(|_| false) {\n",
        tests=("ops::xcode::tests::while_xcode_runs_only_old_closed_derived_data_is_offered",),
        marker="PV xcode/active-apply",
    ),
    Case(
        name="xcode/active-empty-folder",
        relative_path="src/ops/xcode.rs",
        before="    if newest == std::time::UNIX_EPOCH {\n",
        after="    if false && newest == std::time::UNIX_EPOCH {\n",
        tests=("ops::xcode::tests::scan_skips_derived_data_when_an_xcode_build_is_running_or_unknown",),
        marker="PV xcode/active-empty-folder",
    ),
    # 0.10.6 review round: incomplete history, typed lsof names, the brew
    # entry's two halves and the canonical open-file match.
    Case(
        name="trash/incomplete-history",
        relative_path="src/ops/mod.rs",
        # Complete reads now refuse before the legacy errors-list check.
        # Swallowing that refusal must not look like an empty, healthy history.
        before="crate::journal::read_complete_history(&ctx.journal_path)",
        after="crate::journal::read_complete_history(&ctx.journal_path).or_else(|_| Ok::<_, anyhow::Error>(crate::journal::History { entries: Vec::new(), errors: Vec::new(), truncated: false }))",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
        marker="PV trash/incomplete-history",
    ),
    Case(
        name="liveness/xcode-open-files",
        relative_path="src/safety.rs",
        before="                if !name.starts_with(b\"/\") {\n                    bail!(\n                        \"lsof could not name an open {} file (`{}`), so whether it lies under DerivedData is unknown\",\n",
        after="                if false && !name.starts_with(b\"/\") {\n                    bail!(\n                        \"lsof could not name an open {} file (`{}`), so whether it lies under DerivedData is unknown\",\n",
        tests=("safety::tests::xcode_open_files_are_absolute_names_from_a_complete_listing",),
        marker="PV liveness/xcode-open-files",
    ),
    Case(
        name="caches/brew-entry-repository",
        relative_path="src/ops/caches.rs",
        before="    Ok(!(metadata.is_dir() && has_git_marker(target)?))\n",
        after="    Ok(true)\n",
        tests=("ops::caches::tests::a_homebrew_cache_holding_a_git_clone_is_offered_around_it",),
        marker="PV caches/brew-entry-repository",
    ),
    Case(
        name="caches/brew-entry-direct-child",
        relative_path="src/ops/caches.rs",
        before="    if !is_standard_brew_cache(parent, home) {\n",
        after="    if !is_eligible_owner_cache(\"brew\", parent, home) {\n",
        tests=("ops::caches::tests::a_homebrew_cache_holding_a_git_clone_is_offered_around_it",),
        marker="PV caches/brew-entry-direct-child",
    ),
    Case(
        name="xcode/active-canonical",
        relative_path="src/ops/xcode.rs",
        before="        .any(|file| file.path.starts_with(folder) || file.path.starts_with(&canonical))\n",
        after="        .any(|file| file.path.starts_with(folder) || canonical.as_os_str().is_empty())\n",
        tests=("ops::xcode::tests::an_open_file_is_matched_under_the_folders_real_path",),
        marker="PV xcode/active-canonical",
    ),
    # 0.10.6 final review: Terraform state, lsof's mount fallback, and the
    # open-file match by identity.
    Case(
        name="artifacts/terraform-state-scan",
        relative_path="src/ops/artifacts.rs",
        before="        if is_terraform_state_name(entry.file_name()) {\n",
        after="        if false && is_terraform_state_name(entry.file_name()) {\n",
        tests=("ops::artifacts::tests::a_tree_holding_terraform_state_is_never_offered_or_removed",),
        marker="PV artifacts/terraform-state-scan",
    ),
    Case(
        name="artifacts/terraform-state-apply",
        relative_path="src/ops/artifacts.rs",
        before="                Some(Authored::TerraformState(state)) => anyhow::bail!(\n                    \"refusing {}: it holds the Terraform state {}\",\n                    path.display(),\n                    state.display()\n                ),\n",
        after="                Some(Authored::TerraformState(_)) => {}\n",
        tests=("ops::artifacts::tests::a_tree_holding_terraform_state_is_never_offered_or_removed",),
        marker="PV artifacts/terraform-state-apply",
    ),
    Case(
        name="xcode/active-identity",
        relative_path="src/ops/xcode.rs",
        before="        || held_open_by_identity(folder, &same_volume)?\n",
        after="        || (held_open_by_identity(folder, &same_volume)? && false)\n",
        tests=("ops::xcode::tests::an_open_file_is_matched_by_the_folders_identity",),
        marker="PV xcode/active-identity-spelling",
    ),
    Case(
        name="xcode/active-identity-every-component",
        relative_path="src/ops/xcode.rs",
        before="                Ok(_) => {}\n                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}\n",
        after="                Ok(_) => break,\n                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}\n",
        tests=("ops::xcode::tests::the_identity_match_looks_past_an_earlier_derived_data_component",),
        marker="PV xcode/active-identity-every-component",
    ),
    Case(
        name="xcode/active-mount-fallback",
        relative_path="src/ops/xcode.rs",
        before="                .ends_with(fallback.as_bytes())\n",
        after="                .ends_with(b\"\\0never\")\n",
        tests=("ops::xcode::tests::a_mount_fallback_name_on_the_folders_volume_refuses_the_folder",),
        marker="PV xcode/active-mount-fallback",
    ),
    Case(
        name="liveness/xcode-open-file-device",
        relative_path="src/safety.rs",
        before="                    .and_then(|dev| u64::from_str_radix(dev, 16).ok())\n",
        after="                    .and_then(|dev| u64::from_str_radix(dev, 16).ok())\n                    .or(Some(0))\n",
        tests=("safety::tests::xcode_open_files_are_absolute_names_from_a_complete_listing",),
        marker="PV liveness/xcode-open-files",
    ),
    # A default project folder linked to the home folder or above it would make
    # the whole home or disk a scan root nobody named.
    Case(
        name="roots/default-home-link",
        relative_path="src/safety.rs",
        before="                if holds_home(&root, home) {\n",
        after="                if false && holds_home(&root, home) {\n",
        tests=("safety::tests::default_roots_are_the_conventional_project_folders_that_exist",),
        marker="PV roots/default-home-link",
    ),
    Case(
        name="roots/default-home-identity",
        relative_path="src/safety.rs",
        before="            .is_ok_and(|candidate| (candidate.dev(), candidate.ino()) == identity)\n",
        after="            .is_ok_and(|candidate| false && (candidate.dev(), candidate.ino()) == identity)\n",
        tests=("safety::tests::the_home_folder_is_recognized_under_any_spelling",),
        marker="PV roots/default-home-identity",
    ),
    # Irreplaceable files follow `retain_days`, never the project window, so
    # lowering `active_days` to free build output cannot expose them.
    Case(
        name="agents/retention-window",
        relative_path="src/ops/agents.rs",
        before="history_details(&path, &ctx.home, &extra, ctx.retain_days)",
        after="history_details(&path, &ctx.home, &extra, ctx.active_days)",
        tests=("ops::agents::tests::history_follows_the_retention_window_not_the_project_window",),
        marker="PV agents/retention-window",
    ),
    Case(
        name="installers/retention-window",
        relative_path="src/ops/installers.rs",
        before="installer_details(&path, &ctx.home, ctx.retain_days)",
        after="installer_details(&path, &ctx.home, ctx.active_days)",
        tests=("ops::installers::tests::installers_follow_the_retention_window_not_the_project_window",),
        marker="PV installers/retention-window",
    ),
    Case(
        name="sink/trash-grant-root",
        relative_path="src/safety.rs",
        before="        if self.path.parent() != Some(trash) {\n",
        after="        if false && self.path.parent() != Some(trash) {\n",
        tests=("ops::tests::the_trash_grant_covers_only_items_directly_in_the_trash",),
        marker="PV sink/trash-grant-root",
    ),
    # DerivedData holding SwiftPM package checkouts is cleaned around them:
    # they are Git clones, never offered by the scan nor removed by apply.
    Case(
        name="xcode/package-checkouts-offered",
        relative_path="src/ops/xcode.rs",
        before="        if file_type.is_dir() && !is_source_packages(&entry.file_name()) {\n",
        after="        if file_type.is_dir() {\n",
        tests=("ops::xcode::tests::a_derived_data_folder_holding_package_checkouts_is_cleaned_around_them",),
        marker="PV xcode/package-checkouts-offered",
    ),
    Case(
        name="xcode/package-checkouts-kept",
        relative_path="src/ops/xcode.rs",
        before="    if in_folder && path.file_name().is_some_and(is_source_packages) {\n",
        after="    if false && in_folder && path.file_name().is_some_and(is_source_packages) {\n",
        tests=("ops::xcode::tests::apply_never_removes_the_package_checkouts",),
        marker="PV xcode/package-checkouts-kept",
    ),
    # A DerivedData folder that is itself a repository is never split: its
    # directories are that repository's worktree.
    Case(
        name="xcode/repository-folder-scan",
        relative_path="src/ops/xcode.rs",
        before="    Ok(holds_package_checkouts(folder)? && !has_git_marker(folder)?)\n",
        after="    Ok(holds_package_checkouts(folder)?)\n",
        tests=("ops::xcode::tests::a_derived_data_folder_that_is_a_repository_is_never_split",),
        marker="PV xcode/repository-folder-scan",
    ),
    Case(
        name="xcode/repository-folder-apply",
        relative_path="src/ops/xcode.rs",
        before="    Ok(folder_is_directory && is_package_folder(folder)?)\n",
        after="    Ok(folder_is_directory && holds_package_checkouts(folder)?)\n",
        tests=("ops::xcode::tests::a_derived_data_folder_that_is_a_repository_is_never_split",),
        marker="PV xcode/repository-folder-apply",
    ),
    # Feature evals (tests/evals.rs): each runs the rebuilt binary against a
    # planted fixture, so these prove the black-box assertions can fail.
    Case(
        name="eval/caches-plan",
        relative_path="src/ops/caches.rs",
        # Homebrew's Git clone stops counting, so the whole cache is offered.
        before="        if file_type.is_dir() && has_git_marker(&entry.path())? {\n",
        after="        if file_type.is_dir() && false && has_git_marker(&entry.path())? {\n",
        tests=("eval_clean_caches_removes_every_listed_cache_and_nothing_else",),
        marker="PV eval/caches-plan",
        target="evals",
    ),
    Case(
        name="eval/caches-apply",
        relative_path="src/ops/caches.rs",
        # Apply reports every cache removed while removing none of them.
        before="                apply_filesystem_finding(self.name(), finding, ctx)\n            })()",
        after="                Ok(())\n            })()",
        tests=("eval_clean_caches_removes_every_listed_cache_and_nothing_else",),
        marker="PV eval/caches-apply",
        target="evals",
    ),
    Case(
        name="eval/drift-new-target",
        relative_path="src/app.rs",
        # Apply rescans after consent (same permanent mode, so the mutant can
        # never reach Finder's Trash) instead of consuming the previewed plan.
        before="    let danger = safety::plan_danger(&findings);\n    if let Err(error) = safety::gate(danger, ctx, &findings) {\n        return command_error(operation.name(), false, &findings, ctx, error);\n    }\n",
        after="    let danger = safety::plan_danger(&findings);\n    if let Err(error) = safety::gate(danger, ctx, &findings) {\n        return command_error(operation.name(), false, &findings, ctx, error);\n    }\n    let mut findings = operation.scan(ctx, &ops::project::ScanObservations::default())?;\n    report::effective_actions(&mut findings, cli.shred);\n",
        tests=("eval_apply_ignores_new_targets_and_refuses_swapped_ones_after_preview",),
        marker="PV eval/drift-new-target",
        target="evals",
    ),
    Case(
        name="eval/drift-swapped-target",
        relative_path="src/ops/mod.rs",
        # The sink forgets the preview-time identity: it adopts whatever is
        # at the path now, which disarms both the pre-removal check and the
        # post-quarantine recheck that would otherwise mask this mutant.
        before="    let deletion_device = checked_removal_root(actual, expected, parent_identity.dev, &path)?;",
        after="    let expected = actual;\n    let deletion_device = checked_removal_root(actual, expected, parent_identity.dev, &path)?;",
        tests=("eval_apply_ignores_new_targets_and_refuses_swapped_ones_after_preview",),
        marker="PV eval/drift-swapped-target",
        target="evals",
    ),
    Case(
        name="eval/projects-plan",
        relative_path="src/ops/artifacts.rs",
        # Terraform state no longer keeps its build directory out of the plan.
        before="                        Some(Authored::TerraformState(_)) => {\n                            states_here += 1;\n                            continue;\n",
        after="                        Some(Authored::TerraformState(_)) => {\n                            states_here += 1;\n",
        tests=("eval_clean_artifacts_removes_only_corroborated_stale_output",),
        marker="PV eval/projects-plan",
        target="evals",
    ),
    Case(
        name="eval/projects-apply",
        relative_path="src/ops/node_modules.rs",
        # Apply reports each install removed while removing none.
        before="            match recheck(path).and_then(|()| apply_filesystem_finding(self.name(), finding, ctx)) {",
        after="            match recheck(path) {",
        tests=("eval_clean_node_modules_removes_only_stale_installs",),
        marker="PV eval/projects-apply",
        target="evals",
    ),
    Case(
        name="eval/hostile-repo",
        relative_path="src/ops/project.rs",
        # Git's fsmonitor is no longer disabled; `git ls-files` runs it.
        before="            \"core.fsmonitor=false\",\n",
        after="            \"devtrim.eval-mutant=false\",\n",
        tests=("eval_clean_node_modules_removes_only_stale_installs",),
        marker="PV eval/hostile-repo",
        target="evals",
    ),
    Case(
        name="eval/read-only",
        relative_path="src/journal.rs",
        # Reading history creates devtrim's state folder if it is absent.
        before="    let Some(location) = JournalLocation::open(path, ParentMode::Existing)? else {\n        return Ok(History {",
        after="    let Some(location) = JournalLocation::open(path, ParentMode::Create)? else {\n        return Ok(History {",
        tests=("eval_read_only_commands_and_previews_change_nothing",),
        marker="PV eval/read-only",
        target="evals",
    ),
    Case(
        name="eval/xcode-age",
        relative_path="src/ops/xcode.rs",
        # A build tree touched within the window no longer counts as in use.
        before="    Ok((newest > cutoff).then_some(InUse::Recent))\n",
        after="    Ok((newest > cutoff && false).then_some(InUse::Recent))\n",
        tests=("eval_clean_xcode_removes_only_idle_build_trees_while_xcode_runs",),
        marker="PV eval/xcode-plan",
        target="evals",
    ),
    Case(
        name="eval/xcode-open-file",
        relative_path="src/ops/xcode.rs",
        # A file Xcode holds open no longer keeps its folder. Both checks go:
        # the by-identity one alone would still keep it, masking the mutant.
        before="        .any(|file| file.path.starts_with(folder) || file.path.starts_with(&canonical))\n        || held_open_by_identity(folder, &same_volume)?\n",
        after="        .any(|file| false && (file.path.starts_with(folder) || file.path.starts_with(&canonical)))\n        || (false && held_open_by_identity(folder, &same_volume)?)\n",
        tests=("eval_clean_xcode_removes_only_idle_build_trees_while_xcode_runs",),
        marker="PV eval/xcode-plan",
        target="evals",
    ),
    Case(
        name="eval/windows",
        relative_path="src/safety.rs",
        # Lowering the project window shortens retention with it.
        before="    let retain = retain.map_or(active.max(30), |days| days.max(1));",
        after="    let retain = retain.map_or(active, |days| days.max(1));",
        tests=("eval_the_project_window_never_shortens_retention",),
        marker="PV eval/windows",
        target="evals",
    ),
    Case(
        name="eval/toolchains-drift",
        relative_path="src/ops/toolchains.rs",
        # Apply no longer rechecks that a toolchain is still unreferenced.
        before="    if references.linked.contains(&canonical) {\n        anyhow::bail!(\n            \"toolchain became referenced after preview: {}\",",
        after="    if references.linked.is_empty() {\n        anyhow::bail!(\n            \"toolchain became referenced after preview: {}\",",
        tests=("eval_toolchains_apply_refuses_a_toolchain_referenced_after_preview",),
        marker="PV eval/toolchains-drift",
        target="eval_system",
    ),
    Case(
        name="toolchains/swiftly-scan",
        relative_path="src/ops/toolchains.rs",
        # swiftly's configuration is read but no listed toolchain is kept.
        before="    let mut owned = BTreeMap::new();\n    for version in versions {\n",
        after="    let mut owned = BTreeMap::new();\n    for version in versions.into_iter().take(0) {\n",
        tests=("eval_toolchains_keeps_every_toolchain_swiftly_installed",),
        marker="PV eval/toolchains-swiftly-plan",
        target="eval_system",
    ),
    Case(
        name="toolchains/swiftly-apply",
        relative_path="src/ops/toolchains.rs",
        # Apply no longer refuses a toolchain swiftly lists.
        before="    if let Some(owner) = references.swiftly.get(&(metadata.dev(), metadata.ino())) {\n        anyhow::bail!(",
        after="    if let Some(owner) = references.swiftly.get(&(0, 0)) {\n        anyhow::bail!(",
        tests=("eval_toolchains_apply_refuses_a_toolchain_swiftly_lists_after_preview",),
        marker="PV eval/toolchains-swiftly-drift",
        target="eval_system",
    ),
    Case(
        name="toolchains/swiftly-unparsable",
        relative_path="src/ops/toolchains.rs",
        # A configuration that does not parse reads as swiftly owning nothing.
        before="    let parsed: SwiftlyConfig = serde_json::from_slice(&contents)\n        .with_context(|| format!(\"cannot parse swiftly's configuration {}\", config.display()))?;\n",
        after="    let Ok(parsed) = serde_json::from_slice::<SwiftlyConfig>(&contents) else {\n        return Ok(BTreeMap::new());\n    };\n",
        tests=("eval_clean_toolchains_fails_closed_without_a_verifiable_latest",),
        marker="PV eval/toolchains-closed-plan",
        target="eval_system",
    ),
    Case(
        name="toolchains/swiftly-unmapped",
        relative_path="src/ops/toolchains.rs",
        # A version devtrim cannot name a folder for is skipped instead of refusing.
        before="    anyhow::bail!(\"unrecognized swiftly toolchain version `{version}`\")\n",
        after="    Ok(Vec::new())\n",
        tests=("eval_clean_toolchains_fails_closed_without_a_verifiable_latest",),
        marker="PV eval/toolchains-closed-plan",
        target="eval_system",
    ),
    Case(
        name="eval/installers-drift",
        relative_path="src/ops/installers.rs",
        # Apply no longer rechecks an installer's age.
        before="if installer_details(target, &ctx.home, ctx.retain_days)?.is_none() {",
        after="if false {",
        tests=("eval_installers_apply_refuses_an_archive_modified_after_preview",),
        marker="PV eval/installers-drift",
        target="eval_system",
    ),
    Case(
        name="eval/simulators-recheck",
        relative_path="src/ops/simulators.rs",
        # Apply treats every listed device as still unavailable.
        before="match current.get(udid) {",
        after="match current.get(udid).map(|_| &false) {",
        tests=("eval_simulators_apply_refuses_a_device_that_changed_after_preview",),
        marker="PV eval/simulators-recheck",
        target="eval_system",
    ),
    Case(
        name="agents/codex-homes-scan",
        relative_path="src/ops/agents.rs",
        # A configured Codex home is read but never judged.
        before="    if relative.starts_with(CODEX_PREFIX) {\n",
        after="    if false && relative.starts_with(CODEX_PREFIX) {\n",
        tests=("eval_clean_agents_removes_only_regenerable_caches_and_stale_history",),
        marker="PV eval/agents-plan",
        target="eval_system",
    ),
    Case(
        name="agents/codex-homes-missing",
        relative_path="src/safety.rs",
        # A configured Codex home that does not exist is skipped instead of refused.
        before="        let metadata = std::fs::symlink_metadata(&candidate).with_context(|| {\n            format!(\n                \"codex_homes entry `{entry}` is not an existing directory: {}\",\n                candidate.display()\n            )\n        })?;\n",
        after="        let Ok(metadata) = std::fs::symlink_metadata(&candidate) else {\n            continue;\n        };\n",
        tests=("eval_a_malformed_codex_homes_setting_refuses_the_run",),
        marker="PV eval/codex-homes-closed-plan",
        target="eval_system",
    ),
    Case(
        name="agents/codex-homes-identity",
        relative_path="src/safety.rs",
        # `~/.codex` named through a link is judged a second time.
        before="        if candidate == default || default_identity == Some((metadata.dev(), metadata.ino())) {\n",
        after="        if candidate == default {\n",
        tests=("eval_a_malformed_codex_homes_setting_refuses_the_run",),
        marker="PV eval/codex-homes-closed-plan",
        target="eval_system",
    ),
    Case(
        name="caches/gradle-running-scan",
        relative_path="src/ops/caches.rs",
        # A running Gradle no longer keeps its caches out of the preview.
        before="        Ok(running) if running.is_empty() => {}\n",
        after="        Ok(_) => {}\n",
        tests=("eval_gradle_caches_are_kept_while_gradle_runs",),
        marker="PV eval/gradle-running-scan",
        target="eval_safety",
    ),
    Case(
        name="caches/gradle-running-apply",
        relative_path="src/ops/caches.rs",
        # Apply no longer asks whether Gradle started after the preview.
        before="                        if !running.is_empty() {\n",
        after="                        if running.is_empty() && !running.is_empty() {\n",
        tests=("eval_gradle_caches_are_kept_while_gradle_runs",),
        marker="PV eval/gradle-running-apply",
        target="eval_safety",
    ),
    Case(
        name="sink/read-only-go-cache",
        relative_path="src/ops/mod.rs",
        # The sink no longer refuses a tree with a read-only folder, so a Go
        # module cache is half removed by `clean caches --shred`.
        before="    if writability == Writability::Ignore || removable_now(dir, path)? {\n",
        after="    if true {\n",
        tests=("eval_a_read_only_go_module_cache_is_refused_whole_for_permanent_removal",),
        marker="PV eval/go-read-only",
        target="eval_safety",
    ),
    Case(
        name="caches/go-namespace",
        relative_path="src/ops/caches.rs",
        # Any folder inside the home `go` names becomes a module cache.
        before="    if !(corroborated && inside_home) {\n",
        after="    if !(corroborated || inside_home) {\n",
        tests=("eval_a_folder_without_go_layout_is_never_a_module_cache",),
        marker="PV eval/go-namespace",
        target="eval_safety",
    ),
    Case(
        name="simulators/no-simctl",
        relative_path="src/ops/simulators.rs",
        # Any simctl failure with exit 72 reads as a Mac without Xcode.
        before="    (output.status.code() == Some(72)\n        && stderr.trim_start().starts_with(\n",
        after="    (output.status.code() == Some(72)\n        && !stderr.trim_start().starts_with(\"(\") || stderr.trim_start().starts_with(\n",
        tests=("eval_simulators_without_xcode_is_nothing_to_manage_not_an_error",),
        marker="PV eval/simulators-no-xcode",
        target="eval_system",
    ),
    Case(
        name="eval/docker-volumes",
        relative_path="src/report.rs",
        # The build-cache command prunes volumes instead.
        before="[\"--host\", host, \"builder\", \"prune\", \"-a\", \"-f\"]",
        after="[\"--host\", host, \"volume\", \"prune\", \"-a\", \"-f\"]",
        tests=("eval_clean_docker_prunes_images_and_build_cache_never_volumes",),
        marker="PV eval/docker-plan",
        target="eval_system",
    ),
    Case(
        name="eval/docker-buildx",
        relative_path="src/ops/docker.rs",
        # Non-local buildx endpoints are no longer filtered out.
        before="    let endpoint = node.endpoint.trim();\n    is_local_docker_host(endpoint) || local_contexts.contains_key(endpoint)\n}",
        after="    let _ = (node, local_contexts);\n    true\n}",
        tests=("eval_clean_docker_buildx_prunes_deduplicated_local_builder_and_skips_remote",),
        marker="PV eval/docker-buildx",
        target="eval_system",
    ),
    Case(
        name="eval/docker-down",
        relative_path="src/ops/docker.rs",
        # The daemon-down error stops naming the VM image and its size.
        before="produced{disclosed}\"",
        after="produced\"",
        tests=("eval_docker_daemon_down_names_the_vm_image_and_runs_no_prune",),
        marker="PV eval/docker-down",
        target="eval_system",
    ),
    Case(
        name="eval/optimize-refusal",
        relative_path="src/ops/optimize.rs",
        # Apply without an explicit task is no longer refused.
        before="            if apply {",
        after="            if apply && false {",
        tests=("eval_optimize_runs_exactly_the_selected_fixed_argv",),
        marker="PV eval/optimize-refusal",
        target="eval_system",
    ),
    Case(
        name="eval/trash-git-child",
        relative_path="src/ops/mod.rs",
        # A `.git` child of the Trash is offered like any other.
        before="if is_git_metadata_name(&entry.file_name()) {",
        after="if false {",
        tests=("eval_trash_empty_purges_exactly_the_previewed_direct_children",),
        marker="PV eval/trash-empty-plan",
        target="eval_system",
    ),
    Case(
        name="eval/trash-continue",
        relative_path="src/ops/mod.rs",
        # One refused Trash item stops every item after it.
        before="            outcome.fail(error);\n            continue;\n        }\n        outcome.record(finding, format!(\"permanently deleted {}\", finding.label));",
        after="            outcome.fail(error);\n            break;\n        }\n        outcome.record(finding, format!(\"permanently deleted {}\", finding.label));",
        tests=("eval_trash_empty_continues_past_an_item_holding_a_repository",),
        marker="PV eval/trash-empty-continue",
        target="eval_system",
    ),
    Case(
        name="eval/trash-only-devtrim",
        relative_path="src/ops/mod.rs",
        # Matching the object alone lets an entry trashed again after
        # devtrim's move stand in for it. (A failed or interrupted move
        # carries no entry time, which the writer and the reader both enforce,
        # so the status filter beside it is no longer observable here.)
        before="            .is_some_and(|entry| moved.contains(&entry));\n",
        after="            .is_some_and(|entry| moved.iter().any(|known| known.0 == entry.0));\n",
        tests=("eval_trash_empty_only_devtrim_selects_only_journaled_identities",),
        marker="PV eval/trash-only-plan",
        target="eval_system",
    ),
    Case(
        name="eval/trash-only-apply",
        relative_path="src/app.rs",
        # Without the refusal a narrowed purge acts on journal evidence that
        # cannot prove the move was devtrim's.
        before="            if only_devtrim {\n                return command_error(\n",
        after="            if false {\n                return command_error(\n",
        tests=("eval_trash_empty_only_devtrim_selects_only_journaled_identities",),
        marker="PV eval/trash-only-apply",
        target="eval_system",
    ),
    Case(
        name="eval/flags",
        relative_path="src/app.rs",
        # trash-empty accepts the permanent-deletion flag instead of rejecting it.
        before="Some(cli::Command::TrashEmpty { .. }) => (\"trash-empty\", true, true, true, false),",
        after="Some(cli::Command::TrashEmpty { .. }) => (\"trash-empty\", true, true, true, true),",
        tests=("eval_commands_reject_flags_they_cannot_honor_and_change_nothing",),
        marker="PV eval/flags-reject",
        target="eval_system",
    ),
    Case(
        name="eval/home-repo",
        relative_path="src/ops/project.rs",
        # A repository at or above the home folder owns the projects below it.
        before="    nearest.filter(|repo| !crate::safety::holds_home(repo, home))\n",
        after="    let _ = home;\n    nearest\n",
        tests=("eval_a_home_folder_repository_never_owns_the_projects_under_it",),
        marker="PV eval/home-repo",
        target="evals",
    ),
    Case(
        name="eval/apply-recheck-node-modules",
        relative_path="src/ops/node_modules.rs",
        # Only the preflight judges a finding; the removals that follow it
        # no longer recheck, so a repository active by then loses its output.
        before="            match recheck(path).and_then(|()| apply_filesystem_finding(self.name(), finding, ctx)) {",
        after="            match apply_filesystem_finding(self.name(), finding, ctx) {",
        tests=("eval_a_repository_that_becomes_active_during_apply_keeps_its_dependencies",),
        marker="PV eval/apply-recheck",
        target="evals",
    ),
    Case(
        name="eval/apply-recheck-artifacts",
        relative_path="src/ops/artifacts.rs",
        # Only the preflight judges a finding; the removals that follow it
        # no longer recheck, so a repository active by then loses its output.
        before="            match recheck(path).and_then(|()| apply_filesystem_finding(self.name(), finding, ctx)) {",
        after="            match apply_filesystem_finding(self.name(), finding, ctx) {",
        tests=("eval_a_repository_that_becomes_active_during_apply_keeps_its_build_output",),
        marker="PV eval/apply-recheck",
        target="evals",
    ),
    Case(
        name="eval/write-ahead",
        relative_path="src/journal.rs",
        # A failed attempt record no longer stops the mutation it precedes.
        before="    append_at(&location, &record)\n        .with_context(|| format!(\"cannot write apply journal: {}\", ctx.journal_path.display()))?;\n    if let Some(monitor) = ctx.apply_monitor() {",
        after="    let _ = append_at(&location, &record);\n    if let Some(monitor) = ctx.apply_monitor() {",
        # The apply's journal preflight refuses an unwritable journal first,
        # so the attempt record's own refusal is reached by its unit test.
        tests=("journal::tests::an_attempt_that_cannot_be_journaled_is_an_error",),
        marker="PV eval/write-ahead",
    ),
    # A command that never answers must be killed and reported as a timeout,
    # and a liveness probe that never answers must refuse, not read as exit 1.
    Case(
        name="process/command-timeout",
        relative_path="src/process.rs",
        before="                Ok(None) if Instant::now() >= deadline => {\n",
        after="                Ok(None) if false => {\n",
        tests=("process::tests::a_hung_command_is_killed_reaped_and_reported_as_a_timeout",),
        marker="PV process/timeout",
    ),
    Case(
        name="sink/trash-no-finder",
        relative_path="src/ops/mod.rs",
        before="    context.set_delete_method(DeleteMethod::NsFileManager);\n",
        after="    context.set_delete_method(DeleteMethod::Finder);\n",
        tests=("ops::tests::the_trash_move_uses_nsfilemanager_never_finder",),
        marker="PV sink/trash-no-finder",
    ),
    Case(
        name="caches/unreadable-cache",
        relative_path="src/ops/caches.rs",
        before='        if !unread.is_empty() {\n            findings.push(unread_folders_finding("caches", &unread));\n        }\n        Ok(findings)',
        after='        if !unread.is_empty() {\n            anyhow::bail!("unreadable cache");\n        }\n        Ok(findings)',
        tests=("one_unreadable_cache_does_not_fail_the_caches_category",),
        marker="PV caches/unreadable-cache",
        target="cli",
    ),
    # 0.18.0: npm and pnpm offer only what their own clean commands remove
    # (Mole I-11); a running npx or `pnpm dlx` tool loads the installs beside it.
    Case(
        name="caches/npm-store-name",
        relative_path="src/ops/caches.rs",
        before="    target.file_name() == Some(OsStr::new(NPM_STORE)) && target.parent() == Some(root)\n",
        after="    target.parent() == Some(root)\n",
        tests=("ops::caches::tests::the_npm_store_is_only_the_reported_roots_cacache",),
        marker="PV caches/npm-store-name",
    ),
    Case(
        name="caches/npm-store-root",
        relative_path="src/ops/caches.rs",
        before="    target.file_name() == Some(OsStr::new(NPM_STORE)) && target.parent() == Some(root)\n",
        after="    target.file_name() == Some(OsStr::new(NPM_STORE)) && !root.as_os_str().is_empty()\n",
        tests=("ops::caches::tests::the_npm_store_is_only_the_reported_roots_cacache",),
        marker="PV caches/npm-store-root",
    ),
    Case(
        name="eval/caches-npm-root",
        relative_path="src/ops/caches.rs",
        # Apply trusts the root the preview saw instead of asking npm again.
        before="                .is_some_and(|root| is_npm_store(target, &root))\n",
        after="                .is_some_and(|_| target.parent().is_some_and(|root| is_npm_store(target, root)))\n",
        tests=("eval_clean_caches_refuses_a_store_npm_no_longer_reports",),
        marker="PV eval/caches-npm-root",
        target="evals",
    ),
    Case(
        name="caches/pnpm-legacy-version",
        relative_path="src/ops/caches.rs",
        # `metadata-v.` and `metadata-v1..3` pass as legacy metadata names.
        before="                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))\n",
        after="                .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))\n",
        tests=("eval_clean_caches_removes_every_listed_cache_and_nothing_else",),
        marker="PV eval/caches-plan",
        target="evals",
    ),
    Case(
        name="caches/pnpm-metadata-name",
        relative_path="src/ops/caches.rs",
        before="    let shaped = if parent == cache {\n        is_pnpm_metadata_name(name, false)\n",
        after="    let shaped = if parent == cache {\n        true\n",
        tests=("ops::caches::tests::dlx_installs_are_refused_at_apply",),
        marker="PV caches/pnpm-metadata-name",
    ),
    Case(
        name="caches/pnpm-whole",
        relative_path="src/ops/caches.rs",
        before="        .filter(|entry| entry.relative != crate::safety::PNPM_CACHE)\n",
        after="",
        tests=("ops::caches::tests::dlx_installs_are_refused_at_apply",),
        marker="PV caches/pnpm-whole",
    ),
    Case(
        name="liveness/agent-processes",
        relative_path="src/safety.rs",
        before='const BUILD_PROCESS_PATTERN: &str = "node|npm|pnpm|yarn|bun|deno|cargo|rustc|go|python|python3|Python|gradle|java|xcodebuild|swift|swiftc|swift-package|swift-build|swift-frontend|make|ninja|cmake|codex|claude|rust-analyzer|[0-9]+\\\\.[0-9]+\\\\.[0-9]+(-[0-9A-Za-z-]+(\\\\.[0-9A-Za-z-]+)*)?";' + "\n",
        after='const BUILD_PROCESS_PATTERN: &str = "node|npm|pnpm|yarn|bun|deno|cargo|rustc|go|python|python3|Python|gradle|java|xcodebuild|swift|swiftc|swift-package|swift-build|swift-frontend|make|ninja|cmake";' + "\n",
        tests=("safety::tests::coding_agents_protect_the_repository_holding_their_working_directory",),
        marker="PV liveness/agent-processes",
    ),
    Case(
        name="liveness/agent-prerelease",
        relative_path="src/safety.rs",
        before='const BUILD_PROCESS_PATTERN: &str = "node|npm|pnpm|yarn|bun|deno|cargo|rustc|go|python|python3|Python|gradle|java|xcodebuild|swift|swiftc|swift-package|swift-build|swift-frontend|make|ninja|cmake|codex|claude|rust-analyzer|[0-9]+\\\\.[0-9]+\\\\.[0-9]+(-[0-9A-Za-z-]+(\\\\.[0-9A-Za-z-]+)*)?";' + "\n",
        after='const BUILD_PROCESS_PATTERN: &str = "node|npm|pnpm|yarn|bun|deno|cargo|rustc|go|python|python3|Python|gradle|java|xcodebuild|swift|swiftc|swift-package|swift-build|swift-frontend|make|ninja|cmake|codex|claude|rust-analyzer|[0-9]+\\\\.[0-9]+\\\\.[0-9]+";' + "\n",
        tests=("safety::tests::coding_agents_protect_the_repository_holding_their_working_directory",),
        marker="PV liveness/agent-prerelease",
    ),
    Case(
        name="process/descendants",
        relative_path="src/process.rs",
        before="    if let Some(group) = group {\n        rustix::process::kill_process_group(group, rustix::process::Signal::KILL).ok();\n    }\n",
        after="    if let Some(group) = group {\n        let _ = group;\n    }\n",
        tests=("process::tests::a_timed_out_command_takes_its_descendants_with_it",),
        marker="PV process/descendants",
    ),
    # The interrupt must exit without waiting on anything outside devtrim: a
    # message written to a full, unread stderr stalled it while the run went on.
    Case(
        name="process/interrupt-prompt",
        relative_path="src/process.rs",
        before="    registry.kill_all();\n    // The lock stays held",
        after="    registry.kill_all();\n    io::Write::write_all(&mut io::stderr(), b\"interrupted\\n\").ok();\n    // The lock stays held",
        tests=("an_interrupt_with_a_full_unread_stderr_still_exits_promptly_and_stops_deleting",),
        marker="PV process/interrupt-prompt",
        target="cli",
    ),
    # An interrupted devtrim must kill every command it started, and must
    # never signal a group whose leader was already reaped.
    Case(
        name="process/interrupt-kill",
        relative_path="src/process.rs",
        before="            if let Some(group) = rustix::process::Pid::from_raw(*group) {\n                rustix::process::kill_process_group(group, rustix::process::Signal::KILL).ok();\n            }\n",
        after="            let _ = group;\n",
        tests=(
            "sigint_kills_every_command_a_scan_started_and_exits_130",
            "sigterm_kills_every_command_a_scan_started_and_exits_143",
            "an_interrupted_apply_kills_the_prune_and_leaves_an_interrupted_journal_entry",
        ),
        marker="PV process/interrupt-kill",
        target="cli",
    ),
    Case(
        name="process/unregister",
        relative_path="src/process.rs",
        before="        let _ = registry.unregister(group);\n",
        after="        let _ = group;\n",
        tests=("process::tests::a_command_is_registered_while_it_runs_and_unregistered_once_reaped",),
        marker="PV process/unregister",
    ),
    Case(
        name="liveness/probe-timeout",
        relative_path="src/safety.rs",
        before="    let output = probe_output(command, limit, probe)?;\n    parse_pgrep_pids(&output.stdout, output.status.code())\n",
        after="    let Ok(output) = probe_output(command, limit, probe) else {\n        return Ok(Vec::new());\n    };\n    parse_pgrep_pids(&output.stdout, output.status.code())\n",
        tests=("safety::tests::a_probe_that_cannot_finish_refuses_instead_of_reporting_nothing_running",),
        marker="PV liveness/probe-timeout",
    ),
    # A pnpm install is APFS clones of a store outside it: its lower bound is
    # the clones' private bytes, not the allocated blocks the size counts. A
    # clone carries APFS's sharing flag, so the bulk walk defers it and reads
    # its private size again, by identity, in `BulkMode::Full`.
    Case(
        name="size/clone-private",
        relative_path="src/safety.rs",
        before="                    usage.add_private(entry.private);",
        after="                    usage.add_private(Some(entry.allocated));",
        tests=("safety::tests::a_clone_of_a_file_outside_the_tree_frees_at_least_its_private_bytes",),
        marker="PV size/clone-private",
    ),
    # A snapshot keeps every block older than it, which the private size
    # leaves out: trusting it there would report a lower bound that is not one.
    Case(
        name="size/snapshot-fallback",
        relative_path="src/safety.rs",
        before="            .or_insert_with(|| private_size_trusted(path, dev))",
        after="            .or_insert_with(|| { let _ = (path, dev); true })",
        tests=("safety::tests::a_volume_with_a_snapshot_counts_allocated_blocks",),
        marker="PV size/snapshot-fallback",
    ),
    # The stop flag is ignored at the journal's begin, the one check every
    # attempt in every category passes: later targets are attempted again.
    Case(
        name="journal-stop/begin",
        relative_path="src/journal.rs",
        before="        && monitor.stop_requested()\n    {\n        monitor.stopped",
        after="        && false\n    {\n        monitor.stopped",
        tests=("ops::tests::a_stop_between_targets_removes_only_the_finished_one",),
        marker="PV journal-stop/begin",
    ),
    Case(
        name="journal-stop/command",
        relative_path="src/journal.rs",
        before="        && monitor.stop_requested()\n    {\n        monitor.stopped",
        after="        && false\n    {\n        monitor.stopped",
        tests=("ops::tests::a_stop_between_typed_commands_runs_only_the_finished_one",),
        marker="PV journal-stop/command",
    ),
    Case(
        name="journal-stop/before-open",
        relative_path="src/journal.rs",
        before="        && monitor.stop_requested()\n    {\n        monitor.stopped",
        after="        && false\n    {\n        monitor.stopped",
        tests=("journal::tests::a_stopped_apply_refuses_an_attempt_before_touching_the_journal",),
        marker="PV journal-stop/before-open",
    ),
    # uv's cache lock creates <cache>/.lock, so a stopped apply must refuse
    # before taking it, not only at journal::begin.
    Case(
        name="journal-stop/uv-lock",
        relative_path="src/ops/caches.rs",
        before="                    let _admission = crate::journal::admit(ctx)?;\n",
        after="",
        tests=("ops::caches::tests::a_stopped_apply_creates_nothing_in_the_uv_cache",),
        marker="PV journal-stop/uv-lock",
    ),
    # An admission dropped before begin keeps admitting: an attempt after a
    # failed uv preparation would pass a stop.
    Case(
        name="journal-stop/dropped-admission",
        relative_path="src/journal.rs",
        before="            monitor.admitted.store(false, Ordering::SeqCst);\n",
        after="",
        tests=("journal::tests::stop_model::the_stop_protocol_holds_in_every_bounded_interleaving",),
        marker="PV journal-stop/model",
    ),
    # begin reads the admission without taking it: a second begin under the
    # same admission passes the stop.
    Case(
        name="journal-stop/one-admission",
        relative_path="src/journal.rs",
        before="monitor.admitted.swap(false, Ordering::SeqCst)",
        after="monitor.admitted.load(Ordering::SeqCst)",
        tests=("journal::tests::one_admission_lets_one_attempt_past_a_stop",),
        marker="PV journal-stop/one-admission",
    ),
    # The bounded stop model replays D-07: cf7962b's mutation must break it.
    Case(
        name="journal-stop/model",
        relative_path="src/journal.rs",
        before="    if !admitted {\n        refuse_if_stopped(ctx)?;\n    }\n",
        after="    let _ = admitted;\n    refuse_if_stopped(ctx)?;\n",
        tests=("journal::tests::stop_model::the_stop_protocol_holds_in_every_bounded_interleaving",),
        marker="PV journal-stop/model",
    ),
    # An admission granted after the stop lets uv's lock and its attempt past it.
    Case(
        name="journal-stop/model-admit",
        relative_path="src/journal.rs",
        before="    refuse_if_stopped(ctx)?;\n    let monitor = ctx.apply_monitor();\n",
        after="    let monitor = ctx.apply_monitor();\n",
        tests=("journal::tests::stop_model::the_stop_protocol_holds_in_every_bounded_interleaving",),
        marker="PV journal-stop/model",
    ),
    # Removing GIT_CEILING_DIRECTORIES lets an invalid .git marker escape upward
    # into an ancestor repository (such as a stale dotfiles repo at HOME).
    Case(
        name="git/discovery-ceiling",
        relative_path="src/ops/project.rs",
        before='        .env("GIT_CEILING_DIRECTORIES", ceiling)\n',
        after='        .env_remove("GIT_CEILING_DIRECTORIES")\n',
        tests=("ops::project::tests::invalid_git_marker_never_escapes_to_ancestor_repo",),
        marker="PV git/discovery-ceiling",
    ),
    # Skipping the configured protect check in simulator scanning offers a
    # simulator device the operator explicitly protected.
    Case(
        name="simulators/protect-scan",
        relative_path="src/ops/simulators.rs",
        before="        if protected {\n",
        after="        if false {\n",
        tests=("ops::simulators::tests::configured_protect_skips_preview_and_refuses_apply_for_simulator_device",),
        marker="PV simulators/protect-scan",
    ),
    # Skipping the configured protect recheck in Simulators::apply lets a
    # protected device reach `xcrun simctl delete`.
    Case(
        name="simulators/protect-apply",
        relative_path="src/ops/simulators.rs",
        before="                crate::safety::validate_config_protect_for_command(&device, &ctx.protect)?;\n",
        after="                let _ = (&device, &ctx.protect);\n",
        tests=("ops::simulators::tests::configured_protect_skips_preview_and_refuses_apply_for_simulator_device",),
        marker="PV simulators/protect-apply",
    ),
    # Dropping the alias revalidation in validate_config_protect_for_command
    # lets a changed protect symlink alias pass simulator apply.
    Case(
        name="safety/cmd-protect",
        relative_path="src/safety.rs",
        before="    if configured_protect_values(protect).is_empty() {\n        return Ok(());\n    }\n    revalidate_configured_protect_aliases(protect)?;\n",
        after="    if configured_protect_values(protect).is_empty() {\n        return Ok(());\n    }\n",
        tests=("safety::tests::validate_config_protect_for_command_rejects_protected_and_changed_alias",),
        marker="PV safety/cmd-protect",
    ),
    # Dropping the non-UTF-8 guard in remove_path lets a non-UTF-8 target reach
    # the macOS Trash crate, which percent-encodes invalid bytes into a literal path.
    Case(
        name="trash/non-utf8-refused",
        relative_path="src/ops/mod.rs",
        before="    if !permanent && path.to_str().is_none() {\n",
        after="    if false {\n",
        tests=("ops::tests::trash_refuses_non_utf8_target_before_calling_trash_crate",),
        marker="PV trash/non-utf8-refused",
    ),
    # Dropping the HOME-owner check lets execution under a mismatched euid
    # (such as sudo preserving HOME) act as a confused deputy.
    Case(
        name="safety/exec-context",
        relative_path="src/safety.rs",
        before="    if home_uid != euid {\n",
        after="    if false {\n",
        tests=("safety::tests::verify_execution_identity_rejects_euid_or_home_owner_mismatch",),
        marker="PV safety/exec-context",
    ),
    # Dropping --git-dir/--work-tree pinning lets a repository-controlled
    # core.worktree redirect TrackedIndex and records_submodule away from root.
    Case(
        name="git/core-worktree-pin",
        relative_path="src/ops/project.rs",
        before='    command\n        .arg("--git-dir")\n        .arg(&dot_git)\n        .arg("--work-tree")\n        .arg(&canonical);\n',
        after='    let _ = (command, &dot_git, &canonical);\n',
        tests=("ops::project::tests::hostile_core_worktree_cannot_bypass_tracked_index_or_submodule_checks",),
        marker="PV git/core-worktree-pin",
    ),
    # Without the command-line override, Git before 2.46 (no `refs`
    # builtin) expands a scanned repository's `alias.refs`, and a `!` alias
    # runs a shell during a preview.
    Case(
        name="git/alias-refs-override",
        relative_path="src/ops/project.rs",
        before='            "-c",\n            "alias.refs=",\n',
        after='',
        tests=("eval_a_repository_alias_never_runs_where_git_lacks_refs",),
        marker="PV git/alias-refs-override", target="eval_safety",
    ),
    # Passing the ambient PATH whole lets Git 2.44-2.45 run `git-refs` from a
    # relative entry, which `-C` resolves inside the scanned repository.
    Case(
        name="git/absolute-path",
        relative_path="src/ops/project.rs",
        before="    let absolute: Vec<PathBuf> = std::env::split_paths(path)\n        .filter(|entry| entry.is_absolute())\n        .collect();\n",
        after="    let absolute: Vec<PathBuf> = std::env::split_paths(path).collect();\n",
        tests=("eval_a_repository_program_never_runs_through_a_relative_path_entry",),
        marker="PV git/absolute-path", target="eval_safety",
    ),
    # An empty PATH is no refusal: Git puts its exec path in front of it, and
    # the empty entry left at the end is the scanned repository again.
    Case(
        name="git/no-absolute-path",
        relative_path="src/ops/project.rs",
        before="        command.env_remove(\"PATH\");\n",
        after="        command.env(\"PATH\", \"\");\n",
        tests=("ops::project::tests::git_never_gets_a_path_entry_naming_the_scanned_repository",),
        marker="PV git/no-absolute-path",
    ),
    # A relative GIT_EXEC_PATH resolves inside the scanned repository, where
    # Git 2.44-2.45 look for `git-refs`.
    Case(
        name="git/exec-path",
        relative_path="src/ops/project.rs",
        before="        .env_remove(\"GIT_EXEC_PATH\")\n",
        after="",
        tests=("ops::project::tests::git_never_inherits_an_exec_path_the_scanned_repository_could_hold",),
        marker="PV git/exec-path",
    ),
    # A relative GIT_CONFIG_GLOBAL, GIT_CONFIG_SYSTEM, XDG_CONFIG_HOME or HOME
    # names a configuration file inside the scanned repository.
    Case(
        name="git/relative-config",
        relative_path="src/ops/project.rs",
        before="            match neutralize {\n                Some(path) => command.env(name, path),\n                None => command.env_remove(name),\n            };\n",
        after="            let _ = (&mut *command, name, neutralize);\n",
        tests=("ops::project::tests::git_never_reads_configuration_a_relative_setting_names",),
        marker="PV git/relative-config",
    ),
    # Removing an empty or relative GIT_CONFIG_GLOBAL / GIT_CONFIG_SYSTEM
    # instead of pointing it at /dev/null lets Git fall back to the caller's
    # default global or system config.
    Case(
        name="git/config-no-fallback",
        relative_path="src/ops/project.rs",
        before='        ("GIT_CONFIG_GLOBAL", Some("/dev/null")),\n        ("GIT_CONFIG_SYSTEM", Some("/dev/null")),\n',
        after='        ("GIT_CONFIG_GLOBAL", None),\n        ("GIT_CONFIG_SYSTEM", None),\n',
        tests=("ops::project::tests::git_never_reads_configuration_a_relative_setting_names",),
        marker="PV git/relative-config",
    ),
    # Inheriting any `git rev-parse --local-env-vars` setting (such as
    # GIT_SHALLOW_FILE, GIT_GRAFT_FILE, or GIT_IMPLICIT_WORK_TREE) lets the
    # caller's environment alter what Git reports for a scanned repository.
    Case(
        name="git/local-env-vars",
        relative_path="src/ops/project.rs",
        before="    for var in LOCAL_GIT_ENV_VARS {\n        command.env_remove(var);\n    }\n",
        after="    let _ = LOCAL_GIT_ENV_VARS;\n",
        tests=("ops::project::tests::hardened_git_removes_every_git_local_env_var",),
        marker="PV git/local-env-vars",
    ),
    # Reading `commondir` through `metadata` instead of `symlink_metadata`
    # accepts a symlinked `commondir` target in `worktrees`.
    Case(
        name="worktrees/commondir-symlink",
        relative_path="src/worktrees.rs",
        before="    if symlink_dir_identity(&resolved_common) != Some(parent_identity) {\n",
        after="    if identity(&resolved_common) != Some(parent_identity) {\n",
        tests=("worktrees::tests::leads_back_refuses_trailing_slash_symlink_gitdir_and_symlinked_commondir",),
        marker="PV worktrees/commondir-symlink",
    ),
    # Accepting a trailing slash, `/.` or `/..` on `gitdir:` lets POSIX
    # `open(..., O_NOFOLLOW)` traverse a symlinked worktree gitdir, or opens the
    # entry's parent while the path still reads as `worktrees/<name>`.
    Case(
        name="worktrees/gitdir-trailing-slash",
        relative_path="src/worktrees.rs",
        before="    if ends_with_non_normal_component(&gitdir) {\n        return Err(not_ours);\n    }\n",
        after="",
        tests=("worktrees::tests::leads_back_refuses_trailing_slash_symlink_gitdir_and_symlinked_commondir",),
        marker="PV worktrees/gitdir-trailing-slash",
    ),
    # A second CLI stop signal that skips the non-blocking registered-group
    # kill leaves already-registered commands alive when arriving during
    # SPAWN_GRACE.
    Case(
        name="process/second-signal-kill",
        relative_path="src/process.rs",
        before="    registry.kill_all();\n    Some(registry)\n",
        after="    Some(registry)\n",
        tests=("process::tests::second_signal_try_kill_kills_registered_groups_and_never_blocks_when_locked",),
        marker="PV process/second-signal-kill",
    ),
    # Accepting a non-normal `..` path in `authorize_xcode_target` lets
    # `DerivedData/<pkg>/..` resolve to the DerivedData root itself.
    Case(
        name="xcode/non-normal-target",
        relative_path="src/ops/xcode.rs",
        before='    super::reject_non_normal_raw_path(path, "Xcode")?;\n',
        after="",
        tests=("ops::xcode::tests::xcode_apply_refuses_non_normal_paths_and_apfs_folded_source_packages",),
        marker="PV xcode/non-normal-target",
    ),
    # Matching `SourcePackages` with ASCII case-folding alone lets APFS Unicode
    # full-casefold spellings (`ſourcePackages`) slip past scan and apply.
    Case(
        name="xcode/apfs-source-packages-fold",
        relative_path="src/ops/xcode.rs",
        before='        Some(text) => crate::ops::artifacts::fold_apfs_ascii(text) == "sourcepackages",\n',
        after='        Some(text) => text.eq_ignore_ascii_case("SourcePackages"),\n',
        tests=("ops::xcode::tests::xcode_apply_refuses_non_normal_paths_and_apfs_folded_source_packages",),
        marker="PV xcode/apfs-source-packages-fold",
    ),
    # Accepting a non-normal `..` path in `Artifacts::apply` lets a target path
    # be judged against one repository while deleting a target in another.
    Case(
        name="artifacts/non-normal-target",
        relative_path="src/ops/artifacts.rs",
        before='            super::reject_non_normal_raw_path(path, "artifact")?;\n',
        after="",
        tests=("ops::artifacts::tests::artifacts_apply_refuses_non_normal_dotdot_target_from_stale_to_active_repo",),
        marker="PV artifacts/non-normal-target",
    ),
    # Without SwiftPM's own process names, a `swift build` working in a
    # repository is not a running build, and its output reads as idle.
    Case(
        name="liveness/swift-package",
        relative_path="src/safety.rs",
        before="xcodebuild|swift|swiftc|swift-package|swift-build|swift-frontend|make|",
        after="xcodebuild|swift|swiftc|make|",
        tests=("safety::tests::swift_package_builds_protect_the_repository_they_build",),
        marker="PV liveness/swift-package",
    ),
    # Without the reset at each file set, a set lsof gave a device but no type
    # lends that device to the next, which can then be set aside as another
    # volume's.
    Case(
        name="liveness/lsof-file-set-reset",
        relative_path="src/safety.rs",
        before="                in_process |= line[0] == b'p';\n                file_type = None;\n                device = None;\n",
        after="                in_process |= line[0] == b'p';\n                file_type = None;\n",
        tests=("safety::tests::xcode_open_files_are_absolute_names_from_a_complete_listing",),
        marker="PV liveness/xcode-open-files",
    ),
    # A file set listed without its name is an open file whose path is
    # unknown; dropping it would judge DerivedData without that file.
    Case(
        name="liveness/lsof-unnamed-file",
        relative_path="src/safety.rs",
        before="                refuse_unnamed(file_type)?;\n                in_process |= line[0] == b'p';\n",
        after="                in_process |= line[0] == b'p';\n",
        tests=("safety::tests::xcode_open_files_are_absolute_names_from_a_complete_listing",),
        marker="PV liveness/xcode-open-files",
    ),
    # Replacing APFS full Unicode folding with ASCII lowercasing lets folded
    # Terraform state names (`tfſtate`, `tfﬅate`, `bacKup`) slip past scan/apply.
    Case(
        name="artifacts/apfs-tfstate-fold",
        relative_path="src/ops/artifacts.rs",
        before="        Some(name) => {\n            let folded = fold_apfs_ascii(name);\n            SUFFIXES.iter().any(|suffix| folded.ends_with(suffix))\n        }\n",
        after="        Some(name) => {\n            let folded = name.to_ascii_lowercase();\n            SUFFIXES.iter().any(|suffix| folded.ends_with(suffix))\n        }\n",
        tests=("ops::artifacts::tests::apfs_unicode_casefold_protects_terraform_state_and_excluded_names_at_scan_and_apply",),
        marker="PV artifacts/apfs-tfstate-fold",
    ),
    # Skipping the Git-repository ownership check lets GOMODCACHE inside a
    # repository be offered and deleted as a cache.
    Case(
        name="caches/go-owning-repo",
        relative_path="src/ops/caches.rs",
        before="    if super::project::has_git_marker(&path)? || super::project::owning_repo(&path, home)?.is_some()\n",
        after="    if false && (super::project::has_git_marker(&path)? || super::project::owning_repo(&path, home)?.is_some())\n",
        tests=("ops::caches::tests::go_module_cache_inside_git_repository_is_rejected",),
        marker="scan must reject GOMODCACHE inside Git repository",
    ),
    # Skipping Gradle overlap detection lets another cache authority (Go) offer
    # an active Gradle cache while Gradle runs.
    Case(
        name="caches/go-gradle-overlap",
        relative_path="src/ops/caches.rs",
        before="        let overlaps = match overlaps_gradle(target, gradle) {\n",
        after="        let overlaps = match Ok::<bool, anyhow::Error>(false) {\n",
        tests=("ops::caches::tests::overlapping_go_and_gradle_cache_enforces_gradle_liveness_and_repo_guards",),
        marker="overlapping Go finding must be dropped while Gradle runs",
    ),
    # Skipping default-swiftly absence verification treats a broken ~/.swiftly
    # or config.json symlink as if swiftly were unconfigured.
    Case(
        name="toolchains/swiftly-dangling-symlink",
        relative_path="src/ops/toolchains.rs",
        before="            verify_default_swiftly_absent(swiftly_home, config)?;\n",
        after="            let _ = (swiftly_home, config);\n",
        tests=("ops::toolchains::tests::swiftly_dangling_config_symlink_fails_closed",),
        marker="dangling config.json symlink must fail closed",
    ),
    # Dropping isolated DOCKER_CONFIG/BUILDX_CONFIG for DockerBuilderPrune lets
    # `docker builder prune` read ambient user contexts/builders.
    Case(
        name="docker/builder-prune-isolation",
        relative_path="src/ops/mod.rs",
        before=(
            '                    .env("DOCKER_CONFIG", isolated_config.path())\n'
            '                    .env("BUILDX_CONFIG", isolated_config.path().join("buildx"))\n'
        ),
        after="",
        tests=("eval_clean_docker_prunes_images_and_build_cache_never_volumes",),
        marker="PV docker/builder-prune-isolation",
        target="eval_system",
    ),
    # Skipping the same-volume lsof mount-fallback guard lets a Codex release
    # be offered while an unresolvable executable mapping exists on its volume.
    Case(
        name="agents/lsof-mount-fallback",
        relative_path="src/ops/agents.rs",
        before="    if !same_volume.is_empty() {\n        let fallback = format!(\n",
        after="    if false && !same_volume.is_empty() {\n        let fallback = format!(\n",
        tests=("ops::agents::tests::a_mount_fallback_mapping_refuses_on_same_volume_and_ignores_other_volumes",),
        marker="mount fallback on target volume offered the release",
    ),
    # Dropping octal escapes for `'` and `!` inside `$'...'` re-exposes copied
    # dashboard preview commands to GNU Bash 3.2 interactive history expansion.
    Case(
        name="dashboard/bash32-histexpand",
        relative_path="src/dashboard.rs",
        before=r'''            '\'' => quoted.push_str("\\047"),
            '!' => quoted.push_str("\\041"),
''',
        after=r'''            '\'' => quoted.push_str("\\'"),
            '!' => quoted.push('!'),
''',
        tests=("copied_project_preview_neutralizes_bash32_interactive_history_expansion",),
        marker=r'command.contains("\\047") && command.contains("\\041")',
        target="dashboard",
    ),
    # Ignoring ATTR_DIR_MOUNTSTATUS lets bulk walkers descend across mounted
    # volumes whose parent `getattrlistbulk` entries inherit the parent dev_t.
    Case(
        name="apfs/bulk-mountpoint",
        relative_path="crates/apfs-size/src/lib.rs",
        before="            status & (DIR_MNTSTATUS_MNTPOINT | DIR_MNTSTATUS_TRIGGER) != 0\n",
        after="            let _ = status;\n            false\n",
        tests=("tests::bulk_parser_decodes_mountstatus_and_enforces_hardening",),
        marker="left: false\n right: true",
        target="lib",
        package="apfs-size",
    ),
    # Taking the whole allocation for an unshared file's private size counts
    # its resource fork, which APFS's private size leaves out.
    Case(
        name="apfs/unshared-data-fork",
        relative_path="crates/apfs-size/src/lib.rs",
        before="                    size_at(record, data_offset).filter(|&value| value <= allocated)\n",
        after="                    Some(allocated)\n",
        tests=("tests::unshared_agrees_with_the_private_size_on_real_files",),
        marker="PV apfs/unshared-data-fork",
        target="lib",
        package="apfs-size",
    ),
    # A file the bulk walk settles itself adds its private size, not its
    # blocks: a resource fork is allocated beside the data fork, and in
    # `BulkMode::Full` every file after the first clone is read this way.
    Case(
        name="estimate/bulk-private",
        relative_path="src/safety.rs",
        before="                entry.private.unwrap_or(0)",
        after="                let _ = entry.private;\n                allocated",
        tests=("safety::tests::unshared_bulk_walk_bound_equals_the_per_file_private_size",),
        marker="PV estimate/unshared-bound",
    ),
    # A file the cheap read could not settle is never read in Full, so a
    # clone's own edited blocks drop out of the lower bound.
    Case(
        name="estimate/unshared-deferral",
        relative_path="src/safety.rs",
        before="                deferred.push((entry.dev, entry.ino));\n",
        after="",
        tests=("safety::tests::unshared_bulk_walk_bound_equals_the_per_file_private_size",),
        marker="PV estimate/unshared-bound",
    ),
    # MCP apply must refuse a drifted or stale plan_digest before touching the
    # journal or any filesystem target.
    Case(
        name="mcp/digest-drift",
        relative_path="src/mcp.rs",
        before="    if expected_digest != fresh_digest {\n",
        after="    if false && expected_digest != fresh_digest {\n",
        tests=("mcp::tests::mcp_apply_refuses_without_approval_and_refuses_drifted_digest",),
        marker="PV mcp/digest-drift",
    ),
    # MCP server runs strictly read-only by default unless launched with
    # `--allow-apply`, refusing live apply even when a caller supplies
    # `approved_by_user: true` and the matching digest.
    Case(
        name="mcp/read-only-default",
        relative_path="src/mcp.rs",
        before="    if !allow_apply {\n",
        after="    if false && !allow_apply {\n",
        tests=("mcp_stdio_binary_handles_handshake_plan_and_refuses_unapproved_apply",),
        marker="PV mcp/read-only-default",
        target="eval_poo_features",
    ),
    # MCP apply runs on the caller's own `approved_by_user`, so it may only move
    # items to the Trash; the mutant refuses permanent file deletion alone again
    # and lets a typed command such as a simulator delete through.
    Case(
        name="mcp/trash-only",
        relative_path="src/mcp.rs",
        before="        .all(|finding| finding.action == report::Action::Trash)\n",
        after="        .all(|finding| finding.action != report::Action::Shred)\n",
        tests=("eval_mcp_apply_refuses_a_plan_holding_a_permanent_command",),
        marker="PV mcp/trash-only", target="eval_system",
    ),
    # The Desktop companion draws scanned names, and its toolkit reorders after
    # a bidirectional override and breaks at a newline. No hosted job builds the
    # companion, so the root crate reads its views' source: the first mutant
    # empties the escape, the second draws a text element without it.
    Case(
        name="desktop/escape-shown",
        relative_path="desktop/src/views.rs",
        before="fn shown(value: &str) -> String {\n    devtrim::engine::display_text(value)\n}",
        after="fn shown(value: &str) -> String {\n    value.to_owned()\n}",
        tests=("desktop_views_draw_text_only_through_the_escape",),
        marker="PV desktop/escape-shown", target="desktop_text",
    ),
    Case(
        name="desktop/escape-text",
        relative_path="desktop/src/views.rs",
        before="    rune::text(shown(&value.into()))\n",
        after="    rune::text(value.into())\n",
        tests=("desktop_views_draw_text_only_through_the_escape",),
        marker="PV desktop/escape-text", target="desktop_text",
    ),
    # CLI routed multi-category apply (`clean`, `free`) `--expect-digest` must
    # refuse a mismatched plan digest.
    Case(
        name="cli/expect-digest-drift",
        relative_path="src/app.rs",
        before='        let fresh_digest = report::plan_digest(operation, findings);\n        if expected_digest != fresh_digest {\n',
        after='        let fresh_digest = report::plan_digest(operation, findings);\n        if false && expected_digest != fresh_digest {\n',
        tests=("free_plans_least_regret_and_enforces_expect_digest",),
        marker="PV cli/expect-digest-drift",
        target="eval_poo_features",
    ),
    # A-1: config ancestor directories writable by group or others must be refused.
    Case(
        name="safety/config-ancestor",
        relative_path="src/safety.rs",
        before="        if mode & 0o022 != 0 && !(sticky_allowed && sticky) {\n",
        after="        if false && mode & 0o022 != 0 && !(sticky_allowed && sticky) {\n",
        tests=("safety::tests::load_config_refuses_writable_ancestor_directories",),
        marker="PV safety/config-ancestor",
    ),
    # The owner, mode and ACL count only when nothing changed while they were read.
    Case(
        name="safety/config-one-state",
        relative_path="src/safety.rs",
        before="        before = after;\n    }\n    bail!(\n        \"refusing {what} whose permissions kept changing",
        after="        return Ok(());\n    }\n    bail!(\n        \"refusing {what} whose permissions kept changing",
        tests=(
            "safety::tests::a_permission_check_starts_over_when_its_folder_changes_and_refuses_one_that_never_settles",
        ),
        marker="PV safety/config-one-state",
    ),
    # An exit-0 answer with nothing in it is no proof (agentrinse #229): Git
    # lists nothing for a missing index, so the last commit decides, an
    # unreadable last commit refuses, and a status without its header refuses.
    Case(
        name="project/empty-index",
        relative_path="src/ops/project.rs",
        before="            Ok(committed) => head_state = HeadTreeState::Committed(committed),\n",
        after="            Ok(_) => {},\n",
        tests=(
            "ops::node_modules::tests::a_committed_node_modules_is_protected_when_the_index_lists_nothing",
            "ops::project::tests::the_last_commit_tracks_what_the_index_no_longer_lists",
        ),
        marker="PV project/empty-index",
    ),
    Case(
        name="project/partial-index",
        relative_path="src/ops/project.rs",
        before="            Ok(committed) => head_state = HeadTreeState::Committed(committed),\n",
        after="            Ok(committed) if listed.is_empty() => head_state = HeadTreeState::Committed(committed),\n            Ok(_) => {},\n",
        tests=(
            "ops::artifacts::tests::a_committed_tree_is_protected_when_the_index_lists_only_a_new_file",
            "ops::project::tests::the_last_commit_tracks_what_the_index_no_longer_lists",
        ),
        marker="PV project/partial-index",
    ),
    Case(
        name="project/unreadable-last-commit",
        relative_path="src/ops/project.rs",
        before="            Err(_) if unborn_branch(root) => {}\n",
        after="            Err(_) => {}\n",
        tests=("ops::project::tests::the_last_commit_tracks_what_the_index_no_longer_lists",),
        marker="PV project/unreadable-last-commit",
    ),
    Case(
        name="git/status-header",
        relative_path="src/ops/project.rs",
        before='            .is_some_and(|branch| !branch.is_empty())\n',
        after="            .is_some()\n",
        tests=("ops::project::tests::porcelain_status_counts_renames_and_copies_once_and_refuses_truncation",),
        marker="PV git/status-header",
    ),
    Case(
        name="worktrees/detached-commits",
        relative_path="src/worktrees.rs",
        before="                let own_commits = if record.detached {\n",
        after="                let own_commits = if false && record.detached {\n",
        tests=("eval_worktrees_reports_dirty_clean_activity_and_in_use_state",),
        marker="PV worktrees/detached-commits", target="evals",
    ),
    Case(
        name="worktrees/uncounted-commits",
        relative_path="src/worktrees.rs",
        before='        (Some(false), Some(0)) if commits_counted => Some("clean".to_owned()),\n',
        after='        (Some(false), Some(0)) => Some("clean".to_owned()),\n',
        tests=("eval_worktrees_never_calls_uncounted_commits_clean",),
        marker="PV worktrees/uncounted-commits", target="evals",
    ),
    Case(
        name="leftovers/temporary-packs",
        relative_path="src/ops/leftovers.rs",
        before="    let pack_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;\n",
        after="    let pack_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;\n",
        tests=("eval_leftovers_reports_git_tmp_objdir_and_local_model_stores_read_only",),
        marker="PV leftovers/temporary-packs", target="evals",
    ),
)


def fail(message: str) -> None:
    print(message, file=sys.stderr)
    sys.exit(1)


def positive_integer_setting(name: str, default: int) -> int:
    raw = os.environ.get(name)
    if raw is None:
        return default
    if not (raw.isascii() and raw.isdigit() and int(raw) >= 1):
        fail(f"usage: {name} must be an integer of at least 1, got {raw!r}")
    return int(raw)


USAGE = "usage: planted-violations.py [PREFIX] [--shard K/N]"
# CI spreads the table over parallel jobs; more than this many buys nothing.
SHARDS_CAP = 16


def shard_cases(cases, index: int, count: int) -> list:
    """Shard `index` of `count`, counted from 1: every case whose table
    position is `index - 1` modulo `count`.

    Round robin over table order: there is no committed per-case cost, and
    neighbouring cases tend to share a target, so this spreads each target
    over every shard. The shards of one count are disjoint and together the
    whole table, whatever the table holds.
    """
    return [case for position, case in enumerate(cases) if position % count == index - 1]


def parse_arguments(arguments: list[str]) -> tuple[str, tuple[int, int] | None]:
    """The case-name prefix and the shard, from the arguments after the script."""
    arguments = list(arguments)
    shard = None
    if len(arguments) >= 2 and arguments[-2] == "--shard":
        spec = arguments[-1]
        arguments = arguments[:-2]
        # ASCII digits only, without a sign or leading zero, so each spec has
        # one spelling and `str.isdigit`'s other scripts never pass.
        match = re.fullmatch(r"([1-9][0-9]?)/([1-9][0-9]?)", spec, flags=re.ASCII)
        if match is None or not 1 <= int(match.group(1)) <= int(match.group(2)) <= SHARDS_CAP:
            fail(f"{USAGE}\nERROR: shard must be K/N with 1 <= K <= N <= {SHARDS_CAP}, got {spec!r}")
        shard = (int(match.group(1)), int(match.group(2)))
    # A prefix never starts with `-`, so a misspelled or misplaced option is
    # refused rather than read as a prefix that matches nothing.
    if len(arguments) > 1 or (arguments and arguments[0].startswith("-")):
        fail(USAGE)
    return (arguments[0] if arguments else ""), shard


def select_cases(prefix: str, shard: tuple[int, int] | None) -> list:
    """The cases a run proves: those the prefix names, then one shard of them."""
    cases = [case for case in CASES if case.name.startswith(prefix)]
    if not cases:
        fail(f"ERROR: no case name starts with {prefix!r}")
    if shard is not None:
        cases = shard_cases(cases, *shard)
        if not cases:
            fail(f"ERROR: shard {shard[0]}/{shard[1]} holds no case")
    return cases


def job_count() -> int:
    cpus = os.cpu_count() or 1
    # Most of a mutant build is one thread, so a hosted runner's three cores take three.
    default = 1 if cpus <= 2 else min(JOBS_CAP, max(3, cpus // 2))
    return positive_integer_setting("DEVTRIM_PV_JOBS", default)


STOP_SIGNALS = (signal.SIGTERM, signal.SIGHUP, signal.SIGINT)


class Supervisor:
    """Every child process and thread the harness starts, so a stop reaches all."""

    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.stopping = False
        self.children: set[subprocess.Popen] = set()
        self.threads: list[threading.Thread] = []
        self.lib_incremental = False
        self._toolchain: tuple[list[str], dict[str, str]] | None = None

    def cargo_prefix(self) -> list[str]:
        with self.lock:
            if self._toolchain is None:
                self._toolchain = resolve_toolchain()
            return list(self._toolchain[0])

    def run(
        self,
        command: list[str],
        cwd: Path,
        env_target: Path,
        timeout: int,
        extra_env: dict[str, str] | None = None,
    ):
        env = dict(os.environ)
        with self.lock:
            if self._toolchain is None:
                self._toolchain = resolve_toolchain()
            toolchain_env = self._toolchain[1]
        env.update(toolchain_env)
        env["CARGO_TARGET_DIR"] = str(env_target)
        # Verdicts read panic text and its source location, which need no
        # debug info; leaving it out cut mutant build time by a quarter.
        env["CARGO_PROFILE_DEV_DEBUG"] = "0"
        # Fewer codegen units keep baseline/incremental builds balanced across workers.
        env["CARGO_PROFILE_DEV_CODEGEN_UNITS"] = "16"
        if extra_env:
            env.update(extra_env)
        with self.lock:
            # Checked under the lock `stop` takes, so no child starts after it.
            if self.stopping:
                raise RuntimeError("the harness is stopping")
            # A session of its own, so killing the group reaches every rustc
            # and test process the command started.
            child = subprocess.Popen(
                command,
                cwd=cwd,
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                start_new_session=True,
            )
            self.children.add(child)
        try:
            stdout, stderr = child.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            with self.lock:
                self.kill(child)
            # Reap only the child: a process that left the group can hold the
            # pipes open, and waiting for them would hang this worker.
            child.wait()
            child.stdout.close()
            child.stderr.close()
            with self.lock:
                self.children.discard(child)
            raise
        # Any other exception leaves the child registered for `stop` to kill.
        with self.lock:
            self.children.discard(child)
        return subprocess.CompletedProcess(command, child.returncode, stdout, stderr)

    @staticmethod
    def kill(child: subprocess.Popen) -> None:
        # Once the leader is reaped its group id may belong to someone else.
        if child.returncode is None:
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass

    def run_threads(self, count: int, function) -> None:
        threads = [threading.Thread(target=function, daemon=True) for _ in range(count)]
        with self.lock:
            self.threads.extend(threads)
        for thread in threads:
            thread.start()
        for thread in threads:
            # A bounded wait keeps the main thread able to take a signal.
            while thread.is_alive():
                thread.join(0.5)

    def stop(self) -> None:
        with self.lock:
            self.stopping = True
            for child in self.children:
                self.kill(child)
            threads = list(self.threads)
        finish_by = time.monotonic() + 30
        for thread in threads:
            thread.join(max(0, finish_by - time.monotonic()))


def resolve_toolchain() -> tuple[list[str], dict[str, str]]:
    try:
        cargo = subprocess.check_output(
            ["rustup", "which", "cargo", "--toolchain", TOOLCHAIN], text=True
        ).strip()
        rustc = subprocess.check_output(
            ["rustup", "which", "rustc", "--toolchain", TOOLCHAIN], text=True
        ).strip()
        rustdoc = subprocess.check_output(
            ["rustup", "which", "rustdoc", "--toolchain", TOOLCHAIN], text=True
        ).strip()
        if cargo and rustc and rustdoc:
            bin_dir = str(Path(rustc).parent)
            existing_path = os.environ.get("PATH", "")
            path_value = f"{bin_dir}:{existing_path}" if existing_path else bin_dir
            return [cargo], {"RUSTC": rustc, "RUSTDOC": rustdoc, "PATH": path_value}
    except (OSError, subprocess.CalledProcessError):
        pass
    return ["rustup", "run", TOOLCHAIN, "cargo"], {}


SUPERVISOR = Supervisor()


def stop_on_signal(signum: int, frame) -> None:
    raise SystemExit(128 + signum)


def build_test_binaries(
    workspace: Path,
    target_dir: Path,
    deadline: float,
    targets: list[str],
    package: str = "devtrim",
) -> tuple[dict[str, Path], subprocess.CompletedProcess]:
    """Compile multiple test targets of one package in one Cargo invocation."""
    remaining = int(max(1, deadline - time.monotonic()))
    selections: list[str] = []
    for target in targets:
        selections.extend(["--lib"] if target == "lib" else ["--test", target])
    incremental = "1" if ("lib" not in targets or SUPERVISOR.lib_incremental) else "0"
    result = SUPERVISOR.run(
        [
            *SUPERVISOR.cargo_prefix(),
            "test",
            "--locked",
            "--offline",
            "--package",
            package,
            *selections,
            "--all-features",
            "--no-run",
            "--message-format=json",
        ],
        workspace,
        target_dir,
        remaining,
        {"CARGO_INCREMENTAL": incremental},
    )
    if result.returncode != 0:
        return {}, result
    wanted = set(targets)
    executables: dict[str, Path] = {}
    for line in result.stdout.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("reason") == "compiler-artifact" and message.get("executable"):
            built = message.get("target", {})
            kind = built.get("kind")
            name = built.get("name")
            if kind == ["lib"] and "lib" in wanted:
                executables["lib"] = Path(message["executable"])
            elif kind == ["test"] and name in wanted:
                executables[name] = Path(message["executable"])
    return executables, result


def build_test_binary(
    workspace: Path,
    target_dir: Path,
    deadline: float,
    target: str,
    package: str = "devtrim",
) -> tuple[Path | None, subprocess.CompletedProcess, bool]:
    """Compile one test target and return `(executable, result, rebuilt_target)`.

    An integration test target also rebuilds the `devtrim` binary it runs
    (`CARGO_BIN_EXE_devtrim`), so a mutant is exercised through the real
    entry point, not a stale build. `rebuilt_target` records whether Cargo
    actually recompiled `target` in `target_dir` (needed before a cloned
    worker may later reuse that test binary with `--bin devtrim` rebuilds).
    """
    remaining = int(max(1, deadline - time.monotonic()))
    selection = ["--lib"] if target == "lib" else ["--test", target]
    kind = ["lib"] if target == "lib" else ["test"]
    incremental = "1" if (target != "lib" or SUPERVISOR.lib_incremental) else "0"
    result = SUPERVISOR.run(
        [
            *SUPERVISOR.cargo_prefix(), "test",
            # The workspace's other member has a lib test of its own.
            "--locked", "--offline", "--package", package, *selection, "--all-features",
            "--no-run", "--message-format=json",
        ],
        workspace,
        target_dir,
        remaining,
        {"CARGO_INCREMENTAL": incremental},
    )
    if result.returncode != 0:
        return None, result, False
    executable = None
    rebuilt_target = False
    for line in result.stdout.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("reason") == "compiler-artifact" and message.get("executable"):
            built = message.get("target", {})
            if built.get("kind") == kind and (target == "lib" or built.get("name") == target):
                executable = message["executable"]
                rebuilt_target = message.get("fresh") is False
    return (Path(executable) if executable else None), result, rebuilt_target


def build_devtrim_binary(
    workspace: Path,
    target_dir: Path,
    deadline: float,
    cached_test_binary: Path,
) -> tuple[Path | None, subprocess.CompletedProcess]:
    """Rebuild only the `devtrim` binary when `cached_test_binary` already
    bakes this worker's `CARGO_BIN_EXE_devtrim` path and imports no `devtrim::`
    library symbols.
    """
    remaining = int(max(1, deadline - time.monotonic()))
    result = SUPERVISOR.run(
        [
            *SUPERVISOR.cargo_prefix(), "build",
            "--locked", "--offline", "--package", "devtrim", "--bin", "devtrim",
            "--all-features", "--message-format=json",
        ],
        workspace,
        target_dir,
        remaining,
        {"CARGO_INCREMENTAL": "1"},
    )
    if result.returncode != 0:
        return None, result
    expected_bin = (target_dir / "debug" / "devtrim").resolve()
    built_bin = None
    for line in result.stdout.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("reason") == "compiler-artifact" and message.get("executable"):
            built = message.get("target", {})
            if built.get("kind") == ["bin"] and built.get("name") == "devtrim":
                built_bin = Path(message["executable"]).resolve()
    if built_bin != expected_bin:
        return None, result
    return cached_test_binary, result


def build_error_tail(result: subprocess.CompletedProcess) -> str:
    return "\n".join(result.stderr.splitlines()[-20:])


def run_one_test(binary: Path, test: str, target_dir: Path) -> subprocess.CompletedProcess:
    return SUPERVISOR.run(
        [str(binary), "--exact", "--nocapture", test],
        REPOSITORY,
        target_dir,
        TEST_TIMEOUT_SECONDS,
    )


def selection_error(output: str) -> str | None:
    """Why a test run did not select exactly one test, or None when it did."""
    match = re.search(r"running (\d+) test", output)
    if match is None:
        return "no test count in its output"
    if match.group(1) != "1":
        return f"ran {match.group(1)}"
    return None


class Worker:
    """One isolated source copy and cargo target directory."""

    def __init__(
        self,
        index: int,
        workspace: Path,
        target_dir: Path,
        last_target: tuple[str, str],
        built_test_binaries: dict[tuple[str, str], Path] | None = None,
    ) -> None:
        self.index = index
        self.workspace = workspace
        self.target_dir = target_dir
        self.last_target = last_target
        # Integration test binaries compiled in this worker's own `target_dir`
        # (whose baked `CARGO_BIN_EXE_devtrim` points at `target_dir/debug/devtrim`).
        # Cloned workers start empty so they never execute worker 0's binary.
        self.built_test_binaries: dict[tuple[str, str], Path] = (
            dict(built_test_binaries) if built_test_binaries else {}
        )
        # Counted on a clone's first build: how much of the cloned cargo
        # target directory cargo trusted.
        self.rebuilt_dependencies: int | None = None


class Outcome:
    def __init__(self, failure: str | None = None) -> None:
        self.observations: list[str] = []
        self.failure = failure
        self.build_seconds = 0.0
        self.test_seconds = 0.0


def can_rebuild_bin_only(case: Case, worker: Worker) -> bool:
    return (
        case.target != "lib"
        and case.package == "devtrim"
        and case.relative_path.startswith(("src/", "crates/"))
        and (case.package, case.target) in worker.built_test_binaries
    )


def prove_case(
    case: Case,
    worker: Worker,
    pristine: dict[str, str],
    deadline: float,
    test_slots: threading.Semaphore,
) -> Outcome:
    """Build one mutant in the worker's own copy and run its named tests."""
    path = worker.workspace / case.relative_path
    original = pristine[case.relative_path]
    path.write_text(original.replace(case.before, case.after, 1))
    started = time.monotonic()
    target_key = (case.package, case.target)
    try:
        if can_rebuild_bin_only(case, worker):
            mutant, build = build_devtrim_binary(
                worker.workspace,
                worker.target_dir,
                deadline,
                worker.built_test_binaries[target_key],
            )
        else:
            mutant, build, rebuilt_target = build_test_binary(
                worker.workspace, worker.target_dir, deadline, case.target, case.package
            )
            if mutant is not None and case.target != "lib" and (worker.index == 0 or rebuilt_target):
                worker.built_test_binaries[target_key] = mutant
    except subprocess.TimeoutExpired:
        return Outcome(f"ERROR {case.name}: total deadline exceeded while building the mutant")
    finally:
        # Cases share replacement sites, so the next case must start pristine.
        path.write_text(original)
    outcome = Outcome()
    outcome.build_seconds = time.monotonic() - started
    worker.last_target = (case.package, case.target)
    if worker.index > 0 and worker.rebuilt_dependencies is None:
        worker.rebuilt_dependencies = 0
        for line in build.stdout.splitlines():
            try:
                message = json.loads(line)
            except ValueError:
                continue
            if (
                message.get("reason") == "compiler-artifact"
                and not str(message.get("package_id", "")).startswith("path+")
                and message.get("fresh") is False
            ):
                worker.rebuilt_dependencies += 1
    if mutant is None:
        outcome.failure = f"{build_error_tail(build)}\nERROR {case.name}: mutant did not compile"
        return outcome

    for test in case.tests:
        with test_slots:
            started = time.monotonic()
            try:
                result = run_one_test(mutant, test, worker.target_dir)
            except subprocess.TimeoutExpired:
                outcome.failure = f"ERROR {case.name}: mutant test timed out ({test})"
                return outcome
            finally:
                outcome.test_seconds += time.monotonic() - started
        if result.returncode == 0:
            outcome.failure = f"MISSED {case.name}: boundary violation survived ({test})"
            return outcome
        combined = result.stdout + result.stderr
        if case.marker not in combined:
            outcome.failure = (
                f"ERROR {case.name}: {test} failed, but not at the named "
                f"assertion '{case.marker}' — a different check refused, so "
                f"this is not proof the boundary is covered\n{combined}"
            )
            return outcome
        location = re.search(r"((?:src|tests|crates)/[^\s:]+:\d+)", combined)
        outcome.observations.append(
            f"CAUGHT {case.name}: {test.rsplit('::', 1)[-1]}"
            f" at {location.group(1) if location else 'unknown'}"
        )
    return outcome


class MutationStage:
    """The shared case queue and the results, printed in `CASES` order."""

    def __init__(
        self,
        cases: list[Case],
        pristine: dict[str, str],
        deadline: float,
        test_slots: threading.Semaphore,
    ) -> None:
        self.cases = cases
        self.pristine = pristine
        self.deadline = deadline
        self.test_slots = test_slots
        self.lock = threading.Lock()
        self.remaining: dict[tuple[str, str], deque[int]] = {}
        for index, case in enumerate(cases):
            self.remaining.setdefault((case.package, case.target), deque()).append(index)
        self.active_targets: dict[tuple[str, str], int] = {}
        self.outcomes: list[Outcome | None] = [None] * len(cases)
        self.printed = 0
        self.fatal: list[str] = []

    def take(self, worker: Worker, previous: tuple[str, str] | None) -> int | None:
        with self.lock:
            if previous is not None and self.active_targets.get(previous, 0) > 0:
                self.active_targets[previous] -= 1
            pending = [target for target in sorted(self.remaining) if self.remaining[target]]
            if not pending:
                return None

            chosen: tuple[str, str]
            if worker.index == 0:
                # Worker 0 already holds every baseline integration test binary
                # pointing at its own target dir, so drain integration targets
                # before `lib` to avoid unnecessary test-binary recompiles on clones.
                integration = [t for t in pending if t[1] != "lib"]
                if worker.last_target in integration:
                    chosen = worker.last_target
                elif integration:
                    chosen = max(integration, key=lambda name: len(self.remaining[name]))
                elif self.remaining.get(worker.last_target):
                    chosen = worker.last_target
                else:
                    chosen = max(pending, key=lambda name: len(self.remaining[name]))
            else:
                already_built = [t for t in pending if t in worker.built_test_binaries]
                lib_targets = [t for t in pending if t[1] == "lib"]
                if self.remaining.get(worker.last_target):
                    chosen = worker.last_target
                elif already_built:
                    chosen = max(already_built, key=lambda name: len(self.remaining[name]))
                elif lib_targets:
                    chosen = max(lib_targets, key=lambda name: len(self.remaining[name]))
                else:
                    chosen = min(
                        pending,
                        key=lambda name: (
                            self.active_targets.get(name, 0),
                            -len(self.remaining[name]),
                        ),
                    )
            self.active_targets[chosen] = self.active_targets.get(chosen, 0) + 1
            return self.remaining[chosen].popleft()

    def record(self, index: int, outcome: Outcome) -> None:
        with self.lock:
            self.outcomes[index] = outcome
            while self.printed < len(self.outcomes) and self.outcomes[self.printed] is not None:
                for observation in self.outcomes[self.printed].observations:
                    print(observation, flush=True)
                self.printed += 1

    def work(self, worker: Worker) -> None:
        current_target: tuple[str, str] | None = None
        try:
            while (index := self.take(worker, current_target)) is not None:
                case = self.cases[index]
                current_target = (case.package, case.target)
                if time.monotonic() > self.deadline:
                    self.record(index, Outcome(f"ERROR {case.name}: total deadline exceeded before mutation"))
                    continue
                try:
                    outcome = prove_case(case, worker, self.pristine, self.deadline, self.test_slots)
                except Exception as error:
                    self.record(index, Outcome(f"ERROR {case.name}: worker failed: {error}"))
                    # Its copy may still hold the mutant, which could prove a
                    # later case; the other workers take the rest.
                    return
                self.record(index, outcome)
        except Exception as error:
            # Even a failure after every result was stored fails the run.
            with self.lock:
                self.fatal.append(f"ERROR: worker {worker.index} failed: {error}")
        finally:
            if current_target is not None:
                with self.lock:
                    if self.active_targets.get(current_target, 0) > 0:
                        self.active_targets[current_target] -= 1


def main() -> int:
    """Every exit path removes the scratch tree.

    `fail()` exits through `SystemExit`, a build can raise `TimeoutExpired`,
    and SIGTERM, SIGHUP and SIGINT raise `SystemExit` in the main thread, so
    cleanup cannot live at the end of the happy path: each early exit would
    otherwise leave full source copies and `--all-features` debug builds under
    `target/`. The likeliest failures — `--offline` without a fetched
    dependency, or the pinned toolchain missing — happen *after* the copy, in a
    gate developers run locally. A run killed outright cannot clean up, so its
    scratch tree carries its pid and a later run removes it once that pid is
    gone.
    """
    # An optional name prefix narrows the run while developing a case. The
    # gate runs with no argument, so every case, or in CI as `--shard K/N`,
    # one of N parallel jobs that together run every case.
    prefix, shard = parse_arguments(sys.argv[1:])
    jobs = job_count()
    test_jobs = positive_integer_setting("DEVTRIM_PV_TEST_JOBS", jobs)

    previous = {signum: signal.signal(signum, stop_on_signal) for signum in STOP_SIGNALS}
    scratch = None
    started = time.monotonic()
    summary: dict = {"timings": {}, "jobs": 0, "test_jobs": 0, "notes": [], "selection": None}
    try:
        scratch = create_scratch()
        return run_cases(scratch, prefix, shard, jobs, test_jobs, summary)
    finally:
        # A second signal must not interrupt the cleanup it would ask for.
        for signum in previous:
            signal.signal(signum, signal.SIG_IGN)
        SUPERVISOR.stop()
        print_timing(time.monotonic() - started, summary)
        if scratch is not None:
            shutil.rmtree(scratch, ignore_errors=True)
            if scratch.exists():
                print(f"planted-violations: could not remove {scratch}", file=sys.stderr)
        for signum, handler in previous.items():
            signal.signal(signum, handler)


def create_scratch() -> Path:
    parent = REPOSITORY / "target"
    parent.mkdir(exist_ok=True)
    # Only a tree this harness marked with a pid that no longer runs is
    # removed; one without a pid file may belong to an older harness.
    for entry in parent.iterdir():
        if not re.fullmatch(r"planted-violations-\d+", entry.name):
            continue
        if entry.is_symlink() or not entry.is_dir():
            continue
        try:
            pid = int((entry / "pid").read_text())
        except (OSError, ValueError):
            continue
        # Zero and negative pids address process groups, not a process.
        if pid <= 0:
            continue
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            shutil.rmtree(entry, ignore_errors=True)
        except OSError:
            continue
    number = int(time.time())
    while True:
        scratch = parent / f"planted-violations-{number}"
        try:
            os.mkdir(scratch)
        except FileExistsError:
            number += 1
            continue
        (scratch / "pid").write_text(f"{os.getpid()}\n")
        return scratch


def print_timing(wall: float, summary: dict) -> None:
    """Report where the time went on stderr, so stdout stays the proof record."""
    timings: dict[str, tuple[float, float]] = summary["timings"]
    build = sum(seconds for seconds, _ in timings.values())
    tests = sum(seconds for _, seconds in timings.values())
    lines = [
        f"timing: {wall:.1f}s wall, {build:.1f}s building mutants, "
        f"{tests:.1f}s running mutant tests, {len(timings)} case(s), "
        f"{summary['jobs']} job(s), {summary['test_jobs']} test slot(s)"
    ]
    if summary["selection"]:
        lines.append(f"timing: {summary['selection']}")
    slowest = sorted(timings.items(), key=lambda item: -sum(item[1]))[:5]
    for name, (build_seconds, test_seconds) in slowest:
        lines.append(f"timing: slow {name}: {build_seconds:.1f}s build, {test_seconds:.1f}s tests")
    lines.extend(f"timing: {note}" for note in summary["notes"])
    print("\n".join(lines), file=sys.stderr)


def run_cases(
    scratch: Path,
    prefix: str,
    shard: tuple[int, int] | None,
    jobs: int,
    test_jobs: int,
    summary: dict,
) -> int:
    # The marker check is a substring match, so one marker that prefixes
    # another would let a failure tagged for one guard prove the other.
    markers = sorted({case.marker for case in CASES})
    for shorter in markers:
        for longer in markers:
            if longer != shorter and longer.startswith(shorter):
                fail(f"ERROR: marker {shorter!r} is a prefix of {longer!r}")
    # The same substring match lets any other `PV` tag that extends a marker
    # (`PV eval/x-preview` beside `PV eval/x`) pass for that case's proof.
    for source in sorted([*(REPOSITORY / "src").rglob("*.rs"), *(REPOSITORY / "tests").rglob("*.rs")]):
        for match in set(re.findall(r"PV [A-Za-z0-9_./-]+", source.read_text())):
            # A tag ending a sentence must not read as one with a longer name.
            tag = match.rstrip(".-")
            for marker in markers:
                if tag != marker and tag.startswith(marker):
                    fail(
                        f"ERROR: tag {tag!r} in {source.relative_to(REPOSITORY)} "
                        f"extends marker {marker!r}"
                    )

    cases = select_cases(prefix, shard)
    if shard is not None:
        named = sum(1 for case in CASES if case.name.startswith(prefix))
        scope = f" named by {prefix!r}" if prefix else ""
        summary["selection"] = f"shard {shard[0]}/{shard[1]}: {len(cases)} of {named} case(s){scope}"
    jobs = min(jobs, len(cases))
    summary["jobs"], summary["test_jobs"] = jobs, test_jobs
    # Amortize incremental cache creation/cloning only when workers compile multiple lib cases.
    SUPERVISOR.lib_incremental = sum(1 for case in cases if case.target == "lib") >= max(6, jobs * 3)
    deadline = time.monotonic() + BASELINE_SECONDS + SECONDS_PER_CASE * len(cases)
    workspace = scratch / "src-copy"
    target_dir = scratch / "cargo-target"
    workspace.mkdir()

    for entry in SOURCE_INPUTS:
        source = REPOSITORY / entry
        destination = workspace / entry
        if source.is_dir():
            shutil.copytree(source, destination)
        else:
            shutil.copy2(source, destination)

    pristine = {
        case.relative_path: (workspace / case.relative_path).read_text()
        for case in cases
    }

    # Refactors can invalidate a binding without changing the guarded behavior.
    # Detect every stale binding before paying for builds and baseline fixtures.
    for case in cases:
        occurrences = pristine[case.relative_path].count(case.before)
        if occurrences != 1:
            fail(
                f"ERROR {case.name}: expected exactly one replacement site, "
                f"found {occurrences} — the guarded code moved or changed shape"
            )

    # Binary-only rebuilds for integration tests are sound only when no
    # integration test imports `devtrim` crate symbols directly.
    for test_source in sorted((REPOSITORY / "tests").rglob("*.rs")):
        test_text = test_source.read_text()
        if re.search(r"\bdevtrim::|^\s*(?:use|extern\s+crate)\s+devtrim\b", test_text, re.MULTILINE):
            fail(
                f"ERROR: integration test {test_source.relative_to(REPOSITORY)} "
                "imports `devtrim` symbols, violating binary-only rebuild isolation"
            )

    targets = sorted({(case.package, case.target) for case in cases})
    by_package: dict[str, list[str]] = {}
    for package, target in targets:
        by_package.setdefault(package, []).append(target)
    baselines = {}
    for package, pkg_targets in by_package.items():
        if len(pkg_targets) == 1:
            target = pkg_targets[0]
            baselines[(package, target)], build, _ = build_test_binary(
                workspace, target_dir, deadline, target, package
            )
            if baselines[(package, target)] is None:
                print(build_error_tail(build), file=sys.stderr)
                fail(f"ERROR: the unmutated copy did not compile ({package}:{target}); gate cannot run")
        else:
            built, build = build_test_binaries(
                workspace, target_dir, deadline, pkg_targets, package
            )
            for target in pkg_targets:
                exe = built.get(target)
                if exe is None:
                    print(build_error_tail(build), file=sys.stderr)
                    fail(f"ERROR: the unmutated copy did not compile ({package}:{target}); gate cannot run")
                baselines[(package, target)] = exe

    # Every named test must pass before it can prove anything by failing. Two
    # cases naming the same test share one baseline run.
    pending = list(
        dict.fromkeys((case.package, case.target, test) for case in cases for test in case.tests)
    )
    baseline_results: dict[tuple[str, str, str], subprocess.CompletedProcess | None] = {}
    pending_lock = threading.Lock()

    def run_baseline_tests() -> None:
        while True:
            with pending_lock:
                if not pending:
                    return
                package, target, test = pending.pop(0)
            try:
                result = run_one_test(baselines[(package, target)], test, target_dir)
            except subprocess.TimeoutExpired:
                result = None
            baseline_results[(package, target, test)] = result

    SUPERVISOR.run_threads(min(test_jobs, len(pending)), run_baseline_tests)
    for case in cases:
        for test in case.tests:
            key = (case.package, case.target, test)
            if key not in baseline_results:
                fail(f"ERROR {case.name}: baseline test did not run ({test})")
            result = baseline_results[key]
            if result is None:
                fail(f"ERROR {case.name}: baseline test timed out ({test})")
            selection = selection_error(result.stdout)
            if selection is not None:
                fail(f"ERROR {case.name}: expected exactly one test, {selection} ({test})")
            if result.returncode != 0:
                fail(f"ERROR {case.name}: baseline test already fails ({test})")

    # Each further worker starts from a clone of the built baseline, so only
    # the mutated crate recompiles there. APFS clones share blocks until a file
    # changes; `cp -c` copies where cloning is unsupported.
    baseline_integration = {
        key: path for key, path in baselines.items() if key[1] != "lib"
    }
    workers = [Worker(0, workspace, target_dir, targets[-1], baseline_integration)]
    cloning_started = time.monotonic()
    for index in range(1, jobs):
        root = scratch / f"w{index}"
        root.mkdir()
        for name in ("src-copy", "cargo-target"):
            if sys.platform == "darwin":
                remaining = int(max(1, deadline - time.monotonic()))
                copy = SUPERVISOR.run(["/bin/cp", "-cRp", str(scratch / name), str(root / name)], scratch, target_dir, remaining)
                if copy.returncode != 0:
                    fail(f"ERROR: cannot clone {name} for worker {index}: {copy.stderr.strip()}")
            else:
                shutil.copytree(scratch / name, root / name, symlinks=True)
        workers.append(Worker(index, root / "src-copy", root / "cargo-target", targets[-1]))

    clone_note = f"{time.monotonic() - cloning_started:.1f}s cloning {jobs - 1} worker(s)"

    stage = MutationStage(cases, pristine, deadline, threading.Semaphore(test_jobs))
    worker_queue = list(workers)
    SUPERVISOR.run_threads(jobs, lambda: stage.work(worker_queue.pop()))

    caught = []
    failures = []
    for index, (case, outcome) in enumerate(zip(cases, stage.outcomes)):
        if outcome is None:
            failures.append(f"ERROR {case.name}: worker failed: no result recorded")
            continue
        summary["timings"][case.name] = (outcome.build_seconds, outcome.test_seconds)
        caught.extend(outcome.observations)
        if index >= stage.printed:
            # A case without a result stopped the in-order flush; what was
            # proven after it still belongs in the record.
            for observation in outcome.observations:
                print(observation, flush=True)
        if outcome.failure:
            failures.append(outcome.failure)
    summary["notes"] = [clone_note] + [
        f"worker {worker.index}: {worker.rebuilt_dependencies} dependency crates rebuilt after clone"
        for worker in workers[1:]
        if worker.rebuilt_dependencies is not None
    ]

    failures.extend(stage.fatal)
    expected = sum(len(case.tests) for case in cases)
    if failures or len(caught) != expected:
        for failure in failures:
            print(failure, file=sys.stderr)
        print(f"planted-violations: {len(caught)} of {expected} test runs proven", file=sys.stderr)
        return 1
    print(f"planted-violations: {len(caught)} boundary/ies proven covered")
    return 0


if __name__ == "__main__":
    sys.exit(main())
