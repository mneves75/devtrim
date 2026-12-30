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

One build holds every mutant. In the copy, each function the table edits
becomes a choice between its edited versions and its original body, and every
test runs in a process told which case it proves, so compiling is paid once
and not once per case. A few cases edit something other than a function's body
and get a build of their own. Whatever goes wrong with a case is a reported
failure, never a pass, and the run finishes every case before it reports.

Marker names must stay mutually non-prefixing: the check is a substring match,
so `PV eval/apply` would also accept a failure tagged
`PV eval/apply-preview` and attribute it to the wrong guard.
"""

from __future__ import annotations

import functools
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
from multiprocessing.pool import ThreadPool
from pathlib import Path
from typing import NamedTuple

REPOSITORY = Path(__file__).resolve().parents[2]
TOOLCHAIN = re.search(
    r'^channel = "([^"]+)"$', (REPOSITORY / "rust-toolchain.toml").read_text(), re.MULTILINE
).group(1)
# What a slow runner may take. workflow-policy.rb holds the CI job's limit to
# these two numbers, so the table cannot outgrow the job unnoticed. First, the
# shared build and the baseline tests, paid once however few cases run; then
# each case's own tests, and the build a few cases need.
BASELINE_SECONDS = 600
SECONDS_PER_CASE = 4
# Unit fixtures can also build and query many real Git repositories. Give
# them the same bounded budget as feature evals; a timeout is never proof.
TEST_TIMEOUT_SECONDS = 120
# `crates` holds the workspace members devtrim depends on.
# `desktop/src` is here for `tests/it/desktop_text.rs`, which reads the companion's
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
DASHBOARD_PREFLIGHT = (
    '''        Ok(_) => bail!(
            "output already exists (never overwritten): {}",
            path.display()
        ),''',
    "        Ok(_) => Ok(path),",
)
DASHBOARD_EXCLUSIVE_CREATE = (
    '''            .create_new(true)
            .mode(0o600)
            .open(path)
''',
    '''            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
''',
)


class Case:
    """One production branch, the edit that disables it, and the proof."""

    def __init__(
        self,
        name: str,
        relative_path: str,
        before: str,
        after: str,
        tests: tuple[str, ...],
        marker: str | None = None,
        target: str = "lib",
        package: str = "devtrim",
        also: tuple[tuple[str, str], ...] = (),
    ) -> None:
        self.name = name
        self.relative_path = relative_path
        # `also` holds further edits a branch needs disabled at the same time.
        self.edits = ((before, after), *also)
        self.tests = tests
        # The tag the assertion prints. One assertion may prove several cases.
        self.marker = marker or f"PV {name}"
        # "lib" selects a unit test; any other value names a file of tests/it,
        # whose tests run the freshly rebuilt devtrim.
        self.target = target
        self.package = package

    @property
    def program(self) -> tuple[str, str]:
        """The package, and which of its test programs holds the proof."""
        return self.package, "lib" if self.target == "lib" else "it"

    @property
    def paths(self) -> tuple[str, ...]:
        """Each test as that program names it."""
        return self.tests if self.target == "lib" else tuple(f"{self.target}::{test}" for test in self.tests)


CASES = (
    Case(
        name="tui/installer-route",
        relative_path="src/tui.rs",
        before="        description_pt: \".dmg/.pkg antigos em Downloads e Mesa.\",\n        operation: Operation::Clean(Target::Installers),\n",
        after="        description_pt: \".dmg/.pkg antigos em Downloads e Mesa.\",\n        operation: Operation::Clean(Target::Caches),\n",
        tests=("tui::tests::every_scan_category_routes_to_its_menu_entry_within_the_minimum_width",),
    ),
    Case(
        name="caches/gradle-jar",
        relative_path="src/liveness.rs",
        before="            names_gradle(started) || (java && started_jar(started).is_some())\n",
        after="            let _ = java;\n            started.arguments().any(|arg| arg.to_string_lossy().contains(\"org.gradle.\"))\n",
        tests=("eval_gradle_caches_are_kept_while_gradle_runs",),
        marker="PV eval/gradle-running-scan",
        target="eval_safety",
    ),
    Case(
        name="suggest/eligible-results",
        relative_path="src/suggest.rs",
        before="let findings = ranked\n        .into_iter()",
        after="let findings = ranked\n        .into_iter().take(100)",
        tests=("growth_snapshots_suggest_and_skill_honor_read_only_contracts",),
        target="eval_poo_features",
    ),
    Case(
        name="growth/staging-reuse",
        relative_path="src/growth.rs",
        before="    if metadata.mode() & 0o777 != 0o600 || acl_grants {\n",
        after="    if metadata.mode() & 0o777 != 0o600 || acl_grants {\n        let _ = openat(dir, format!(\".snapshots.{}.tmp\", std::process::id()), flags, Mode::from_bits_truncate(0o600));\n",
        tests=("growth_snapshots_suggest_and_skill_honor_read_only_contracts",),
        target="eval_poo_features",
    ),
    Case(
        name="journal/explicit-unlock",
        relative_path="src/safety.rs",
        before="        let _ = rustix::fs::flock(&self.file, rustix::fs::FlockOperation::Unlock);\n",
        after="        let _ = &self.file;\n",
        tests=("safety::tests::flock_guard_explicitly_unlocks_on_drop",),
    ),
    Case(
        name="docker/info-only",
        relative_path="src/ops/docker.rs",
        before="            if !finding.action.is_actionable() {\n",
        after="            if false {\n",
        tests=("eval_clean_docker_prunes_images_and_build_cache_never_volumes",),
        marker="PV docker/builder-prune-isolation",
        target="eval_system",
    ),
    Case(
        name="safety/config-file-mode",
        relative_path="src/safety.rs",
        before="        if mode & 0o022 != 0 && !(sticky_allowed && sticky) {\n",
        after="        if stat.st_uid == 0 && mode & 0o022 != 0 && !(sticky_allowed && sticky) {\n",
        tests=("eval_a_config_other_accounts_can_write_is_refused",),
        target="eval_safety",
    ),
    Case(
        name="trash/ancestor-volume",
        relative_path="src/ops/mod.rs",
        before="    if !on_apple_fs(descriptor) {\n",
        after="    if is_parent && !on_apple_fs(descriptor) {\n",
        tests=("ops::tests::a_trash_ancestor_on_a_foreign_filesystem_is_refused",),
    ),
    Case(
        name="tui/portuguese-footer",
        relative_path="src/tui.rs",
        before="        (\"?\", locale.text(\"keys\", \"mais\")),\n",
        after="        (\"?\", locale.text(\"keys\", \"ajuda\")),\n",
        tests=("tui::tests::every_footer_keeps_how_to_leave_at_the_minimum_size",),
    ),
    Case(
        name="growth/staging-permissions",
        relative_path="src/growth.rs",
        before="    if metadata.mode() & 0o777 != 0o600 || acl_grants {\n",
        after="    if acl_grants {\n",
        tests=("growth_snapshots_suggest_and_skill_honor_read_only_contracts",),
        target="eval_poo_features",
    ),
    Case(
        name="explain/unreadable-parent",
        relative_path="src/explain.rs",
        before="    let project_keep = ops::project::explaining_keep_marker(&path, &ctx.home, &mut errors);\n",
        after="    let project_keep = ops::project::explaining_keep_marker(&path, &ctx.home, &mut Vec::new());\n",
        tests=("eval_explain_answers_for_paths_it_cannot_list",),
        target="evals",
    ),
    Case(
        name="preview/project-binding",
        relative_path="src/report.rs",
        before="                feed_bytes(&mut hasher, project.as_bytes());\n",
        after="                let _ = project;\n",
        tests=("properties::plan_digest_detects_any_target_size_danger_or_action_mutation",),
    ),
    Case(
        name="dashboard-preview/inert-roots",
        relative_path="src/command_text.rs",
        before=r'''        return format!("'{}'", value.replace('\'', "'\\''"));''',
        after=r'''        return format!("\"{value}\"");''',
        tests=("copied_project_preview_preserves_explicit_roots_and_inert_shell_data",),
        target="dashboard",
    ),
    Case(
        name="dashboard/existing-output",
        relative_path="src/dashboard.rs",
        before=DASHBOARD_PREFLIGHT[0],
        after=DASHBOARD_PREFLIGHT[1],
        also=(DASHBOARD_EXCLUSIVE_CREATE,),
        tests=("existing_output_is_preserved_without_scanning",),
        target="dashboard",
    ),
    Case(
        name="dashboard/symlink-output",
        relative_path="src/dashboard.rs",
        before=DASHBOARD_PREFLIGHT[0],
        after=DASHBOARD_PREFLIGHT[1],
        also=(DASHBOARD_EXCLUSIVE_CREATE,),
        tests=("symlink_output_is_preserved_without_scanning",),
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
        name="liveness/moving-build",
        relative_path="src/liveness.rs",
        # The list is read only once, so a build's next step goes unseen.
        before="                    moved_on |= gone.insert(id);\n",
        after="                    gone.insert(id);\n",
        tests=("liveness::tests::a_build_that_moves_from_process_to_process_is_never_missed",),
    ),
    Case(
        name="liveness/new-program",
        relative_path="src/liveness.rs",
        # A build's step that becomes another program, not exiting, hides the next one.
        before="            moved_on |= program.is_some_and(|program| answered.insert(program));\n",
        after="            answered.extend(program);\n",
        tests=("liveness::tests::a_build_that_moves_from_process_to_process_is_never_missed",),
        marker="PV liveness/moving-build",
    ),
    Case(
        name="liveness/reused-id",
        relative_path="src/liveness.rs",
        # A build given the id of a process that exited meanwhile is never asked.
        before="            if program.is_some_and(|program| answered.contains(&program)) {\n",
        after="            if program.is_some_and(|program| answered.contains(&program)) || gone.contains(&id) {\n",
        tests=("liveness::tests::a_build_given_the_id_of_a_process_that_exited_is_asked",),
    ),
    Case(
        name="liveness/same-id",
        relative_path="src/liveness.rs",
        # A shell that becomes a build's next step still counts as the shell.
        before="            let program = version(id).map(|version| (id, version));\n",
        after="            let program = version(id).map(|_| (id, 0));\n",
        tests=("liveness::tests::a_build_that_moves_from_process_to_process_is_never_missed",),
    ),
    Case(
        name="liveness/silent-process",
        relative_path="src/liveness.rs",
        # A swapped-out build that cannot say what it is counts as no build.
        before="    if counts(started.as_ref()) && started.as_ref().is_none_or(picks) {\n",
        after="    if counts(started.as_ref()) && started.as_ref().is_some_and(picks) {\n",
        tests=("liveness::tests::a_process_that_does_not_say_what_it_is_keeps_the_folder_it_works_in",),
    ),
    Case(
        name="liveness/silent-gradle",
        relative_path="src/liveness.rs",
        # A process that may be Gradle and does not say so counts as another.
        before="        return Err(io::Error::other(\"it does not say how it was started\"));\n",
        after="        return Ok(Vec::new());\n",
        tests=("liveness::tests::a_process_that_does_not_say_what_it_is_keeps_the_folder_it_works_in",),
        marker="PV liveness/silent-gradle",
    ),
    Case(
        name="liveness/probe-timeout",
        relative_path="src/liveness.rs",
        # A reading stuck on a dead mount is waited for without a limit.
        before="    let Ok(answer) = answer.recv_timeout(limit) else {\n",
        after="    let Ok(answer) = answer.recv() else {\n",
        tests=("liveness::tests::a_reading_that_never_ends_refuses",),
    ),
    Case(
        name="liveness/never-answers",
        relative_path="src/liveness.rs",
        # A process the kernel will not describe counts as no build.
        before='            bail!("cannot read process {id}: {error}");\n',
        after="            return Ok(Answer::Other);\n",
        tests=("liveness::tests::a_process_that_does_not_answer_is_waited_for_while_it_is_this_users",),
    ),
    Case(
        name="liveness/another-users",
        relative_path="src/liveness.rs",
        # `sudo` or `ps`, root's from their start, refuse every cleanup.
        before="        if !list()?.contains(&id) {\n",
        after="        if false && !list()?.contains(&id) {\n",
        tests=("liveness::tests::a_process_that_does_not_answer_is_waited_for_while_it_is_this_users",),
    ),
    Case(
        name="liveness/late-answer",
        relative_path="src/liveness.rs",
        # A program that is still being loaded refuses every cleanup.
        before="        if for_good.contains(&error.kind()) || asked.elapsed() >= patience {\n",
        after="        if error.kind() != io::ErrorKind::NotFound || asked.elapsed() >= patience {\n",
        tests=("liveness::tests::a_process_that_does_not_answer_is_waited_for_while_it_is_this_users",),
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
        name="processes/this-user-only",
        relative_path="crates/processes/src/lib.rs",
        # Every user's processes are listed again, and the kernel describes no
        # other user's, so any of them refuses every project cleanup.
        before="        libc::proc_listpids(PROC_UID_ONLY, user, buffer, size)\n",
        after="        libc::proc_listpids(1, user & 0, buffer, size)\n",
        tests=("tests::a_process_is_listed_with_its_name_folder_arguments_and_program",),
        package="processes",
    ),
    Case(
        name="processes/reused-id",
        relative_path="crates/processes/src/lib.rs",
        # An answer about the process that took over an id counts as the first's.
        before="            Some(now) if now.started == self.started => Ok(answer),\n",
        after="            Some(_) => Ok(answer),\n",
        tests=("tests::an_exited_process_answers_nothing_even_when_its_id_is_reused",),
        package="processes",
    ),
    Case(
        name="processes/cut-list",
        relative_path="crates/processes/src/lib.rs",
        # A list the kernel cut short is taken for the whole.
        before="        if written < size_of_val(items.as_slice()) {\n",
        after="        if written <= size_of_val(items.as_slice()) {\n",
        tests=("tests::a_list_that_fills_its_room_is_asked_for_again",),
        package="processes",
    ),
    Case(
        name="processes/version",
        relative_path="crates/processes/src/lib.rs",
        # Every program gets one number, so a shell that became a build is not asked.
        before="        .map(|identity| identity.version)\n",
        after="        .map(|identity| identity.version & 0)\n",
        tests=("liveness::tests::a_program_that_becomes_a_build_is_asked_again",),
    ),
    Case(
        name="processes/deleted-file",
        relative_path="crates/processes/src/lib.rs",
        # A deleted file with a long name refuses every cleanup on its volume.
        before="        _ if status.vst_ino == 0 || status.vst_nlink == 0 => None,\n",
        after="        _ if status.vst_ino == 0 => None,\n",
        tests=("tests::a_deleted_file_without_a_whole_name_is_left_out",),
        package="processes",
    ),
    Case(
        name="processes/cut-name",
        relative_path="crates/processes/src/lib.rs",
        # What the kernel left of a path too long for it names another place.
        before="        1..MAY_BE_CUT => Some(Held::Named(path)),\n",
        after="        1.. => Some(Held::Named(path)),\n",
        tests=("tests::a_folder_too_deep_to_name_has_no_name",),
        package="processes",
    ),
    Case(
        name="processes/unterminated-cmdline",
        relative_path="crates/processes/src/lib.rs",
        # Accepting a NUL-less final argument treats a truncated KERN_PROCARGS2 block as valid.
        before="        let Some(position) = rest.iter().position(|byte| *byte == 0) else {\n            return Err(short());\n        };\n",
        after="        let position = rest.iter().position(|byte| *byte == 0).unwrap_or(rest.len());\n",
        tests=("tests::an_unterminated_path_or_last_argument_is_refused",),
        marker="PV processes/unterminated-cmdline",
        package="processes",
    ),
    Case(
        name="liveness/repository-identity",
        relative_path="src/liveness.rs",
        # Liveness compares spellings only, so a folder reached through a link,
        # in another case or through the data-volume firmlink reads as idle.
        before="            Held::Named(path) => inside.extend(path.strip_prefix(&name)),\n",
        after="            Held::Named(path) => inside.extend(path.strip_prefix(folder).ok().filter(|_| name.is_absolute())),\n",
        tests=("liveness::tests::a_folder_in_use_is_found_under_every_spelling",),
        marker="PV liveness/spelling",
    ),
    Case(
        name="liveness/superproject-build",
        relative_path="src/ops/project.rs",
        # A build working in a superproject no longer keeps its submodules.
        before="        if !places.into_iter().all(nested) {\n            return Ok(true);\n",
        after="        if !places.into_iter().all(nested) {\n            return Ok(false);\n",
        tests=("eval_a_build_in_the_superproject_keeps_its_submodules",),
        marker="PV eval/superproject-build",
        target="eval_safety",
    ),
    Case(
        name="liveness/superproject-nested-repository",
        relative_path="src/ops/project.rs",
        # A build in a worktree nested in the superproject keeps its submodules.
        before="            below.any(|folder| matches!(has_git_marker(&folder), Ok(true)))\n",
        after="            below.any(|folder| matches!(has_git_marker(&folder), Ok(false)))\n",
        tests=("eval_a_build_in_the_superproject_keeps_its_submodules",),
        marker="PV eval/superproject-build",
        target="eval_safety",
    ),
    Case(
        name="protect/built-in-preview",
        relative_path="src/ops/mod.rs",
        # The preview filter checks configured entries only, so a target in a
        # built-in protected folder is offered and then refused at apply.
        before="            crate::safety::is_protected(target, &ctx.home)\n                || crate::safety::is_config_protected(target, &ctx.protect)\n",
        after="            crate::safety::is_config_protected(target, &ctx.protect)\n",
        tests=("ops::tests::a_built_in_protected_target_is_never_previewed",),
    ),
    Case(
        name="protect/home-ancestors",
        relative_path="src/safety.rs",
        # Only the home folder itself is protected again, not the folders above it.
        before="    if path_starts_with_ignore_ascii_case(home, path)\n",
        after="    if path_eq_ignore_ascii_case(path, home)\n",
        tests=("safety::tests::folders_above_the_home_folder_are_protected",),
    ),
    Case(
        name="protect/unicode-casefold",
        relative_path="src/safety.rs",
        # Reverts protect matching to pre-0.20 NFC + ASCII-only comparison,
        # which misses CafÉ/CafE\u{301} and APFS full-casefold equivalents.
        before="        (Some(actual), Some(expected)) => {\n            fold_protect_component(actual) == fold_protect_component(expected)\n        }\n",
        after="        (Some(actual), Some(expected)) => {\n            use unicode_normalization::UnicodeNormalization;\n            let actual: String = actual.nfc().collect();\n            let expected: String = expected.nfc().collect();\n            actual.as_bytes().eq_ignore_ascii_case(expected.as_bytes())\n        }\n",
        tests=("safety::tests::configured_protect_matches_across_unicode_normalization_forms",),
    ),
    Case(
        name="journal/bounded-error",
        relative_path="src/journal.rs",
        # A result record keeps the whole failure message again, so a long
        # stderr makes it too large to write.
        before="                record.error = Some(error_excerpt(format!(\"{error:#}\")));\n",
        after="                record.error = Some(format!(\"{error:#}\"));\n",
        tests=("journal::tests::a_long_failure_message_is_journaled_as_an_excerpt",),
    ),
    Case(
        name="tui/modified-key-approval",
        relative_path="src/tui.rs",
        # Keys with Alt, Control or Super count as their letter again, so
        # `ESC y` approves a plan.
        before="        if !modified.is_empty() {\n",
        after="        if false {\n",
        tests=("tui::tests::modified_keys_never_approve_a_plan",),
    ),
    Case(
        name="tui/confirmation-feedback",
        relative_path="src/tui.rs",
        # The popup covers the footer at 64x18, so a mismatch said only there
        # is never seen.
        before="        Line::styled(app.status.as_str(), app.theme.style(Token::Warning)),\n    ]);\n",
        after="    ]);\n",
        tests=("tui::tests::a_mismatch_is_reported_on_the_confirmation_at_the_minimum_size",),
    ),
    Case(
        name="tui/input-limit",
        relative_path="src/tui.rs",
        before="        if self.input.len() < MAX_CONFIRMATION_INPUT {\n",
        after="        if true {\n",
        tests=("tui::tests::a_typed_answer_stops_at_its_length_limit",),
    ),
    Case(
        name="tui/small-esc",
        relative_path="src/tui.rs",
        before="        KeyCode::Char('q') => Intent::Quit,\n        _ => Intent::None,\n",
        after="        KeyCode::Char('q') | KeyCode::Esc => Intent::Quit,\n        _ => Intent::None,\n",
        tests=("tui::tests::small_terminal_blocks_hidden_confirmation_input",),
    ),
    Case(
        name="tui/outcome-rescan",
        relative_path="src/tui.rs",
        before="                KeyCode::Char('r') => self.operation.map_or(Intent::None, Intent::Load),\n",
        after="                KeyCode::Char('r') if self.screen == Screen::Error => {\n                    self.operation.map_or(Intent::None, Intent::Load)\n                }\n",
        tests=("tui::tests::r_on_the_outcome_scans_again",),
    ),
    Case(
        name="process/hangup",
        relative_path="src/process.rs",
        before='''Signals::new(STOP_SIGNALS)?;
    thread::Builder::new()
        .name("devtrim-interrupt".into())
        .spawn(move || {
            let mut stopping = false;''',
        after='''Signals::new(&STOP_SIGNALS[..2])?;
    thread::Builder::new()
        .name("devtrim-interrupt".into())
        .spawn(move || {
            let mut stopping = false;''',
        tests=("sighup_kills_every_command_a_scan_started_and_exits_129",),
        marker="PV process/interrupt-status", target="cli",
    ),
    Case(
        name="report/quotes-literal",
        relative_path="src/report.rs",
        before="    escape_for_terminal(value, |character| matches!(character, '\\'' | '\"'))\n",
        after="    escape_for_terminal(value, |_| false)\n",
        tests=("report::tests::finding_preserves_json_text_and_escapes_only_for_terminals",),
    ),
    Case(
        name="tui/row-keeps-effect",
        relative_path="src/tui.rs",
        before="    let room = width.saturating_sub(used + tail_width);\n",
        after="    let room = width.saturating_sub(used);\n",
        tests=("tui::tests::every_result_row_ends_with_its_danger_and_effect_whole",),
    ),
    Case(
        name="status/health-missing",
        relative_path="src/status.rs",
        before="    if health.missing_inputs.is_empty() {\n",
        after="    if true {\n",
        tests=("status::tests::a_score_never_claims_a_band_over_signals_it_could_not_read",),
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
        name="eval/build-cwd-unknown",
        relative_path="src/liveness.rs",
        before='            bail!("cannot read process {id}: {error}");\n',
        after="            return Ok(Answer::Other);\n",
        tests=("eval_a_build_whose_folder_is_unknown_refuses_project_cleanup",),
        target="eval_system",
    ),
    Case(
        name="eval/build-cwd-drift",
        relative_path="src/ops/node_modules.rs",
        # Apply no longer asks whether a build started after the preview.
        before="            if repo_has_active_build(&owner, active_cwds, &ctx.home)? {\n",
        after="            if false && repo_has_active_build(&owner, active_cwds, &ctx.home)? {\n",
        tests=("eval_a_build_that_starts_after_the_preview_refuses_apply",),
        target="eval_system",
    ),
    Case(
        name="eval/build-cwd-lost",
        relative_path="src/ops/node_modules.rs",
        # Apply takes a build it cannot place for one that works elsewhere.
        before="            if repo_has_active_build(&owner, active_cwds, &ctx.home)? {\n",
        after="            if repo_has_active_build(&owner, active_cwds, &ctx.home).unwrap_or(false) {\n",
        tests=("eval_a_build_that_cannot_be_placed_after_the_preview_refuses_apply",),
        target="eval_system",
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
        before="top.get(SCAN_LARGEST - 1)",
        after="top.get(SCAN_LARGEST)",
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
        before="        if let Err(error) = journal::check_writable(ctx) {\n",
        after="        if let Err(error) = Ok::<(), anyhow::Error>(()) {\n",
        tests=("eval_an_unwritable_journal_refuses_before_the_apply_starts",),
        marker="PV eval/journal-preflight", target="eval_safety",
    ),
    Case(
        name="eval/unconfirmed-journal-preflight",
        relative_path="src/app.rs",
        # An empty or report-only plan has no confirmation to come after.
        before="    if !actionable && let Err(error) = journal::check_writable(ctx) {\n",
        after="    if !actionable && let Err(error) = Ok::<(), anyhow::Error>(()) {\n",
        tests=("eval_an_unwritable_journal_refuses_a_plan_with_nothing_to_confirm",),
        target="eval_safety",
    ),
    Case(
        name="eval/trash-journal-preflight",
        relative_path="src/app.rs",
        before="            if let Err(error) = crate::journal::check_writable(&ctx) {\n",
        after="            if let Err(error) = Ok::<(), anyhow::Error>(()) {\n",
        tests=("eval_trash_empty_refuses_an_unwritable_journal_before_the_purge",),
        target="eval_safety",
    ),
    Case(
        name="eval/tilde-root",
        relative_path="src/safety.rs",
        # A bare `~` is taken as written again: a relative folder named `~`.
        before='    if value == "~" {\n',
        after="    if false {\n",
        tests=("eval_a_bare_tilde_root_is_the_home_folder_and_is_disclosed",),
        target="evals",
    ),
    Case(
        name="eval/home-root-warning",
        relative_path="src/safety.rs",
        # An explicit root holding the home folder is scanned without a word.
        before="                if holds_home(&resolved, home) {\n",
        after="                if false {\n",
        tests=("eval_a_bare_tilde_root_is_the_home_folder_and_is_disclosed",),
        target="evals",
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
    ),
    # The const assertion rejects empty and ASCII-whitespace evidence while
    # compiling, so the only thing the runtime loops can catch is a non-ASCII
    # blank. Each list gets its own case: they are three separate guards, and
    # deleting one loop must not be covered by another list's proof. The whole
    # entry is replaced, because splicing into a multi-line evidence string
    # leaves a dangling literal and the mutant fails to compile.
    Case(
        name="agents/apply-namespace",
        relative_path="src/ops/agents.rs",
        before="                authorize(target, ctx, &extra, release_context, mappings)?;\n",
        after="                let _ = (&extra, release_context, mappings);\n",
        tests=(
            "ops::agents::tests::the_retired_claude_trees_can_never_become_roots_again",
        ),
    ),
    Case(
        name="agents/codex-current-executable",
        relative_path="src/ops/agents.rs",
        before='        || !codex_executable(&path.join("bin/codex-code-mode-host"))?\n',
        after="",
        tests=(
            "ops::agents::tests::codex_releases_fail_closed_without_a_valid_current_link_or_install_lock",
        ),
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
    ),
    Case(
        name="git/lazy-fetch-transport",
        relative_path="src/ops/project.rs",
        before='            "--no-lazy-fetch",\n',
        after="",
        tests=("ops::project::tests::activity_probe_never_lazily_fetches_through_a_repository_configured_transport",),
    ),
    Case(
        name="git/reflog-activity",
        relative_path="src/ops/project.rs",
        before="    if reflog.is_empty() {\n",
        after="    if !reflog.is_empty() || reflog.is_empty() {\n",
        tests=("ops::project::tests::a_fresh_checkout_of_an_old_commit_is_active_not_stale",),
    ),
    Case(
        name="git/head-commit",
        relative_path="src/ops/project.rs",
        before="        Some(entry) => commit.max(entry),\n",
        after="        Some(entry) => {\n            let _ = commit;\n            entry\n        }\n",
        tests=("ops::project::tests::a_recent_head_commit_counts_even_when_the_reflog_does_not_name_it",),
    ),
    Case(
        name="sink/rename-no-replace",
        relative_path="src/ops/mod.rs",
        before="    rustix::fs::renameat_with(dir, from, dir, to, rustix::fs::RenameFlags::NOREPLACE)\n",
        after="    dir.rename(from, dir, to)\n",
        tests=("ops::tests::quarantine_rename_never_replaces_an_occupied_name",),
    ),
    Case(
        name="sink/refused-removal-restored",
        relative_path="src/ops/mod.rs",
        # The sink counts a removal as started before anything is removed, so
        # a refusal at the first entry leaves the target under its quarantine name.
        before="        let mut cleanup = QuarantineCleanup::new();\n",
        after="        let mut cleanup = QuarantineCleanup::Removing;\n",
        tests=("ops::tests::a_removal_refused_before_anything_is_deleted_is_restored",),
    ),
    Case(
        name="agents/codex-running-release",
        relative_path="src/ops/agents.rs",
        before="        if !inside(&running, target)?.is_empty() {\n",
        after="        if false && !inside(&running, target)?.is_empty() {\n",
        tests=("ops::agents::tests::a_release_a_process_still_executes_is_neither_offered_nor_removed",),
    ),
    Case(
        name="liveness/unnamed-folder",
        relative_path="src/liveness.rs",
        # A build whose folder has no name counts as working elsewhere.
        before="            Held::Unnamed { device } if *device == volume => bail!(\n",
        after="            Held::Unnamed { device } if false && *device == volume => bail!(\n",
        tests=("ops::project::tests::a_build_in_an_unnamed_folder_refuses_its_whole_volume",),
    ),
    Case(
        name="xcode/non-directory-target",
        relative_path="src/ops/xcode.rs",
        before="if !metadata.file_type().is_dir() {",
        after="if false {",
        tests=("ops::xcode::tests::apply_refuses_a_non_directory_xcode_support_child",),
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
        before='    if name.as_bytes() != b".git" {\n        return Ok(false);\n    }\n    let metadata',
        after='    if !is_git_metadata_name(name) {\n        return Ok(false);\n    }\n    let metadata',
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
    ),
    Case(
        name="sink/uv-grant-root",
        relative_path="src/safety.rs",
        before="        if lock.root != self.path {\n",
        after="        if false {\n",
        tests=("ops::tests::a_uv_lock_grants_only_its_own_root",),
    ),
    Case(
        name="caches/uv-lock",
        relative_path="src/safety.rs",
        before="        match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {\n",
        after="        match Ok::<(), rustix::io::Errno>(()) {\n",
        tests=("ops::caches::tests::uv_cache_is_refused_while_a_uv_process_holds_its_lock",),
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
        before="    if let Some(marker) = kept.or(marker_at(owner)?) {\n",
        after="    if let Some(marker) = kept.or(marker_at(owner)?).filter(|_| false) {\n",
        tests=("ops::purge::tests::a_keep_marker_added_after_preflight_spares_each_project_target",),
        marker="PV project/keep-recheck",
    ),
    Case(
        name="project/superproject-keep",
        relative_path="src/ops/project.rs",
        # A paused superproject's submodules are offered like any other project.
        before="            pausing.push(root);\n",
        after="            let _ = root;\n",
        tests=("eval_a_paused_superproject_keeps_its_submodules",),
        marker="PV project/superproject-keep", target="eval_safety",
    ),
    Case(
        name="project/superproject-keep-error",
        relative_path="src/ops/project.rs",
        # A paused superproject that cannot be read counts as recording nothing.
        before="        let recorded = pausing.iter().map(|below| records_submodule(root, below));\n",
        after="        let recorded = pausing.iter().map(|below| Ok(records_submodule(root, below).unwrap_or(false)));\n",
        tests=("eval_a_paused_superproject_keeps_its_submodules",),
        marker="PV project/unread-superproject", target="eval_safety",
    ),
    Case(
        name="project/superproject-meanwhile",
        relative_path="src/ops/project.rs",
        # A checkout paused above the others while Git answers is not noticed.
        before="        above == repositories_up_to_marker(owner)?,\n",
        after="        above == repositories_up_to_marker(owner)? || true,\n",
        tests=("eval_a_paused_superproject_keeps_its_submodules",),
        marker="PV project/superproject-meanwhile", target="eval_safety",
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
    ),
    Case(
        name="xcode/continue-past-refusal",
        relative_path="src/ops/xcode.rs",
        before="                Err(error) => outcome.fail(error),\n",
        after="                Err(error) => {\n                    outcome.fail(error);\n                    break;\n                }\n",
        tests=("ops::xcode::tests::a_refused_derived_data_folder_does_not_block_the_rest_of_the_plan",),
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
        before="self.in_plan().cloned().collect()",
        after="self.findings.clone()",
        tests=("tui::tests::deselected_findings_never_reach_the_approved_plan",),
    ),
    Case(
        name="tui/shred-off",
        relative_path="src/tui.rs",
        before="        self.shred\n            || matches!(self.operation, Some(Operation::Clean(_) | Operation::Purge))\n",
        after="        matches!(self.operation, Some(Operation::Clean(_) | Operation::Purge))\n",
        tests=("tui::tests::every_results_footer_fits_the_minimum_width",),
    ),
    # CORE-GIT-1: the dirty count's `git status` reads no repository config,
    # so a filter added while devtrim reads the repository can never run.
    Case(
        name="git/isolated-status",
        relative_path="src/ops/project.rs",
        before="        .arg(isolated_git_dir(&std::env::temp_dir(), sha256)?)\n",
        after="        .arg(&dot_git)\n",
        tests=("eval_worktrees_dirty_count_never_runs_a_filter_added_during_the_probe",),
        target="evals",
    ),
    Case(
        name="git/probe-parent",
        relative_path="src/ops/project.rs",
        before="            metadata.is_dir() && metadata.uid() == uid && !others_write\n",
        after="            metadata.is_dir() && metadata.uid() == uid\n",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_anything_it_did_not_write_alone",),
    ),
    Case(
        name="process/output-limit",
        relative_path="src/process.rs",
        before="        Ok(_) if bytes.len() as u64 > limit => {\n",
        after="        Ok(_) if false => {\n",
        tests=("process::tests::a_stream_past_its_limit_fails_and_one_at_it_passes",),
    ),
    Case(
        name="git/probe-acl",
        relative_path="src/ops/project.rs",
        before="        if apfs_size::path_has_acl_allow(path)\n",
        after="        if false && apfs_size::path_has_acl_allow(path)\n",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_anything_it_did_not_write_alone",),
    ),
    Case(
        name="trash/ancestor-mode",
        relative_path="src/ops/mod.rs",
        # Without it an account that can write a folder above the target
        # renames it between the identity check and the path-based Trash move.
        before="        && (!others_write || (!is_parent && sticky));\n",
        after="        && (others_write || !others_write);\n",
        tests=("ops::tests::trash_refuses_a_folder_above_another_account_could_change",),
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
    ),
    Case(
        name="trash/parent-sticky",
        relative_path="src/ops/mod.rs",
        # Without it a `delete` grant on the target lets another account that
        # can write the sticky parent replace the target before the move.
        before="        && (!others_write || (!is_parent && sticky));\n",
        after="        && (!others_write || sticky);\n",
        tests=("ops::tests::trash_refuses_a_folder_above_another_account_could_change",),
    ),
    Case(
        name="trash/parent-identity",
        relative_path="src/ops/mod.rs",
        # Without it a chain validated from `/` could resolve to a different
        # directory than the parent descriptor holding the verified leaf.
        before="    if current_identity != expected_parent {\n",
        after="    if false {\n",
        tests=("ops::tests::trash_refuses_a_folder_above_another_account_could_change",),
    ),
    Case(
        name="git/reused-acl-before-write",
        relative_path="src/ops/project.rs",
        # Without it a reused probe shared by an ACL is written into before the
        # late check refuses it.
        before="        refuse_acl_grants([part.as_path()], &dir)?;\n",
        after="",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_anything_it_did_not_write_alone",),
    ),
    Case(
        name="git/acl-before-create",
        relative_path="src/ops/project.rs",
        # Reading the chain's ACLs only after the probe exists lets a shared
        # folder hold its parts before the refusal.
        before="    refuse_acl_grants(base.ancestors(), &base)?;\n",
        after="",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_anything_it_did_not_write_alone",),
    ),
    Case(
        name="git/probe-ownership",
        relative_path="src/ops/project.rs",
        before="        if ignores_ownership(folder)? {\n",
        after="        if false {\n",
        tests=("ops::project::tests::the_isolated_git_dir_refuses_a_volume_that_ignores_ownership",),
    ),
    Case(
        name="git/damaged-head",
        relative_path="src/ops/project.rs",
        before="    } else if unborn_branch(worktree) {",
        after="    } else if true {",
        tests=("ops::project::tests::worktree_dirty_count_counts_each_path_once_and_refuses_a_damaged_head",),
    ),
    Case(
        name="git/utc-dates",
        relative_path="src/ops/project.rs",
        before='        .env("TZ", "UTC0")\n',
        after="",
        tests=("ops::project::tests::activity_dates_are_read_in_utc_like_the_cutoff",),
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
    ),
    Case(
        name="node_modules/tracked-apply",
        relative_path="src/ops/node_modules.rs",
        before="            if tracks_files_under(&owner, path)? {\n",
        after="            if false && tracks_files_under(&owner, path)? {\n",
        tests=("ops::node_modules::tests::a_committed_node_modules_is_never_offered_or_removed",),
    ),
    Case(
        name="artifacts/keypair-scan",
        relative_path="src/ops/artifacts.rs",
        before="                            keypairs_here += 1;\n                            continue;\n",
        after="                            keypairs_here += 1;\n",
        tests=("ops::artifacts::tests::a_tree_holding_a_program_keypair_is_never_offered_or_removed",),
    ),
    Case(
        name="artifacts/keypair-apply",
        relative_path="src/ops/artifacts.rs",
        before="                Some(Authored::ProgramKeypair(keypair)) => anyhow::bail!(\n",
        after="                Some(Authored::ProgramKeypair(keypair)) if false => anyhow::bail!(\n",
        tests=("ops::artifacts::tests::a_tree_holding_a_program_keypair_is_never_offered_or_removed",),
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
    ),
    Case(
        name="artifacts/nested-repository-apply",
        relative_path="src/ops/artifacts.rs",
        before="                Some(Authored::Repository(marker)) => anyhow::bail!(\n",
        after="                Some(Authored::Repository(marker)) if false => anyhow::bail!(\n",
        tests=("ops::artifacts::tests::a_tree_holding_a_git_repository_is_never_offered_or_removed",),
    ),
    # A finding the sink refuses after preflight costs only itself.
    Case(
        name="artifacts/continue-past-refusal",
        relative_path="src/ops/artifacts.rs",
        before="                Err(error) => outcome.fail(error),\n",
        after="                Err(error) => {\n                    outcome.fail(error);\n                    break;\n                }\n",
        tests=("ops::artifacts::tests::a_refused_artifact_does_not_block_the_rest_of_the_plan",),
    ),
    Case(
        name="node_modules/continue-past-refusal",
        relative_path="src/ops/node_modules.rs",
        before="                Err(error) => outcome.fail(error),\n",
        after="                Err(error) => {\n                    outcome.fail(error);\n                    break;\n                }\n",
        tests=("ops::node_modules::tests::a_refused_node_modules_does_not_block_the_rest_of_the_plan",),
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
    ),
    Case(
        name="node_modules/build-output-scan",
        relative_path="src/ops/node_modules.rs",
        before="                    if build_output_between(&owner, &path)?.is_some() {\n",
        after="                    if false && build_output_between(&owner, &path)?.is_some() {\n",
        tests=("ops::node_modules::tests::a_node_modules_inside_build_output_belongs_to_that_output",),
    ),
    Case(
        name="node_modules/build-output-apply",
        relative_path="src/ops/node_modules.rs",
        before="            if let Some(output) = build_output_between(&owner, path)? {\n",
        after="            if let Some(output) = build_output_between(&owner, path)?.filter(|_| false) {\n",
        tests=("ops::node_modules::tests::a_node_modules_inside_build_output_belongs_to_that_output",),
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
    ),
    Case(
        name="node_modules/manifest-apply",
        relative_path="src/ops/node_modules.rs",
        before="            if !has_manifest(path)? {\n",
        after="            if false && !has_manifest(path)? {\n",
        tests=("ops::node_modules::tests::a_node_modules_without_a_manifest_beside_it_is_not_an_install",),
    ),
    # A repository whose checks fail offers nothing, not even a finding judged
    # before the failure; only the repository's error is reported.
    Case(
        name="node_modules/repository-contained",
        relative_path="src/ops/node_modules.rs",
        before="                Err(error) => findings.push(unjudged_finding(\"node_modules\", &owner, &error)),\n",
        after="                Err(error) => {\n                    findings.append(&mut judged);\n                    findings.push(unjudged_finding(\"node_modules\", &owner, &error));\n                }\n",
        tests=("ops::node_modules::tests::a_failing_repository_blocks_only_its_own_findings",),
    ),
    Case(
        name="artifacts/repository-contained",
        relative_path="src/ops/artifacts.rs",
        before="                Err(error) => findings.push(unjudged_finding(\"artifacts\", &owner, &error)),\n",
        after="                Err(error) => {\n                    findings.append(&mut judged);\n                    findings.push(unjudged_finding(\"artifacts\", &owner, &error));\n                }\n",
        tests=("ops::artifacts::tests::an_unreadable_tree_refuses_its_repository_rather_than_offers",),
    ),
    # A folder the walk cannot read is reported, never silently dropped from
    # the plan (CODING_STANDARDS.md S8).
    Case(
        name="node_modules/unread-folders-reported",
        relative_path="src/ops/node_modules.rs",
        before="            findings.push(unread_folders_finding(\"node_modules\", &unread));\n",
        after="            let _ = &unread;\n",
        tests=("ops::node_modules::tests::an_unreadable_folder_is_reported_and_blocks_only_itself",),
    ),
    Case(
        name="artifacts/unread-folders-reported",
        relative_path="src/ops/artifacts.rs",
        before="            findings.push(unread_folders_finding(\"artifacts\", &unread));\n",
        after="            let _ = &unread;\n",
        tests=("ops::artifacts::tests::an_unreadable_folder_is_reported_and_blocks_only_itself",),
    ),
    # Only Git's own unborn state is skipped: HEAD symbolic and resolving to
    # nothing. A HEAD naming a missing commit must keep its error.
    Case(
        name="project/unborn-branch",
        relative_path="src/ops/project.rs",
        before="    git_output(&[\"symbolic-ref\", \"-q\", \"HEAD\"]).is_some_and(|symbolic| symbolic.status.success())\n",
        after="    git_output(&[\"symbolic-ref\", \"-q\", \"HEAD\"]).is_some_and(|symbolic| !symbolic.status.success())\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
    ),
    Case(
        name="project/unborn-dangling",
        relative_path="src/ops/project.rs",
        before="            .is_some_and(|references| references.status.success() && references.stdout.is_empty())\n",
        after="            .is_some_and(|_| true)\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
    ),
    Case(
        name="project/unborn-every-ref",
        relative_path="src/ops/project.rs",
        before="        && git_output(&[\"for-each-ref\"])\n            .is_some_and(|references| references.status.success() && references.stdout.is_empty())\n",
        after="        && git_output(&[\"for-each-ref\", \"--count=1\"]).is_some_and(|references| references.status.success())\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
    ),
    Case(
        name="project/unborn-broken-refs",
        relative_path="src/ops/project.rs",
        before="        && git_output(&[\"refs\", \"verify\"]).is_some_and(|verified| verified.status.success())\n",
        after="        && git_output(&[\"refs\", \"verify\"]).is_some()\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
    ),
    Case(
        name="node_modules/owner-veto",
        relative_path="src/ops/node_modules.rs",
        before="            groups.remove(&owner);\n",
        after="            let _ = &owner;\n",
        tests=("ops::node_modules::tests::a_failure_after_the_owner_is_known_blocks_the_whole_repository",),
    ),
    Case(
        name="project/unborn-no-commit",
        relative_path="src/ops/project.rs",
        before="            listed.status.success() && listed.stderr.is_empty() && holds_no_commit(&listed.stdout)\n",
        after="            listed.status.success() && listed.stderr.is_empty()\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
    ),
    Case(
        name="project/unborn-complete-listing",
        relative_path="src/ops/project.rs",
        before="            listed.status.success() && listed.stderr.is_empty() && holds_no_commit(&listed.stdout)\n",
        after="            listed.status.success() && holds_no_commit(&listed.stdout)\n",
        tests=("ops::project::tests::an_unborn_branch_is_recognized_and_a_dangling_head_is_not",),
    ),
    # 0.10.6: the Homebrew split, the three newer names, the Trash identity
    # selection and per-folder DerivedData liveness.
    Case(
        name="caches/brew-clone-scan",
        relative_path="src/ops/caches.rs",
        before="        if file_type.is_dir() && has_git_marker(&entry.path())? {\n",
        after="        if false && file_type.is_dir() && has_git_marker(&entry.path())? {\n",
        tests=("ops::caches::tests::a_homebrew_cache_holding_a_git_clone_is_offered_around_it",),
    ),
    Case(
        name="caches/brew-entry-apply",
        relative_path="src/ops/caches.rs",
        before="    if metadata.file_type().is_symlink() {\n        return Ok(false);\n    }\n    Ok(!(metadata.is_dir()",
        after="    if false {\n        return Ok(false);\n    }\n    Ok(!(metadata.is_dir()",
        tests=("ops::caches::tests::a_homebrew_cache_holding_a_git_clone_is_offered_around_it",),
    ),
    Case(
        name="artifacts/newer-names",
        relative_path="src/ops/artifacts.rs",
        before="        Some(\".cxx\") => sibling_evidence(path, &[\"build.gradle\", \"build.gradle.kts\"]),\n",
        after="        Some(\".cxx\") => Ok(Some(\"directory name .cxx\".into())),\n",
        tests=("ops::artifacts::tests::newer_names_are_offered_only_beside_their_owners_file",),
    ),
    Case(
        name="trash/only-devtrim-identity",
        relative_path="src/ops/mod.rs",
        before="        let ours = TrashedIdentity::from_metadata(metadata)\n            .zip(crate::journal::EntryChanged::of(metadata))\n            .is_some_and(|entry| moved.contains(&entry));\n",
        after="        let ours = TrashedIdentity::from_metadata(metadata).is_some() || moved.is_empty();\n",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
    ),
    Case(
        name="trash/move-provenance",
        relative_path="src/ops/mod.rs",
        # Matching the object alone lets an entry someone else trashed again
        # after devtrim's move stand in for that move.
        before="            .is_some_and(|entry| moved.contains(&entry));\n",
        after="            .is_some_and(|entry| moved.iter().any(|known| known.0 == entry.0));\n",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
    ),
    Case(
        name="trash/single-link",
        relative_path="src/journal.rs",
        # A hard link shares its status time with every other name of the file.
        before="        (metadata.is_dir() || metadata.nlink() == 1).then(|| Self {\n",
        after="        true.then(|| Self {\n",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
    ),
    Case(
        name="trash/entry-time-record",
        relative_path="src/journal.rs",
        # Written unconditionally, the time lands on records the reader refuses.
        before="            changed.filter(|_| result.is_ok() && attempt.identity.is_some());\n",
        after="            changed;\n",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
    ),
    Case(
        name="trash/apply-entry",
        relative_path="src/ops/mod.rs",
        # Without the recheck the sink judges the object alone, so an entry
        # restored and trashed again after the preview is removed.
        before="        if found != Some(required) {\n",
        after="        if found.is_none() && found == Some(required) {\n",
        tests=("ops::tests::a_trash_entry_moved_again_after_the_preview_is_refused_at_apply",),
    ),
    Case(
        name="trash/held-single-link",
        relative_path="src/ops/mod.rs",
        before="        || (kind == rustix::fs::FileType::RegularFile && stat.st_nlink == 1);\n",
        after="        || kind == rustix::fs::FileType::RegularFile;\n",
        tests=("ops::tests::the_held_entry_time_is_kept_only_for_a_folder_or_a_single_link",),
    ),
    Case(
        name="trash/judged-identity",
        relative_path="src/ops/mod.rs",
        # Dropping the pin lets the finding read its identity again after the
        # item was judged, so a later item at that name takes its place.
        before="        )\n        .with_identity(FileIdentity::from_std_metadata(&metadata));\n",
        after="        );\n",
        tests=("ops::tests::a_trash_item_replaced_after_it_was_judged_is_never_purged",),
    ),
    Case(
        name="trash/journal-approved-identity",
        relative_path="src/ops/mod.rs",
        before="        .filter(|metadata| finding.identity() == Some(FileIdentity::from_std_metadata(metadata)))\n",
        after="        .filter(|metadata| finding.identity().is_some() || metadata.is_dir())\n",
        tests=("ops::tests::the_sink_journals_no_identity_for_an_item_swapped_in_after_preview",),
    ),
    Case(
        name="trash/journal-identity",
        relative_path="src/ops/mod.rs",
        before="        .with_trashed_identity(trashed),\n",
        after="        .with_trashed_identity(None.or(trashed.filter(|_| false))),\n",
        tests=("ops::tests::the_sink_journals_the_identity_of_what_it_moves_to_the_trash",),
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
        before="                    match derived_data_in_use(folder, &held, ctx.active_days)? {\n",
        after="                    match derived_data_in_use(folder, &held, ctx.active_days)?.filter(|_| false) {\n",
        tests=("ops::xcode::tests::while_xcode_runs_only_old_closed_derived_data_is_offered",),
    ),
    Case(
        name="xcode/apply-asks-each-time",
        relative_path="src/ops/xcode.rs",
        # Xcode is asked once for a whole apply, and that answer judges every
        # folder, so a project opened meanwhile loses its own.
        before="                    && let Some(held) = xcode().with_context(|| {\n",
        after="                    && let Some(held) = first.get_or_insert_with(|| xcode().ok().flatten()).as_deref().map(|held| Ok::<_, anyhow::Error>(Some(held.to_vec()))).unwrap_or(Ok(None)).with_context(|| {\n",
        also=(
            (
                "        let mut outcome = ApplyOutcome::new(self.name());\n        for finding in findings {\n            if !matches!(finding.action, Action::Trash | Action::Shred) {\n",
                "        let mut first: Option<Option<Vec<Held>>> = None;\n        let mut outcome = ApplyOutcome::new(self.name());\n        for finding in findings {\n            if !matches!(finding.action, Action::Trash | Action::Shred) {\n",
            ),
        ),
        tests=("ops::xcode::tests::while_xcode_runs_only_old_closed_derived_data_is_offered",),
    ),
    Case(
        name="xcode/active-empty-folder",
        relative_path="src/ops/xcode.rs",
        before="    if newest == std::time::UNIX_EPOCH {\n",
        after="    if false && newest == std::time::UNIX_EPOCH {\n",
        tests=("ops::xcode::tests::scan_skips_derived_data_when_an_xcode_build_is_running_or_unknown",),
    ),
    # 0.10.6 review round: incomplete history and the brew entry's two halves.
    Case(
        name="trash/incomplete-history",
        relative_path="src/ops/mod.rs",
        # Complete reads now refuse before the legacy errors-list check.
        # Swallowing that refusal must not look like an empty, healthy history.
        before="crate::journal::read_complete_history(&ctx.journal_path)",
        after="crate::journal::read_complete_history(&ctx.journal_path).or_else(|_| Ok::<_, anyhow::Error>(crate::journal::History { entries: Vec::new(), errors: Vec::new(), truncated: false }))",
        tests=("ops::tests::only_items_devtrim_moved_to_the_trash_are_offered",),
    ),
    Case(
        name="caches/brew-entry-repository",
        relative_path="src/ops/caches.rs",
        before="    Ok(!(metadata.is_dir() && has_git_marker(target)?))\n",
        after="    Ok(true)\n",
        tests=("ops::caches::tests::a_homebrew_cache_holding_a_git_clone_is_offered_around_it",),
    ),
    Case(
        name="caches/brew-entry-direct-child",
        relative_path="src/ops/caches.rs",
        before="    if !is_standard_brew_cache(parent, home) {\n",
        after="    if !is_eligible_owner_cache(\"brew\", parent, home) {\n",
        tests=("ops::caches::tests::a_homebrew_cache_holding_a_git_clone_is_offered_around_it",),
    ),
    # 0.10.6 final review: Terraform state.
    Case(
        name="artifacts/terraform-state-scan",
        relative_path="src/ops/artifacts.rs",
        before="        if is_terraform_state_name(entry.file_name()) {\n",
        after="        if false && is_terraform_state_name(entry.file_name()) {\n",
        tests=("ops::artifacts::tests::a_tree_holding_terraform_state_is_never_offered_or_removed",),
    ),
    Case(
        name="artifacts/terraform-state-apply",
        relative_path="src/ops/artifacts.rs",
        before="                Some(Authored::TerraformState(state)) => anyhow::bail!(\n                    \"refusing {}: it holds the Terraform state {}\",\n                    path.display(),\n                    state.display()\n                ),\n",
        after="                Some(Authored::TerraformState(_)) => {}\n",
        tests=("ops::artifacts::tests::a_tree_holding_terraform_state_is_never_offered_or_removed",),
    ),
    # A default project folder linked to the home folder or above it would make
    # the whole home or disk a scan root nobody named.
    Case(
        name="roots/default-home-link",
        relative_path="src/safety.rs",
        before="                if holds_home(&root, home) {\n",
        after="                if false && holds_home(&root, home) {\n",
        tests=("safety::tests::default_roots_are_the_conventional_project_folders_that_exist",),
    ),
    Case(
        name="roots/default-home-identity",
        relative_path="src/safety.rs",
        before="            .is_ok_and(|candidate| (candidate.dev(), candidate.ino()) == identity)\n",
        after="            .is_ok_and(|candidate| false && (candidate.dev(), candidate.ino()) == identity)\n",
        tests=("safety::tests::the_home_folder_is_recognized_under_any_spelling",),
    ),
    # Irreplaceable files follow `retain_days`, never the project window, so
    # lowering `active_days` to free build output cannot expose them.
    Case(
        name="agents/retention-window",
        relative_path="src/ops/agents.rs",
        before="history_details(&path, &ctx.home, &extra, ctx.retain_days)",
        after="history_details(&path, &ctx.home, &extra, ctx.active_days)",
        tests=("ops::agents::tests::history_follows_the_retention_window_not_the_project_window",),
    ),
    Case(
        name="installers/retention-window",
        relative_path="src/ops/installers.rs",
        before="installer_details(&path, &ctx.home, ctx.retain_days)",
        after="installer_details(&path, &ctx.home, ctx.active_days)",
        tests=("ops::installers::tests::installers_follow_the_retention_window_not_the_project_window",),
    ),
    Case(
        name="sink/trash-grant-root",
        relative_path="src/safety.rs",
        before="        if self.path.parent() != Some(trash) {\n",
        after="        if false && self.path.parent() != Some(trash) {\n",
        tests=("ops::tests::the_trash_grant_covers_only_items_directly_in_the_trash",),
    ),
    # DerivedData holding SwiftPM package checkouts is cleaned around them:
    # they are Git clones, never offered by the scan nor removed by apply.
    Case(
        name="xcode/package-checkouts-offered",
        relative_path="src/ops/xcode.rs",
        before="        if file_type.is_dir() && !is_source_packages(&entry.file_name()) {\n",
        after="        if file_type.is_dir() {\n",
        tests=("ops::xcode::tests::a_derived_data_folder_holding_package_checkouts_is_cleaned_around_them",),
    ),
    Case(
        name="xcode/package-checkouts-kept",
        relative_path="src/ops/xcode.rs",
        before="    if in_folder && path.file_name().is_some_and(is_source_packages) {\n",
        after="    if false && in_folder && path.file_name().is_some_and(is_source_packages) {\n",
        tests=("ops::xcode::tests::apply_never_removes_the_package_checkouts",),
    ),
    # A DerivedData folder that is itself a repository is never split: its
    # directories are that repository's worktree.
    Case(
        name="xcode/repository-folder-scan",
        relative_path="src/ops/xcode.rs",
        before="    Ok(holds_package_checkouts(folder)? && !has_git_marker(folder)?)\n",
        after="    Ok(holds_package_checkouts(folder)?)\n",
        tests=("ops::xcode::tests::a_derived_data_folder_that_is_a_repository_is_never_split",),
    ),
    Case(
        name="xcode/repository-folder-apply",
        relative_path="src/ops/xcode.rs",
        before="    Ok(folder_is_directory && is_package_folder(folder)?)\n",
        after="    Ok(folder_is_directory && holds_package_checkouts(folder)?)\n",
        tests=("ops::xcode::tests::a_derived_data_folder_that_is_a_repository_is_never_split",),
    ),
    # Feature evals (tests/it/evals.rs): each runs the rebuilt binary against a
    # planted fixture, so these prove the black-box assertions can fail.
    Case(
        name="eval/caches-plan",
        relative_path="src/ops/caches.rs",
        # Homebrew's Git clone stops counting, so the whole cache is offered.
        before="        if file_type.is_dir() && has_git_marker(&entry.path())? {\n",
        after="        if file_type.is_dir() && false && has_git_marker(&entry.path())? {\n",
        tests=("eval_clean_caches_removes_every_listed_cache_and_nothing_else",),
        target="evals",
    ),
    Case(
        name="eval/caches-apply",
        relative_path="src/ops/caches.rs",
        # Apply reports every cache removed while removing none of them.
        before="                apply_filesystem_finding(self.name(), finding, ctx)\n            })()",
        after="                Ok(())\n            })()",
        tests=("eval_clean_caches_removes_every_listed_cache_and_nothing_else",),
        target="evals",
    ),
    Case(
        name="eval/drift-new-target",
        relative_path="src/app.rs",
        # Apply rescans after consent (same permanent mode, so the mutant can
        # never reach Finder's Trash) instead of consuming the previewed plan.
        before="    run_plan(&plan, cli, ctx, || operation.apply(&findings, ctx))\n",
        after="    run_plan(&plan, cli, ctx, || {\n        let mut findings = operation.scan(ctx, &ops::project::ScanObservations::default())?;\n        report::effective_actions(&mut findings, cli.shred);\n        operation.apply(&findings, ctx)\n    })\n",
        tests=("eval_apply_ignores_new_targets_and_refuses_swapped_ones_after_preview",),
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
        target="evals",
    ),
    Case(
        name="eval/projects-plan",
        relative_path="src/ops/artifacts.rs",
        # Terraform state no longer keeps its build directory out of the plan.
        before="                        Some(Authored::TerraformState(_)) => {\n                            states_here += 1;\n                            continue;\n",
        after="                        Some(Authored::TerraformState(_)) => {\n                            states_here += 1;\n",
        tests=("eval_clean_artifacts_removes_only_corroborated_stale_output",),
        target="evals",
    ),
    Case(
        name="eval/projects-apply",
        relative_path="src/ops/node_modules.rs",
        # Apply reports each install removed while removing none.
        before="            match recheck(path).and_then(|()| apply_filesystem_finding(self.name(), finding, ctx)) {",
        after="            match recheck(path) {",
        tests=("eval_clean_node_modules_removes_only_stale_installs",),
        target="evals",
    ),
    Case(
        name="eval/hostile-repo",
        relative_path="src/ops/project.rs",
        # Git's fsmonitor is no longer disabled; `git ls-files` runs it.
        before="            \"core.fsmonitor=false\",\n",
        after="            \"devtrim.eval-mutant=false\",\n",
        tests=("eval_clean_node_modules_removes_only_stale_installs",),
        target="evals",
    ),
    Case(
        name="eval/read-only",
        relative_path="src/journal.rs",
        # Reading history creates devtrim's state folder if it is absent.
        before="    let Some(location) = JournalLocation::open(path, ParentMode::Existing)? else {\n        return Ok(History {",
        after="    let Some(location) = JournalLocation::open(path, ParentMode::Create)? else {\n        return Ok(History {",
        tests=("eval_read_only_commands_and_previews_change_nothing",),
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
        # A file Xcode holds open no longer keeps its folder.
        before="        return Ok(Some(InUse::Open));\n",
        after="        return Ok(None);\n",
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
        target="evals",
    ),
    Case(
        name="eval/toolchains-drift",
        relative_path="src/ops/toolchains.rs",
        # Apply no longer rechecks that a toolchain is still unreferenced.
        before="    if references.linked.contains(&canonical) {\n        anyhow::bail!(\n            \"toolchain became referenced after preview: {}\",",
        after="    if references.linked.is_empty() {\n        anyhow::bail!(\n            \"toolchain became referenced after preview: {}\",",
        tests=("eval_toolchains_apply_refuses_a_toolchain_referenced_after_preview",),
        target="eval_system",
    ),
    Case(
        name="toolchains/empty-directory",
        relative_path="src/ops/toolchains.rs",
        # Require swift-latest even for an empty directory created by swiftly.
        before="        if entries.peek().is_none() {\n            return Ok(Vec::new());\n        }\n",
        after="        let _ = entries.peek();\n",
        tests=("eval_toolchains_accepts_an_empty_xcode_only_directory",),
        marker="PV eval/toolchains-empty",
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
        target="eval_system",
    ),
    Case(
        name="eval/simulators-recheck",
        relative_path="src/ops/simulators.rs",
        # Apply treats every listed device as still unavailable.
        before="                    Some(device) if device.is_available => anyhow::bail!(\n",
        after="                    Some(device) if device.is_available && false => anyhow::bail!(\n",
        tests=("eval_simulators_apply_refuses_a_device_that_changed_after_preview",),
        target="eval_system",
    ),
    Case(
        name="simulators/moved-home",
        relative_path="src/ops/simulators.rs",
        # Apply deletes a device that lies in another home by now.
        before="                    Some(device) if !kept_in(&device_root, udid, &device.data_path)? => {\n",
        after="                    Some(device) if !kept_in(&device_root, udid, &device.data_path)? && false => {\n",
        tests=("eval_simulators_apply_refuses_a_device_that_changed_after_preview",),
        marker="PV eval/simulators-recheck",
        target="eval_system",
    ),
    Case(
        name="simulators/other-home",
        relative_path="src/ops/simulators.rs",
        # Under another `HOME`, the devices of the account are offered as its own.
        before="        match kept_in(&device_root, &udid, &device.data_path) {\n",
        after="        match kept_in(&device_root, &udid, &device.data_path).map(|_| true) {\n",
        tests=("eval_simulators_of_another_home_are_not_this_homes",),
        marker="PV eval/simulators-other-home",
        target="eval_system",
    ),
    Case(
        name="simulators/linked-device",
        relative_path="src/ops/simulators.rs",
        # A device whose folder or data is a link is taken for this home's.
        before="            Ok(found) if found.is_symlink() => return Ok(false),\n",
        after="            Ok(found) if found.is_symlink() && false => return Ok(false),\n",
        tests=("eval_a_simulator_outside_its_own_folder_is_not_offered",),
        marker="PV eval/simulators-own-folder",
        target="eval_system",
    ),
    Case(
        name="simulators/strange-folder",
        relative_path="src/ops/simulators.rs",
        # A device said to keep its data in another's folder passes for one
        # that is merely in another home.
        before="        anyhow::bail!(\"simctl names it as the data folder of device {udid}\");\n",
        after="        return Ok(false);\n",
        tests=("eval_a_simulator_outside_its_own_folder_is_not_offered",),
        marker="PV eval/simulators-own-folder",
        target="eval_system",
    ),
    Case(
        name="agents/claude-bundles",
        relative_path="src/ops/agents.rs",
        # A version that is a link into an app bundle counts as none.
        before="    let storage = if path.is_symlink() {\n",
        after="    let storage = if path.is_symlink() {\n        return Ok(None);\n    } else if path.is_symlink() {\n",
        tests=("claude_native_versions_are_reported_read_only_never_deleted",),
        target="eval_poo_features",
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
        before="    match gradle_runs() {\n        Ok(false) => {}\n",
        after="    match gradle_runs().map(|_| false) {\n        Ok(false) => {}\n",
        tests=("eval_gradle_caches_are_kept_while_gradle_runs",),
        marker="PV eval/gradle-running-scan",
        target="eval_safety",
    ),
    Case(
        name="caches/gradle-running-apply",
        relative_path="src/ops/caches.rs",
        # Apply no longer asks whether Gradle started after the preview.
        before="                    if guards.gradle && gradle_runs()? {\n",
        after="                    if guards.gradle && gradle_runs()? && false {\n",
        tests=("eval_gradle_caches_are_kept_while_gradle_runs",),
        marker="PV eval/gradle-running-apply",
        target="eval_safety",
    ),
    Case(
        name="caches/gradle-renamed",
        relative_path="src/liveness.rs",
        # A Gradle Wrapper under another name is taken for any other jar.
        before="    Ok(names.any(|name| name == WRAPPER_MAIN))\n",
        after="    Ok(names.any(|name| name == WRAPPER_MAIN) && false)\n",
        tests=("eval_gradle_caches_are_kept_while_gradle_runs",),
        marker="PV eval/gradle-renamed",
        target="eval_safety",
    ),
    Case(
        name="caches/gradle-container",
        relative_path="src/liveness.rs",
        # The jar a container starts is looked for on the Mac.
        before="            names_gradle(started) || (java && started_jar(started).is_some())\n",
        after="            names_gradle(started) || ((java || true) && started_jar(started).is_some())\n",
        tests=("eval_gradle_caches_are_kept_while_gradle_runs",),
        marker="PV eval/gradle-renamed",
        target="eval_safety",
    ),
    Case(
        name="caches/gradle-unknown",
        relative_path="src/liveness.rs",
        # A jar nobody can tell anything about is taken for no Wrapper.
        before="        Some(jar) if !names_gradle(started) => is_gradle_wrapper(&folder, jar)?,\n",
        after="        Some(jar) if !names_gradle(started) => is_gradle_wrapper(&folder, jar).unwrap_or(false),\n",
        tests=("eval_gradle_caches_are_kept_while_gradle_runs",),
        marker="PV eval/gradle-renamed",
        target="eval_safety",
    ),
    Case(
        name="liveness/started-jar-boundary",
        relative_path="src/liveness.rs",
        # Continuing past a main class misreads an application `-jar` flag as a JVM launch flag.
        before="        if !argfiles_disabled && text.starts_with('@') {\n            return find_visible_jar(&mut arguments);\n        }\n        return None;\n",
        after="        if !argfiles_disabled && text.starts_with('@') {\n            return find_visible_jar(&mut arguments);\n        }\n        continue;\n",
        tests=("liveness::tests::started_jar_stops_at_main_class_module_and_option_values",),
        marker="PV liveness/started-jar-boundary",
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
        before="    let endpoint = node.endpoint.trim();\n    is_local_docker_host(endpoint) || local_contexts.contains_key(endpoint)\n",
        after="    let _ = (node, local_contexts);\n    true\n",
        tests=("eval_clean_docker_buildx_prunes_deduplicated_local_builder_and_skips_remote",),
        target="eval_system",
    ),
    Case(
        name="eval/docker-down",
        relative_path="src/ops/docker.rs",
        # The daemon-down error stops naming the VM image and its size.
        before="produced{disclosed}\"",
        after="produced\"",
        tests=("eval_docker_daemon_down_names_the_vm_image_and_runs_no_prune",),
        target="eval_system",
    ),
    Case(
        name="eval/optimize-refusal",
        relative_path="src/ops/optimize.rs",
        # Apply without an explicit task is no longer refused.
        before="            if apply {",
        after="            if apply && false {",
        tests=("eval_optimize_runs_exactly_the_selected_fixed_argv",),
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
    ),
    Case(
        name="caches/unreadable-cache",
        relative_path="src/ops/caches.rs",
        before='        if !unread.is_empty() {\n            findings.push(unread_folders_finding("caches", &unread));\n        }\n        Ok(findings)',
        after='        if !unread.is_empty() {\n            anyhow::bail!("unreadable cache");\n        }\n        Ok(findings)',
        tests=("one_unreadable_cache_does_not_fail_the_caches_category",),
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
    ),
    Case(
        name="caches/npm-store-root",
        relative_path="src/ops/caches.rs",
        before="    target.file_name() == Some(OsStr::new(NPM_STORE)) && target.parent() == Some(root)\n",
        after="    target.file_name() == Some(OsStr::new(NPM_STORE)) && !root.as_os_str().is_empty()\n",
        tests=("ops::caches::tests::the_npm_store_is_only_the_reported_roots_cacache",),
    ),
    Case(
        name="eval/caches-npm-root",
        relative_path="src/ops/caches.rs",
        # Apply trusts the root the preview saw instead of asking npm again.
        before="                .is_some_and(|root| is_npm_store(target, &root))\n",
        after="                .is_some_and(|_| target.parent().is_some_and(|root| is_npm_store(target, root)))\n",
        tests=("eval_clean_caches_refuses_a_store_npm_no_longer_reports",),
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
    ),
    Case(
        name="caches/pnpm-whole",
        relative_path="src/ops/caches.rs",
        before="|| library_caches(home).any(|(_, candidate)| path == candidate)",
        after='|| library_caches(home).any(|(_, candidate)| path == candidate) || path == home.join("Library/Caches/pnpm")',
        tests=("ops::caches::tests::dlx_installs_are_refused_at_apply",),
    ),
    Case(
        name="liveness/agent-processes",
        relative_path="src/liveness.rs",
        # Claude Code runs under its version and is no longer recognized.
        before='    BUILD_TOOLS.contains(&name) || name.starts_with("python") || is_version(name)\n',
        after='    BUILD_TOOLS.contains(&name) || name.starts_with("python")\n',
        tests=("liveness::tests::the_folder_of_each_build_tool_is_found_and_of_no_other_program",),
        marker="PV liveness/build-tools",
    ),
    Case(
        name="liveness/agent-prerelease",
        relative_path="src/liveness.rs",
        before=(
            "    let numbers = match name.split_once('-') {\n"
            "        Some((_, \"\")) => return false,\n"
            "        Some((numbers, _)) => numbers,\n"
            "        None => name,\n"
            "    };\n"
        ),
        after="    let numbers = name;\n",
        tests=("liveness::tests::the_folder_of_each_build_tool_is_found_and_of_no_other_program",),
        marker="PV liveness/build-tools",
    ),
    Case(
        name="liveness/renamed-process",
        relative_path="src/liveness.rs",
        # A `node` that calls itself something else, or the reverse, is missed.
        before="    let called = started.arguments().next().map(Path::new);\n",
        after="    let called = None::<&Path>;\n",
        tests=("liveness::tests::the_folder_of_each_build_tool_is_found_and_of_no_other_program",),
        marker="PV liveness/build-tools",
    ),
    Case(
        name="process/descendants",
        relative_path="src/process.rs",
        before="    if let Some(group) = group {\n        rustix::process::kill_process_group(group, rustix::process::Signal::KILL).ok();\n    }\n",
        after="    if let Some(group) = group {\n        let _ = group;\n    }\n",
        tests=("process::tests::a_timed_out_command_takes_its_descendants_with_it",),
    ),
    # The interrupt must exit without waiting on anything outside devtrim: a
    # message written to a full, unread stderr stalled it while the run went on.
    Case(
        name="process/interrupt-prompt",
        relative_path="src/process.rs",
        before="    registry.kill_all();\n    // The lock stays held",
        after="    registry.kill_all();\n    io::Write::write_all(&mut io::stderr(), b\"interrupted\\n\").ok();\n    // The lock stays held",
        tests=("an_interrupt_with_a_full_unread_stderr_still_exits_promptly_and_stops_deleting",),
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
        target="cli",
    ),
    Case(
        name="process/unregister",
        relative_path="src/process.rs",
        before="        let _ = registry.unregister(group);\n",
        after="        let _ = group;\n",
        tests=("process::tests::a_command_is_registered_while_it_runs_and_unregistered_once_reaped",),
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
    ),
    # A snapshot keeps every block older than it, which the private size
    # leaves out: trusting it there would report a lower bound that is not one.
    Case(
        name="size/snapshot-fallback",
        relative_path="src/safety.rs",
        before="            .or_insert_with(|| private_size_trusted(path, dev))",
        after="            .or_insert_with(|| { let _ = (path, dev); true })",
        tests=("safety::tests::a_volume_with_a_snapshot_counts_allocated_blocks",),
    ),
    # The stop flag is ignored at the journal's begin, the one check every
    # attempt in every category passes: later targets are attempted again.
    Case(
        name="journal-stop/begin",
        relative_path="src/journal.rs",
        before="        && monitor.stop_requested()\n    {\n        monitor.stopped",
        after="        && false\n    {\n        monitor.stopped",
        tests=("ops::tests::a_stop_between_targets_removes_only_the_finished_one",),
    ),
    Case(
        name="journal-stop/command",
        relative_path="src/journal.rs",
        before="        && monitor.stop_requested()\n    {\n        monitor.stopped",
        after="        && false\n    {\n        monitor.stopped",
        tests=("ops::tests::a_stop_between_typed_commands_runs_only_the_finished_one",),
    ),
    Case(
        name="journal-stop/before-open",
        relative_path="src/journal.rs",
        before="        && monitor.stop_requested()\n    {\n        monitor.stopped",
        after="        && false\n    {\n        monitor.stopped",
        tests=("journal::tests::a_stopped_apply_refuses_an_attempt_before_touching_the_journal",),
    ),
    # uv's cache lock creates <cache>/.lock, so a stopped apply must refuse
    # before taking it, not only at journal::begin.
    Case(
        name="journal-stop/uv-lock",
        relative_path="src/ops/caches.rs",
        before="                    let _admission = crate::journal::admit(ctx)?;\n",
        after="",
        tests=("ops::caches::tests::a_stopped_apply_creates_nothing_in_the_uv_cache",),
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
    ),
    # The bounded stop model replays D-07: cf7962b's mutation must break it.
    Case(
        name="journal-stop/model",
        relative_path="src/journal.rs",
        before="    if !admitted {\n        refuse_if_stopped(ctx)?;\n    }\n",
        after="    let _ = admitted;\n    refuse_if_stopped(ctx)?;\n",
        tests=("journal::tests::stop_model::the_stop_protocol_holds_in_every_bounded_interleaving",),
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
    ),
    # Skipping the configured protect check in simulator scanning offers a
    # simulator device the operator explicitly protected.
    Case(
        name="simulators/protect-scan",
        relative_path="src/ops/simulators.rs",
        before="        if protected {\n",
        after="        if false {\n",
        tests=("ops::simulators::tests::configured_protect_skips_preview_and_refuses_apply_for_simulator_device",),
    ),
    # Skipping the configured protect recheck in Simulators::apply lets a
    # protected device reach `xcrun simctl delete`.
    Case(
        name="simulators/protect-apply",
        relative_path="src/ops/simulators.rs",
        before="                crate::safety::validate_config_protect_for_command(&device, &ctx.protect)?;\n",
        after="                let _ = (&device, &ctx.protect);\n",
        tests=("ops::simulators::tests::configured_protect_skips_preview_and_refuses_apply_for_simulator_device",),
    ),
    # Dropping the alias revalidation in validate_config_protect_for_command
    # lets a changed protect symlink alias pass simulator apply.
    Case(
        name="safety/cmd-protect",
        relative_path="src/safety.rs",
        before="    if configured_protect_values(protect).is_empty() {\n        return Ok(());\n    }\n    revalidate_configured_protect_aliases(protect)?;\n",
        after="    if configured_protect_values(protect).is_empty() {\n        return Ok(());\n    }\n",
        tests=("safety::tests::validate_config_protect_for_command_rejects_protected_and_changed_alias",),
    ),
    # Dropping the non-UTF-8 guard in remove_path lets a non-UTF-8 target reach
    # the macOS Trash crate, which percent-encodes invalid bytes into a literal path.
    Case(
        name="trash/non-utf8-refused",
        relative_path="src/ops/mod.rs",
        before="    if !permanent && path.to_str().is_none() {\n",
        after="    if false {\n",
        tests=("ops::tests::trash_refuses_non_utf8_target_before_calling_trash_crate",),
    ),
    # Dropping the HOME-owner check lets execution under a mismatched euid
    # (such as sudo preserving HOME) act as a confused deputy.
    Case(
        name="safety/exec-context",
        relative_path="src/safety.rs",
        before="    if home_uid != euid {\n",
        after="    if false {\n",
        tests=("safety::tests::verify_execution_identity_rejects_euid_or_home_owner_mismatch",),
    ),
    # Dropping --git-dir/--work-tree pinning lets a repository-controlled
    # core.worktree redirect TrackedIndex and records_submodule away from root.
    Case(
        name="git/core-worktree-pin",
        relative_path="src/ops/project.rs",
        before='    command\n        .arg("--git-dir")\n        .arg(&dot_git)\n        .arg("--work-tree")\n        .arg(&canonical);\n',
        after='    let _ = (command, &dot_git, &canonical);\n',
        tests=("ops::project::tests::hostile_core_worktree_cannot_bypass_tracked_index_or_submodule_checks",),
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
        target="eval_safety",
    ),
    # Passing the ambient PATH whole lets Git 2.44-2.45 run `git-refs` from a
    # relative entry, which `-C` resolves inside the scanned repository.
    Case(
        name="git/absolute-path",
        relative_path="src/ops/project.rs",
        before="    let absolute: Vec<PathBuf> = std::env::split_paths(path)\n        .filter(|entry| entry.is_absolute())\n        .collect();\n",
        after="    let absolute: Vec<PathBuf> = std::env::split_paths(path).collect();\n",
        tests=("eval_a_repository_program_never_runs_through_a_relative_path_entry",),
        target="eval_safety",
    ),
    # An empty PATH is no refusal: Git puts its exec path in front of it, and
    # the empty entry left at the end is the scanned repository again.
    Case(
        name="git/no-absolute-path",
        relative_path="src/ops/project.rs",
        before="        command.env_remove(\"PATH\");\n",
        after="        command.env(\"PATH\", \"\");\n",
        tests=("ops::project::tests::git_never_gets_a_path_entry_naming_the_scanned_repository",),
    ),
    # A relative GIT_EXEC_PATH resolves inside the scanned repository, where
    # Git 2.44-2.45 look for `git-refs`.
    Case(
        name="git/exec-path",
        relative_path="src/ops/project.rs",
        before="        .env_remove(\"GIT_EXEC_PATH\")\n",
        after="",
        tests=("ops::project::tests::git_never_inherits_an_exec_path_the_scanned_repository_could_hold",),
    ),
    # A relative GIT_CONFIG_GLOBAL, GIT_CONFIG_SYSTEM, XDG_CONFIG_HOME or HOME
    # names a configuration file inside the scanned repository.
    Case(
        name="git/relative-config",
        relative_path="src/ops/project.rs",
        before="            match neutralize {\n                Some(path) => command.env(name, path),\n                None => command.env_remove(name),\n            };\n",
        after="            let _ = (&mut *command, name, neutralize);\n",
        tests=("ops::project::tests::git_never_reads_configuration_a_relative_setting_names",),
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
    ),
    # Reading `commondir` through `metadata` instead of `symlink_metadata`
    # accepts a symlinked `commondir` target in `worktrees`.
    Case(
        name="worktrees/commondir-symlink",
        relative_path="src/worktrees.rs",
        before="    if symlink_dir_identity(&resolved_common) != Some(parent_identity) {\n",
        after="    if identity(&resolved_common) != Some(parent_identity) {\n",
        tests=("worktrees::tests::leads_back_refuses_trailing_slash_symlink_gitdir_and_symlinked_commondir",),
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
    ),
    # Accepting a non-normal `..` path in `authorize_xcode_target` lets
    # `DerivedData/<pkg>/..` resolve to the DerivedData root itself.
    Case(
        name="xcode/non-normal-target",
        relative_path="src/ops/xcode.rs",
        before='    super::reject_non_normal_raw_path(path, "Xcode")?;\n',
        after="",
        tests=("ops::xcode::tests::xcode_apply_refuses_non_normal_paths_and_apfs_folded_source_packages",),
    ),
    # Matching `SourcePackages` with ASCII case-folding alone lets APFS Unicode
    # full-casefold spellings (`ſourcePackages`) slip past scan and apply.
    Case(
        name="xcode/apfs-source-packages-fold",
        relative_path="src/ops/xcode.rs",
        before='        Some(text) => crate::ops::artifacts::fold_apfs_ascii(text) == "sourcepackages",\n',
        after='        Some(text) => text.eq_ignore_ascii_case("SourcePackages"),\n',
        tests=("ops::xcode::tests::xcode_apply_refuses_non_normal_paths_and_apfs_folded_source_packages",),
    ),
    # Accepting a non-normal `..` path in `Artifacts::apply` lets a target path
    # be judged against one repository while deleting a target in another.
    Case(
        name="artifacts/non-normal-target",
        relative_path="src/ops/artifacts.rs",
        before='            super::reject_non_normal_raw_path(path, "artifact")?;\n',
        after="",
        tests=("ops::artifacts::tests::artifacts_apply_refuses_non_normal_dotdot_target_from_stale_to_active_repo",),
    ),
    # Without SwiftPM's own process names, a `swift build` working in a
    # repository is not a running build, and its output reads as idle.
    Case(
        name="liveness/swift-package",
        relative_path="src/liveness.rs",
        before='    BUILD_TOOLS.contains(&name) || name.starts_with("python") || is_version(name)\n',
        after='    BUILD_TOOLS.contains(&name) && name != "swift-package" || name.starts_with("python") || is_version(name)\n',
        tests=("liveness::tests::the_folder_of_each_build_tool_is_found_and_of_no_other_program",),
        marker="PV liveness/build-tools",
    ),
    # Replacing APFS full Unicode folding with ASCII lowercasing lets folded
    # Terraform state names (`tfſtate`, `tfﬅate`, `bacKup`) slip past scan/apply.
    Case(
        name="artifacts/apfs-tfstate-fold",
        relative_path="src/ops/artifacts.rs",
        before="        Some(name) => {\n            let folded = fold_apfs_ascii(name);\n            SUFFIXES.iter().any(|suffix| folded.ends_with(suffix))\n        }\n",
        after="        Some(name) => {\n            let folded = name.to_ascii_lowercase();\n            SUFFIXES.iter().any(|suffix| folded.ends_with(suffix))\n        }\n",
        tests=("ops::artifacts::tests::apfs_unicode_casefold_protects_terraform_state_and_excluded_names_at_scan_and_apply",),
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
        target="eval_system",
    ),
    # Dropping octal escapes for `'` and `!` inside `$'...'` re-exposes copied
    # dashboard preview commands to GNU Bash 3.2 interactive history expansion.
    Case(
        name="dashboard/bash32-histexpand",
        relative_path="src/command_text.rs",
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
        target="eval_system",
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
        target="desktop_text",
    ),
    Case(
        name="desktop/escape-text",
        relative_path="desktop/src/views.rs",
        before="    rune::text(shown(&value.into()))\n",
        after="    rune::text(value.into())\n",
        tests=("desktop_views_draw_text_only_through_the_escape",),
        target="desktop_text",
    ),
    # CLI routed multi-category apply (`clean`, `free`) `--expect-digest` must
    # refuse a mismatched plan digest.
    Case(
        name="cli/expect-digest-drift",
        relative_path="src/app.rs",
        before="        && reviewed != report::plan_digest(operation, findings)\n",
        after="        && false\n        && reviewed != report::plan_digest(operation, findings)\n",
        tests=("free_plans_least_regret_and_enforces_expect_digest",),
        target="eval_poo_features",
    ),
    Case(
        name="commands/same-roots",
        relative_path="src/command_text.rs",
        # A command handed over scans the default folders, not the ones this
        # run was given, so its digest can never match.
        before="    if ctx.roots_origin != RootsOrigin::Flag {\n",
        after="    if true || ctx.roots_origin != RootsOrigin::Flag {\n",
        tests=("a_refusal_names_the_command_for_the_same_roots",),
        target="eval_mcp_config",
    ),
    Case(
        name="mcp/scan-errors",
        relative_path="src/mcp.rs",
        before='        "findings": scan.findings,\n        "errors": scan.errors,\n',
        after='        "findings": scan.findings,\n        "errors": [],\n',
        tests=("every_scan_tool_reports_what_it_could_not_read",),
        target="eval_mcp_config",
    ),
    Case(
        name="leftovers/unread-repository",
        relative_path="src/ops/leftovers.rs",
        before='                        unread_once(&mut unread, &repository.join(".git"), &error);\n',
        after="                        let _ = error;\n",
        tests=("eval_leftovers_names_a_repository_it_cannot_read",),
        target="evals",
    ),
    Case(
        name="tui/rescanned-row",
        relative_path="src/tui.rs",
        before="        self.applied.remove(name);\n",
        after="",
        tests=("tui::tests::an_applied_category_asks_for_a_rescan_instead_of_a_stale_size",),
    ),
    Case(
        name="analyze/dead-walk",
        relative_path="src/analyze.rs",
        before='                    self.errors.push(format!(\n                        "the walk of',
        after='                    let _ = (format!(\n                        "the walk of',
        tests=("analyze::tests::a_walk_that_dies_is_reported",),
    ),
    Case(
        name="analyze/lower-bound",
        relative_path="src/analyze.rs",
        before='                if entry.partial { "+ " } else { "  " },\n',
        after='                "  ",\n',
        tests=("analyze::tests::a_lower_bound_is_marked_beside_the_longest_name",),
    ),
    Case(
        name="analyze/cursor-kept",
        relative_path="src/analyze.rs",
        before="        self.verdicts = state;\n        self.reposition(anchor);\n",
        after="        self.verdicts = state;\n        let _ = anchor;\n",
        tests=("analyze::tests::the_filter_keeps_only_offers_and_needs_verdicts",),
    ),
    # A-1: config ancestor directories writable by group or others must be refused.
    Case(
        name="safety/config-ancestor",
        relative_path="src/safety.rs",
        before="        if mode & 0o022 != 0 && !(sticky_allowed && sticky) {\n",
        after="        if false && mode & 0o022 != 0 && !(sticky_allowed && sticky) {\n",
        tests=("safety::tests::load_config_refuses_writable_ancestor_directories",),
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
    ),
    Case(
        name="project/unreadable-last-commit",
        relative_path="src/ops/project.rs",
        before="            Err(_) if unborn_branch(root) => {}\n",
        after="            Err(_) => {}\n",
        tests=("ops::project::tests::the_last_commit_tracks_what_the_index_no_longer_lists",),
    ),
    Case(
        name="git/status-header",
        relative_path="src/ops/project.rs",
        before='            .is_some_and(|branch| !branch.is_empty())\n',
        after="            .is_some()\n",
        tests=("ops::project::tests::porcelain_status_counts_renames_and_copies_once_and_refuses_truncation",),
    ),
    Case(
        name="worktrees/detached-commits",
        relative_path="src/worktrees.rs",
        before="    let own_commits = if record.detached {\n",
        after="    let own_commits = if false && record.detached {\n",
        tests=("eval_worktrees_reports_dirty_clean_activity_and_in_use_state",),
        target="evals",
    ),
    Case(
        name="worktrees/uncounted-commits",
        relative_path="src/worktrees.rs",
        before='        (Some(false), Some(0)) if commits_counted => Some("clean".to_owned()),\n',
        after='        (Some(false), Some(0)) => Some("clean".to_owned()),\n',
        tests=("eval_worktrees_never_calls_uncounted_commits_clean",),
        target="evals",
    ),
    Case(
        name="leftovers/temporary-packs",
        relative_path="src/ops/leftovers.rs",
        before="    let pack_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;\n",
        after="    let pack_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;\n",
        tests=("eval_leftovers_reports_git_tmp_objdir_and_local_model_stores_read_only",),
        target="evals",
    ),
    Case(
        name="journal/sync-before-mutate",
        relative_path="src/journal.rs",
        before="    sync_journal_file(file)?;\n",
        after="    let _ = sync_journal_file(file);\n",
        tests=("ops::tests::journal_sync_failure_blocks_filesystem_mutation",),
    ),
    Case(
        name="journal/enospc-write-ahead",
        relative_path="src/ops/mod.rs",
        before="""    let attempt = crate::journal::begin(
        ctx,
        crate::journal::JournalRecord::filesystem_attempt(
            operation,
            action,
            target,
            finding.size_bytes,
        )
        .with_trashed_identity(trashed),
    )
    .with_context(|| format!("cannot write apply journal: {}", ctx.journal_path.display()))?;
    let result = crate::safety::validate_path_for_deletion(target, &ctx.home, &ctx.protect)
        .and_then(grant)
        .and_then(|verified| {
            let expected = finding
                .identity()
                .ok_or_else(|| anyhow::anyhow!("finding lacks preview identity"))?;
            remove_path(verified, permanent, expected)
        });
""",
        after="""    let result = crate::safety::validate_path_for_deletion(target, &ctx.home, &ctx.protect)
        .and_then(grant)
        .and_then(|verified| {
            let expected = finding
                .identity()
                .ok_or_else(|| anyhow::anyhow!("finding lacks preview identity"))?;
            remove_path(verified, permanent, expected)
        });
    let attempt = crate::journal::begin(
        ctx,
        crate::journal::JournalRecord::filesystem_attempt(
            operation,
            action,
            target,
            finding.size_bytes,
        )
        .with_trashed_identity(trashed),
    )
    .with_context(|| format!("cannot write apply journal: {}", ctx.journal_path.display()))?;
""",
        tests=("ops::tests::journal_enospc_partial_write_blocks_mutation_and_recovers_cleanly",),
    ),
    Case(
        name="journal/torn-tail-newline",
        relative_path="src/journal.rs",
        before="        if last != *b\"\\n\" {\n            line.insert(0, b'\\n');\n        }\n",
        after="        let _ = last;\n",
        tests=("ops::tests::journal_enospc_partial_write_blocks_mutation_and_recovers_cleanly",),
    ),
)


def fail(message: str) -> None:
    print(message, file=sys.stderr)
    sys.exit(1)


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
    """How many tests run at once. Several of them wait on real timeouts."""
    raw = os.environ.get("DEVTRIM_PV_JOBS", str(max(4, os.cpu_count() or 1)))
    if not (raw.isascii() and raw.isdigit() and int(raw) >= 1):
        fail(f"usage: DEVTRIM_PV_JOBS must be an integer of at least 1, got {raw!r}")
    return int(raw)


STOP_SIGNALS = (signal.SIGTERM, signal.SIGHUP, signal.SIGINT)


def stop_on_signal(signum: int, frame) -> None:
    raise SystemExit(128 + signum)


@functools.cache
def toolchain() -> tuple[list[str], dict[str, str]]:
    """The pinned cargo, and the environment that keeps it on its own rustc."""
    try:
        cargo, rustc, rustdoc = (
            subprocess.check_output(["rustup", "which", tool, "--toolchain", TOOLCHAIN], text=True).strip()
            for tool in ("cargo", "rustc", "rustdoc")
        )
    except (OSError, subprocess.CalledProcessError):
        return ["rustup", "run", TOOLCHAIN, "cargo"], {}
    path = os.pathsep.join([str(Path(rustc).parent), os.environ.get("PATH", "")])
    return [cargo], {"RUSTC": rustc, "RUSTDOC": rustdoc, "PATH": path}


class Supervisor:
    """Every child process the harness starts, so a stop reaches all."""

    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.stopping = False
        self.children: set[subprocess.Popen] = set()

    def run(self, command: list[str], cwd: Path, env_target: Path, timeout: float):
        env = {
            **os.environ,
            **toolchain()[1],
            "CARGO_TARGET_DIR": str(env_target),
            # Verdicts read panic text and its source location, which need no debug info.
            "CARGO_PROFILE_DEV_DEBUG": "0",
        }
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
        except subprocess.TimeoutExpired as expired:
            expired.pid = child.pid
            with self.lock:
                self.kill(child)
            # Reap only the child: a process that left the group can hold the
            # pipes open, and waiting for them would hang this thread.
            child.wait()
            child.stdout.close()
            child.stderr.close()
            with self.lock:
                self.children.discard(child)
            raise
        # Any other exception leaves the child registered for `stop` to kill.
        with self.lock:
            self.children.discard(child)
        finished = subprocess.CompletedProcess(command, child.returncode, stdout, stderr)
        finished.pid = child.pid
        return finished

    @staticmethod
    def kill(child: subprocess.Popen) -> None:
        # Once the leader is reaped its group id may belong to someone else.
        if child.returncode is None:
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass

    def stop(self) -> None:
        with self.lock:
            self.stopping = True
            for child in self.children:
                self.kill(child)


SUPERVISOR = Supervisor()

# One blank or comment, literal, name or sign of Rust: enough to pair the
# braces that are code, not those inside a string, a character or a comment.
LEXEME = re.compile(
    r"""(?P<gap>\s+|//[^\n]*|/\*)"""
    r"""|[bc]?r(?P<hashes>\#*)".*?"(?P=hashes)"""
    r"""|(?P<string>[bc]?"(?:\\.|[^"\\])*")"""
    r"""|b?'(?:\\(?:u\{[^}]*\}|x..|.)|[^'\\])'"""
    r"""|'?\w+|.""",
    re.DOTALL,
)


def lex(text: str):
    """Yield `(match, end)` for each lexeme; Rust's block comments nest."""
    position = 0
    while position < len(text):
        lexeme = LEXEME.match(text, position)
        position = lexeme.end()
        depth = 1 if lexeme.group() == "/*" else 0
        while depth:
            bound = re.compile(r"/\*|\*/").search(text, position)
            depth += 1 if bound.group() == "/*" else -1
            position = bound.end()
        yield lexeme, position


def squeeze(code: str) -> str:
    """`code` on one line, so a version placed above the original moves no
    line below it and a failure still reports the source line people know."""
    line = []
    for lexeme, _ in lex(code):
        if lexeme["gap"] is not None:
            line.append(" ")
        elif lexeme["string"] is not None:
            line.append(re.sub(r"\\\n\s*", "", lexeme.group()).replace("\n", "\\n"))
        else:
            line.append(lexeme.group())
    return "".join(line)


def function_bodies(text: str) -> list[tuple[int, int]]:
    """Where each outermost function's braces open and close, leaving out the
    two kinds that cannot hold a second version of themselves: a `const fn`
    cannot ask which case is running, and the versions of a function returning
    `impl Trait` would have different types.
    """
    code = [(lexeme.group(), lexeme.start()) for lexeme, _ in lex(text) if lexeme["gap"] is None]
    bodies, index = [], 0
    while index + 1 < len(code):
        if code[index][0] != "fn" or not code[index + 1][0].isidentifier():
            index += 1
            continue
        plain = index == 0 or code[index - 1][0] != "const"
        depth = 0
        while depth or code[index][0] not in ("{", ";"):
            depth += (code[index][0] in ("(", "[")) - (code[index][0] in (")", "]"))
            plain = plain and (depth > 0 or code[index][0] != "impl")
            index += 1
        if code[index][0] == ";":
            continue
        opening = code[index][1]
        depth = 1
        while depth:
            index += 1
            depth += (code[index][0] == "{") - (code[index][0] == "}")
        if plain:
            bodies.append((opening, code[index][1] + 1))
    return bodies


def enclosing(bodies: list[tuple[int, int]], text: str, before: str) -> tuple[int, int] | None:
    at = text.index(before)
    return next((body for body in bodies if body[0] < at and at + len(before) < body[1]), None)


# Added to each planted crate's root in the copy. A test's process is named by
# its own id; the devtrim it starts, often with a cleared environment, by its
# parent's; one it starts through `script`, for a terminal, by the process above
# that. A process named by none runs the unedited code, so a switch that does
# not reach a mutant reports it as MISSED, never as proof.
SWITCH = """
mod planted {
    pub(crate) fn running() -> usize {
        fn case(process: &str) -> Option<usize> {
            std::fs::read_to_string(format!("@RUNNING@/{}", process.trim())).ok()?.parse().ok()
        }
        static RUNNING: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        *RUNNING.get_or_init(|| {
            let parent = std::os::unix::process::parent_id().to_string();
            case(&std::process::id().to_string())
                .or_else(|| case(&parent))
                .or_else(|| {
                    let ps = std::process::Command::new("/bin/ps").args(["-o", "ppid=", "-p", &parent]).output();
                    case(&String::from_utf8(ps.ok()?.stdout).ok()?)
                })
                .unwrap_or(0)
        })
    }
}
"""
# Writes the case number under the process id the test is about to have.
LAUNCH = 'printf %s "$1" > "$0/$$" && shift && exec "$@"'


def plant(text: str, numbered: list[tuple[int, Case]]) -> tuple[str, list[tuple[int, int, int]]]:
    """`text` with every case compiled in, and the bytes each one occupies.

    Each function the cases edit becomes a choice between its edited versions
    and, when none of them is running, its original body.
    """
    bodies = function_bodies(text)
    versions: dict[tuple[int, int], dict[int, str]] = {}
    for number, case in numbered:
        for before, after in case.edits:
            body = enclosing(bodies, text, before)
            edited = versions.setdefault(body, {})
            edited[number] = edited.get(number, text[slice(*body)]).replace(before, after, 1)
    planted, spans, position = b"", [], 0
    for body in sorted(versions):
        planted += (text[position : body[0]] + "{ match crate::planted::running() { ").encode()
        for number, version in versions[body].items():
            start = len(planted)
            planted += f"{number} => {squeeze(version)} ".encode()
            spans.append((start, len(planted), number))
        planted += f"_ => {text[slice(*body)]} }} }}".encode()
        position = body[1]
    return (planted + text[position:].encode()).decode(), spans


class Build(NamedTuple):
    """The test binaries of one build, or what stopped it."""

    binaries: dict[tuple[str, str], Path]
    errors: list[dict]

    def explain(self) -> str:
        return "\n".join(error["rendered"] for error in self.errors[:3])


def build(workspace: Path, target_dir: Path, deadline: float, programs: set[tuple[str, str]]) -> Build:
    """Compile the named test programs, and the devtrim they run."""
    binaries: dict[tuple[str, str], Path] = {}
    errors: list[dict] = []
    for package in sorted({package for package, _ in programs}):
        wanted = sorted(name for owner, name in programs if owner == package)
        selection = [word for name in wanted for word in (["--lib"] if name == "lib" else ["--test", name])]
        result = SUPERVISOR.run(
            [
                *toolchain()[0], "test", "--locked", "--offline", "--package", package,
                *selection, "--all-features", "--no-run", "--message-format=json",
            ],
            workspace,
            target_dir,
            max(1.0, deadline - time.monotonic()),
        )
        for line in result.stdout.splitlines():
            if not line.startswith("{"):
                continue
            message = json.loads(line)
            if message["reason"] == "compiler-message" and message["message"]["level"] == "error":
                errors.append(message["message"])
            elif message["reason"] == "compiler-artifact" and message["executable"]:
                kind, name = message["target"]["kind"], message["target"]["name"]
                name = "lib" if kind == ["lib"] else name if kind == ["test"] else None
                if name in wanted:
                    binaries[(package, name)] = Path(message["executable"])
        if result.returncode != 0 and not errors:
            errors.append({"rendered": "\n".join(result.stderr.splitlines()[-20:]), "spans": []})
    return Build({} if errors else binaries, errors)


class Run(NamedTuple):
    """One test of one binary, with one case running, or 0 for none."""

    number: int
    binary: Path
    test: str


def execute(run: Run, scratch: Path) -> tuple[subprocess.CompletedProcess | None, float]:
    """The finished test, or None when it ran out of time, and its seconds."""
    started = time.monotonic()
    running = scratch / "running"
    command = [str(run.binary), "--exact", "--nocapture", run.test]
    try:
        result = SUPERVISOR.run(
            ["/bin/sh", "-c", LAUNCH, str(running), str(run.number), *command],
            REPOSITORY,
            scratch / "cargo-target",
            TEST_TIMEOUT_SECONDS,
        )
        process = result.pid
    except subprocess.TimeoutExpired as expired:
        result, process = None, expired.pid
    # A later process may be given the same id.
    (running / str(process)).unlink(missing_ok=True)
    return result, time.monotonic() - started


def baseline_error(result: subprocess.CompletedProcess | None) -> str | None:
    """Why a test proves nothing by failing later: it must pass alone now."""
    if result is None:
        return "baseline test timed out"
    selected = re.search(r"running (\d+) test", result.stdout)
    if selected is None or selected.group(1) != "1":
        return f"expected exactly one test, ran {selected.group(1) if selected else 'none'}"
    return "baseline test already fails" if result.returncode != 0 else None


def verdict(case: Case, test: str, result: subprocess.CompletedProcess | None) -> tuple[bool, str]:
    """Whether the named assertion caught the mutant, and the line that says so."""
    if result is None:
        return False, f"ERROR {case.name}: mutant test timed out ({test})"
    if result.returncode == 0:
        return False, f"MISSED {case.name}: boundary violation survived ({test})"
    output = result.stdout + result.stderr
    if case.marker not in output:
        return False, (
            f"ERROR {case.name}: {test} failed, but not at the named "
            f"assertion '{case.marker}' — a different check refused, so "
            f"this is not proof the boundary is covered\n{output}"
        )
    location = re.search(r"((?:src|tests|crates)/[^\s:]+:\d+)", output)
    return True, (
        f"CAUGHT {case.name}: {test.rsplit('::', 1)[-1]}"
        f" at {location.group(1) if location else 'unknown'}"
    )


def main() -> int:
    """Every exit path removes the scratch tree.

    `fail()` exits through `SystemExit`, a build can raise `TimeoutExpired`,
    and SIGTERM, SIGHUP and SIGINT raise `SystemExit` in the main thread, so
    cleanup cannot live at the end of the happy path: each early exit would
    otherwise leave a full source copy and an `--all-features` debug build
    under `target/`. The likeliest failures — `--offline` without a fetched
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
    previous = {signum: signal.signal(signum, stop_on_signal) for signum in STOP_SIGNALS}
    scratch = None
    try:
        scratch = create_scratch()
        return run_cases(scratch, select_cases(prefix, shard), jobs)
    finally:
        # A second signal must not interrupt the cleanup it would ask for.
        for signum in previous:
            signal.signal(signum, signal.SIG_IGN)
        SUPERVISOR.stop()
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


def check_markers() -> None:
    """The marker check is a substring match, so a marker or any other `PV` tag
    that extends another marker would let one guard's failure prove the other.
    """
    markers = {case.marker for case in CASES}
    tags = {marker: "the table" for marker in markers}
    for source in sorted(source for folder in ("src", "tests", "crates") for source in (REPOSITORY / folder).rglob("*.rs")):
        for tag in re.findall(r"PV [A-Za-z0-9_./-]+", source.read_text()):
            # A tag ending a sentence must not read as one with a longer name.
            tags.setdefault(tag.rstrip(".-"), str(source.relative_to(REPOSITORY)))
    for tag, place in tags.items():
        for marker in markers:
            if tag != marker and tag.startswith(marker):
                fail(f"ERROR: tag {tag!r} in {place} extends marker {marker!r}")


def run_cases(scratch: Path, cases: list[Case], jobs: int) -> int:
    check_markers()
    started = time.monotonic()
    deadline = started + BASELINE_SECONDS + SECONDS_PER_CASE * len(cases)
    workspace, target_dir = scratch / "src-copy", scratch / "cargo-target"
    workspace.mkdir()
    (scratch / "running").mkdir()
    for entry in SOURCE_INPUTS:
        source = REPOSITORY / entry
        copy = shutil.copytree if source.is_dir() else shutil.copy2
        copy(source, workspace / entry)

    pristine = {case.relative_path: (workspace / case.relative_path).read_text() for case in cases}
    # Refactors can invalidate a binding without changing the guarded behavior.
    # Detect every stale binding before paying for a build.
    for case in cases:
        for before, _ in case.edits:
            occurrences = pristine[case.relative_path].count(before)
            if occurrences != 1:
                fail(
                    f"ERROR {case.name}: expected exactly one replacement site, "
                    f"found {occurrences} — the guarded code moved or changed shape"
                )

    # A case edits functions, and is compiled into the shared build, or
    # something with no body to choose between, and is then built on its own.
    numbered = dict(enumerate(cases, 1))
    bodies = {
        path: function_bodies(text) if path.startswith(("src/", "crates/")) else []
        for path, text in pristine.items()
    }
    shared = {
        number
        for number, case in numbered.items()
        if all(enclosing(bodies[case.relative_path], pristine[case.relative_path], before) for before, _ in case.edits)
    }
    roots = {workspace / "src/lib.rs", *workspace.glob("crates/*/src/lib.rs")}
    originals = {path: path.read_text() for path in roots | {workspace / path for path in pristine}}
    switch = SWITCH.replace("@RUNNING@", str(scratch / "running"))
    programs = {case.program for case in cases}
    while True:
        spans: dict[str, list[tuple[int, int, int]]] = {}
        for path, original in originals.items():
            relative = str(path.relative_to(workspace))
            planted, spans[relative] = plant(
                original, [(n, c) for n, c in numbered.items() if n in shared and c.relative_path == relative]
            )
            path.write_text(planted + (switch if path in roots else ""))
        everything = build(workspace, target_dir, deadline, programs)
        if everything.binaries:
            break
        # Rustc names the bytes it refused; those versions leave the shared
        # build, and their own build below reports what is wrong with them.
        refused = {
            number
            for error in everything.errors
            for span in error["spans"]
            for start, end, number in spans.get(span["file_name"], [])
            if start <= span["byte_start"] < end
        }
        if not refused:
            fail(f"{everything.explain()}\nERROR: the unmutated copy did not compile; gate cannot run")
        shared -= refused
    built = time.monotonic()

    # Every named test must pass before it can prove anything by failing.
    baseline = list(dict.fromkeys((case.program, test) for case in cases for test in case.paths))
    proofs = [(case, test, number) for number, case in numbered.items() if number in shared for test in case.paths]
    runs = [Run(0, everything.binaries[program], test) for program, test in baseline] + [
        Run(number, everything.binaries[case.program], test) for case, test, number in proofs
    ]
    caught, failures, slowest = 0, [], []
    with ThreadPool(jobs) as pool:
        finished = pool.imap(lambda run: execute(run, scratch), runs)
        for (_, test), (result, seconds) in zip(baseline, finished):
            slowest.append((seconds, f"baseline {test}"))
            if problem := baseline_error(result):
                fail(f"ERROR {test}: {problem}\n{result.stdout + result.stderr if result else ''}")
        for (case, test, _), (result, seconds) in zip(proofs, finished):
            slowest.append((seconds, case.name))
            proven, line = verdict(case, test, result)
            caught += proven
            print(line, flush=True) if proven else failures.append(line)
    tested = time.monotonic()

    alone = [case for number, case in numbered.items() if number not in shared]
    for case in alone:
        path = workspace / case.relative_path
        planted = path.read_text()
        edited = pristine[case.relative_path]
        for before, after in case.edits:
            edited = edited.replace(before, after, 1)
        path.write_text(edited + (switch if path in roots else ""))
        mutant = build(workspace, target_dir, deadline, {case.program})
        path.write_text(planted)
        if not mutant.binaries:
            failures.append(f"{mutant.explain()}\nERROR {case.name}: mutant did not compile")
            continue
        for test in case.paths:
            result, _ = execute(Run(0, mutant.binaries[case.program], test), scratch)
            proven, line = verdict(case, test, result)
            caught += proven
            print(line, flush=True) if proven else failures.append(line)

    # Where the time went goes to stderr, so stdout stays the proof record.
    print(
        f"timing: {time.monotonic() - started:.1f}s wall: {built - started:.1f}s building {len(shared)} case(s) "
        f"together, {tested - built:.1f}s running {len(runs)} test(s) on {jobs} job(s), "
        f"{time.monotonic() - tested:.1f}s on {len(alone)} case(s) built alone",
        *(f"timing: slow {name}: {seconds:.1f}s" for seconds, name in sorted(slowest, reverse=True)[:5]),
        sep="\n",
        file=sys.stderr,
    )
    expected = sum(len(case.tests) for case in cases)
    if failures or caught != expected:
        print(*failures, f"planted-violations: {caught} of {expected} test runs proven", sep="\n", file=sys.stderr)
        return 1
    print(f"planted-violations: {caught} boundary/ies proven covered")
    return 0


if __name__ == "__main__":
    sys.exit(main())
