#!/usr/bin/env python3
"""Prove audit-incidents.py refuses each kind of broken ledger row.

Each control plants one defect in a copy of docs/incidents.md and requires the
audit to exit 1 naming it; the unmodified ledger must pass. The first control
replays the real drift the ledger exists for: 33fe4e2's VM-disk test, removed
in 0.11.0 without anything noticing.
"""

import contextlib
import functools
import importlib.util
import io
import subprocess
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

AUDIT = Path(__file__).with_name("audit-incidents.py")
LEDGER = Path("docs/incidents.md").read_text(encoding="utf-8")
D01 = "| 33fe4e2 | docker/info-only |"
D07 = "| D-07 | 0.15.0 |"

CONTROLS = [
    (
        "removed catcher (0.11.0 drift)",
        (D01, "| 33fe4e2 | apply_skips_the_report_only_vm_disk_finding_instead_of_refusing_it |"),
        "is neither a planted case nor a test `cargo test` runs",
    ),
    ("unknown planted case", ("| git/signature-program |", "| git/signature-programs |"), "neither a planted case"),
    ("healthy page is not a negative control", ("| pageload/latepaint.html |", "| pageload/good.html |"), "neither a planted case"),
    ("ignored test", ("| cf7962b | journal-stop/model |", "| cf7962b | concurrent_writer_child |"), "neither a planted case"),
    (
        "ambiguous partial test path",
        ("| cf7962b | journal-stop/model |", "| cf7962b | tests::active_build_cwd_skips_repo_and_refuses_apply |"),
        "name it by its full path",
    ),
    ("helper fn, not a test", ("| every_lockfile_pins_the_version_cargo_toml_declares |", "| locked_version |"), "neither a planted case"),
    ("skipped ID", (D07, "| D-99 | 0.15.0 |"), "expected D-07 in ledger order"),
    ("duplicate ID", (D07, "| D-06 | 0.15.0 |"), "duplicate ID"),
    ("malformed ID", (D07, "| I-7 | 0.15.0 |"), "ID must look like D-01"),
    ("unknown version", (D07, "| D-07 | 0.15.9 |"), "is no CHANGELOG.md version"),
    ("missing commit", ("| cf7962b |", "| 0000000 |"), "not a commit reachable from HEAD"),
    ("not a commit", ("| cf7962b |", "| main |"), "not a commit reachable from HEAD"),
    ("no commit on a shipped row", ("| cf7962b |", "| — |"), "allowed only for an in-flight release"),
    ("missing cell", ("| cf7962b | journal-stop/model |", "| journal-stop/model |"), "cells, expected 5"),
    (
        "empty class",
        ("| A stop between the stop check and uv's lock left `<cache>/.lock` with no journal record |", "|  |"),
        "Class is empty",
    ),
    ("renamed header", ("| ID | Shipped |", "| Id | Shipped |"), "header must be"),
    ("no ledger section", ("\n## Ledger\n", "\n## Rows\n"), "no `## Ledger` section"),
]


def run(ledger: str) -> subprocess.CompletedProcess:
    with tempfile.NamedTemporaryFile("w", suffix=".md", delete=False, encoding="utf-8") as handle:
        handle.write(ledger)
        path = Path(handle.name)
    try:
        return subprocess.run(
            [sys.executable, "-B", str(AUDIT), "--ledger", str(path)],
            capture_output=True,
            text=True,
        )
    finally:
        path.unlink()


def run_in_process(ledger: str, module) -> subprocess.CompletedProcess:
    with tempfile.NamedTemporaryFile("w", suffix=".md", delete=False, encoding="utf-8") as handle:
        handle.write(ledger)
        path = Path(handle.name)
    stdout, stderr = io.StringIO(), io.StringIO()
    saved_argv = sys.argv
    sys.argv = [str(AUDIT), "--ledger", str(path)]
    try:
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            returncode = module.main()
        return subprocess.CompletedProcess(sys.argv, returncode, stdout.getvalue(), stderr.getvalue())
    finally:
        sys.argv = saved_argv
        path.unlink()


def load_audit():
    spec = importlib.util.spec_from_file_location("audit_incidents", AUDIT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def refused(name: str, failures: list[str], expected: str) -> int:
    if not any(expected in failure for failure in failures):
        print(f"FAIL {name}: expected {expected!r}, got {failures}")
        return 1
    print(f"REFUSED {name}")
    return 0


def module_failures(module) -> int:
    """Defects a ledger edit alone cannot plant: a tagged declared version, a
    namesake compiled out beside one that runs, and a test listing that fails."""
    count = 0
    committed = subprocess.check_output(["git", "show", "HEAD:docs/incidents.md"], text=True)
    shortened = committed.rstrip().rsplit("\n", 1)[0]
    count += refused("dropped last row", module.audit(shortened), "missing incident rows")
    # A new commit can remove an incident and leave the ledger above the
    # original 48-row baseline. Simulate its predecessor having one more row.
    previous = LEDGER.rstrip() + f"\n| D-{len(module.rows(LEDGER)) + 1:02d} | Unreleased | Extra | — | docker/info-only |\n"
    real_output = subprocess.check_output

    def history_with_removal(command, **options):
        if command[:2] == ["git", "log"] and command[-1] == "docs/incidents.md":
            return "current\nprevious\n"
        if command[:2] == ["git", "show"]:
            return {"current:docs/incidents.md": LEDGER, "previous:docs/incidents.md": previous}[command[-1]]
        return real_output(command, **options)

    with patch.object(module.subprocess, "check_output", side_effect=history_with_removal):
        count += refused("dropped committed row", module.audit(LEDGER), "missing incident rows")
    # Assign a live, but unrelated, control to every incident. Counting references
    # instead of distinct controls would credit this ledger with 100% coverage.
    repeated = "\n".join(
        line.rsplit("|", 2)[0] + "| docker/info-only |" if line.startswith("| D-") else line
        for line in LEDGER.splitlines()
    )
    count += refused("reused control", module.audit(repeated), "below 90%")
    history = Path("docs/bug-properties.md").read_text(encoding="utf-8")
    checks = module.planted_cases(), module.runnable_tests()
    count += refused("missing history", module.history_problems("", *checks), "missing historical fixes")
    stale = history.replace("scripts/perf/site.py", "scripts/perf/nonexistent.py")
    count += refused("stale history", module.history_problems(stale, *checks), "186856c: no live CI check")
    planted = LEDGER.replace(D07, "| D-07 | 0.17.1 |").replace("| cf7962b |", "| — |")
    with patch.object(module, "declared_version", return_value="0.17.1"):
        count += refused("tagged declared version", module.audit(planted), "allowed only for an in-flight release")

    name = "active_build_cwd_skips_repo_and_refuses_apply"
    real = module.runnable_tests()
    namesakes = [path for path in real if path.endswith(f"::{name}")]
    planted = LEDGER.replace("| cf7962b | journal-stop/model |", f"| cf7962b | {name} |")
    with patch.object(module, "runnable_tests", return_value=[path for path in real if path not in namesakes[1:]]):
        count += refused("namesake compiled out", module.audit(planted), "name it by its full path")

    # Exercise a real lookup on a fresh module, even after a successful listing.
    module = load_audit()
    real_run = module.subprocess.run

    class FailingCargo:
        @staticmethod
        def run(command, **options):
            if command[0] == "cargo":
                return subprocess.CompletedProcess(command, 101, "", "error: could not compile")
            return real_run(command, **options)

    module.subprocess = FailingCargo
    count += refused("test listing fails", module.audit(LEDGER), "failed")
    return count


MODULE_CONTROLS = 8


def main() -> int:
    # Only the ledger changes across these controls. Keep one snapshot per run.
    module = load_audit()
    module.runnable_tests = functools.cache(module.runnable_tests)
    module.function_counts = functools.cache(module.function_counts)
    module.head_commits = functools.cache(module.head_commits)
    failures = module_failures(module)
    original = run(LEDGER)
    if original.returncode != 0:
        print(f"FAIL the unmodified ledger must pass:\n{original.stdout}{original.stderr}")
        failures += 1
    for index, (name, (before, after), expected) in enumerate(CONTROLS):
        if LEDGER.count(before) != 1:
            print(f"FAIL {name}: anchor {before!r} must occur exactly once")
            failures += 1
            continue
        planted = LEDGER.replace(before, after)
        # Exercise the real subprocess CLI for the first refusal, then reuse
        # the verified runnable test list for remaining ledger mutations.
        result = run(planted) if index == 0 else run_in_process(planted, module)
        if result.returncode != 1 or expected not in result.stdout:
            print(f"FAIL {name}: expected exit 1 naming {expected!r}, got {result.returncode}:\n{result.stdout}{result.stderr}")
            failures += 1
        else:
            print(f"REFUSED {name}")
    if failures:
        return 1
    print(f"audit-incidents-controls: {len(CONTROLS) + MODULE_CONTROLS} planted defect(s) refused")
    return 0


if __name__ == "__main__":
    sys.exit(main())
