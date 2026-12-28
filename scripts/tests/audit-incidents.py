#!/usr/bin/env python3
"""Check docs/incidents.md: every row's version, commit and catcher must exist.

usage: audit-incidents.py [--ledger PATH | --commits]

Run from the repository root; it needs full Git history. The ledger defaults
to docs/incidents.md, and the controls pass a planted copy. `--commits` only
checks that every row names a commit, which `scripts/release.sh` asks before it
tags: the full audit lets a row wait for one until its version is tagged.
"""

# `scripts/release.sh` may find the `python3` of macOS, 3.9, which cannot evaluate `str | None`.
from __future__ import annotations

import concurrent.futures
from collections import Counter
import json
import re
import runpy
import subprocess
import sys
from pathlib import Path

MINIMUM_PERCENT = 90
HISTORY_THROUGH = "8964ee953a17377536357779e82bd80f1f95d61c"
# Two vendor claims, the archived video project and the offline film suite.
OUTSIDE_CI = {"d82c8af", "af8d7b1", "4950841", "4d99624"}
HEADER = ["ID", "Shipped", "Class", "Commit", "Catcher"]
NO_COMMIT = "—"
COMMIT = r"[0-9a-f]{7,40}"


def rows(ledger: str) -> list[list[str]]:
    body = ledger.split("\n## Ledger\n", 1)
    if len(body) != 2:
        raise ValueError("no `## Ledger` section")
    # Every line, so a row without its first pipe is judged instead of passed over.
    table = [line for line in body[1].splitlines() if line.strip()]
    if len(table) < 3:
        raise ValueError("the ledger table has no rows")
    cells = [[cell.strip() for cell in line.strip().strip("|").split("|")] for line in table]
    if cells[0] != HEADER:
        raise ValueError(f"header must be {' | '.join(HEADER)}")
    if not all(re.fullmatch(r":?-+:?", cell) for cell in cells[1]) or len(cells[1]) != len(HEADER):
        raise ValueError("second line must separate the header")
    return cells[2:]


def recorded_incidents() -> int:
    """Check uncommitted edits against HEAD and a PR merge against its base.

    Follow the first parent so superseded drafts on a PR branch don't set
    the minimum. Skip commits that didn't change the ledger.
    """
    revisions = subprocess.check_output(
        ["git", "log", "--first-parent", "-2", "--format=%H", "--", "docs/incidents.md"],
        text=True,
    ).splitlines()
    return max(
        len(rows(subprocess.check_output(["git", "show", f"{rev}:docs/incidents.md"], text=True)))
        for rev in revisions
    )


def changelog_versions() -> set[str]:
    text = Path("CHANGELOG.md").read_text(encoding="utf-8")
    return set(re.findall(r"^## \[([^\]]+)\]", text, re.MULTILINE))


def declared_version() -> str:
    text = Path("Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^version = "([^"]+)"', text, re.MULTILINE)
    if not match:
        raise ValueError("Cargo.toml declares no version")
    return match.group(1)


def planted_cases() -> set[str]:
    cases = runpy.run_path("scripts/tests/planted-violations.py")["CASES"]
    browser = runpy.run_path("scripts/tests/pageload-controls.py")
    negative_pages = {
        f"pageload/{page}" for page, code in browser["EXPECTED"].items()
        if code in (1, 2) and page in browser["PAGES"]
    }
    policy = Path("scripts/tests/workflow-policy.rb").read_text(encoding="utf-8")
    refusals = re.findall(r'"([^"]+)"\],$', policy.partition("--plant")[2], re.MULTILINE)
    return {case.name for case in cases} | negative_pages | {
        f"workflow-policy/{refusal}" for refusal in refusals
    }


def runnable_tests() -> list[str]:
    """The full paths of what `cargo test` runs, asked of the test harness
    itself: a test compiled out (a `cfg`, a file no module declares) is never
    listed, and an `#[ignore]`d one is listed again under `--ignored`."""

    command = [
        "cargo",
        "test",
        "--locked",
        "--all-targets",
        "--all-features",
        "--quiet",
        "--no-run",
        "--message-format=json",
    ]
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode != 0:
        raise ValueError(f"`{' '.join(command)}` failed:\n{result.stderr[-2000:]}")
    executables: list[str] = []
    for line in result.stdout.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if (
            message.get("reason") == "compiler-artifact"
            and message.get("profile", {}).get("test")
            and message.get("executable")
        ):
            executables.append(message["executable"])

    def list_binary(executable: str) -> tuple[list[str], set[str]]:
        all_res = subprocess.run([executable, "--list"], capture_output=True, text=True)
        if all_res.returncode != 0:
            raise ValueError(f"`{executable} --list` failed:\n{all_res.stderr[-2000:]}")
        ign_res = subprocess.run([executable, "--list", "--ignored"], capture_output=True, text=True)
        if ign_res.returncode != 0:
            raise ValueError(f"`{executable} --list --ignored` failed:\n{ign_res.stderr[-2000:]}")
        all_tests = [
            line.removesuffix(": test")
            for line in all_res.stdout.splitlines()
            if line.endswith(": test")
        ]
        ignored = {
            line.removesuffix(": test")
            for line in ign_res.stdout.splitlines()
            if line.endswith(": test")
        }
        return all_tests, ignored

    tests: list[str] = []
    ignored_all: set[str] = set()
    if executables:
        with concurrent.futures.ThreadPoolExecutor(max_workers=min(8, len(executables))) as pool:
            for all_tests, ignored in pool.map(list_binary, executables):
                tests.extend(all_tests)
                ignored_all.update(ignored)
    return [path for path in tests if path not in ignored_all]


def function_counts() -> Counter[str]:
    names = re.compile(r"\bfn\s+([^\s<(]+)\s*[<(]")
    counts: Counter[str] = Counter()
    for root in (Path("src"), Path("tests")):
        for path in root.rglob("*.rs"):
            counts.update(names.findall(path.read_text(encoding="utf-8")))
    return counts


def test_problem(catcher: str, tests: list[str], definitions: Counter[str]) -> str | None:
    """A catcher names exactly one test that runs. A bare name defined twice
    must be qualified, or a namesake still running would hide a copy that no
    longer does."""
    matches = [path for path in tests if path == catcher or path.endswith(f"::{catcher}")]
    if not matches:
        return "is neither a planted case nor a test `cargo test` runs"
    if len(matches) > 1:
        return f"matches {len(matches)} tests `cargo test` runs; name it by its full path"
    if "::" not in catcher and definitions[catcher] > 1:
        return f"is defined {definitions[catcher]} times but `cargo test` runs one; name it by its full path"
    return None


def tagged(version: str) -> bool:
    result = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"refs/tags/v{version}"], capture_output=True
    )
    return result.returncode == 0


def head_commits() -> list[str]:
    result = subprocess.run(["git", "rev-list", "HEAD"], capture_output=True, text=True)
    if result.returncode != 0:
        return []
    return result.stdout.splitlines()


def reachable(commit: str, commits: list[str] | None = None) -> bool:
    if not re.fullmatch(COMMIT, commit):
        return False
    if commits:
        matches = [sha for sha in commits if sha.startswith(commit)]
        if len(matches) == 1:
            return True
    resolved = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"{commit}^{{commit}}"],
        capture_output=True,
        text=True,
    )
    if resolved.returncode != 0:
        return False
    ancestor = subprocess.run(
        ["git", "merge-base", "--is-ancestor", resolved.stdout.strip(), "HEAD"],
        capture_output=True,
    )
    return ancestor.returncode == 0


def history_problems(document: str, planted: set[str], tests: list[str]) -> list[str]:
    """Match the historical audit to Git, independently of the incident ledger."""
    history = subprocess.check_output(
        ["git", "log", "--format=%H %s", HISTORY_THROUGH], text=True
    )
    fixes = {line[:7] for line in history.splitlines() if line[41:].startswith("fix")}
    gates = Path(".github/workflows/gates.yml").read_text(encoding="utf-8")
    # workflow-policy.rb checks that these lines execute unconditionally.
    scripts = set(re.findall(r"^ +(?:bash|python3 -B) (?:\.\./)?(scripts/\S+)", gates, re.MULTILINE))
    names = Counter(test.split("::")[-1] for test in tests)
    live = planted | scripts | set(tests) | {name for name in names if names[name] == 1}
    failures = []
    for line in document.splitlines():
        if not line.startswith("| "):
            continue
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if cells[0] not in fixes:
            continue  # includes references from pre-squash branches
        sha = cells[0]
        fixes.remove(sha)
        if sha in OUTSIDE_CI:
            continue
        catcher = cells[3] if len(cells) == 5 else ""
        candidates = set(re.findall(r"[\w./:-]+", catcher)) | {catcher.strip("`")}
        if not candidates & live:
            failures.append(f"{sha}: no live CI check in docs/bug-properties.md")
    if fixes:
        failures.append(f"missing historical fixes: {', '.join(sorted(fixes))}")
    return failures


def audit(ledger: str) -> list[str]:
    failures = []
    try:
        table = rows(ledger)
    except ValueError as error:
        return [str(error)]
    versions = changelog_versions()
    declared = declared_version()
    # The version Cargo.toml declares is in flight only until it is tagged.
    in_flight = {"Unreleased"} | ({declared} if not tagged(declared) else set())
    try:
        planted, tests = planted_cases(), runnable_tests()
    except ValueError as error:
        return [str(error)]
    commits = head_commits()
    definitions = function_counts()
    history = Path("docs/bug-properties.md").read_text(encoding="utf-8")
    failures.extend(history_problems(history, planted, tests))
    minimum = recorded_incidents()
    if len(table) < minimum:
        failures.append(f"missing incident rows: expected at least {minimum}")
    controls = set()
    seen = set()
    for number, cells in enumerate(table, start=1):
        if len(cells) != len(HEADER):
            failures.append(f"row {number}: {len(cells)} cells, expected {len(HEADER)}")
            continue
        identifier, shipped, kind, commit, catcher = cells
        label = identifier or f"row {number}"
        if not re.fullmatch(r"D-\d{2,}", identifier):
            failures.append(f"{label}: ID must look like D-01")
        elif identifier in seen:
            failures.append(f"{label}: duplicate ID")
        elif identifier != f"D-{number:02d}":
            failures.append(f"{label}: expected D-{number:02d} in ledger order")
        seen.add(identifier)
        if shipped not in versions:
            failures.append(f"{label}: Shipped `{shipped}` is no CHANGELOG.md version")
        if not kind:
            failures.append(f"{label}: Class is empty")
        if commit == NO_COMMIT:
            if shipped not in in_flight:
                failures.append(f"{label}: `{NO_COMMIT}` is allowed only for an in-flight release, not {shipped}")
        elif not reachable(commit, commits):
            failures.append(f"{label}: Commit `{commit}` is not a commit reachable from HEAD")
        if catcher in planted:
            controls.add(catcher)
            problem = None
        else:
            problem = test_problem(catcher, tests, definitions)
        if problem:
            failures.append(f"{label}: Catcher `{catcher}` {problem}")
    if 100 * len(controls) < MINIMUM_PERCENT * len(table):
        failures.append(
            f"distinct planted controls cover {len(controls)}/{len(table)} incidents, "
            f"below {MINIMUM_PERCENT}%"
        )
    return failures


def rows_without_commit(ledger: str) -> list[str]:
    return [
        cells[0] or f"row {number}"
        for number, cells in enumerate(rows(ledger), start=1)
        if len(cells) != len(HEADER) or not re.fullmatch(COMMIT, cells[3])
    ]


def main() -> int:
    args = sys.argv[1:]
    ledger = Path("docs/incidents.md")
    if args == ["--commits"]:
        try:
            missing = rows_without_commit(ledger.read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            print(f"ERROR: cannot read {ledger}: {error}")
            return 1
        if missing:
            print(f"ERROR: {ledger} names no commit for: {', '.join(missing)}")
        return 1 if missing else 0
    if args[:1] == ["--ledger"] and len(args) == 2:
        ledger = Path(args[1])
    elif args:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    contents = ledger.read_text(encoding="utf-8")
    failures = audit(contents)
    for failure in failures:
        print(f"FAIL {failure}")
    if failures:
        return 1
    table = rows(contents)
    controls = {row[-1] for row in table} & planted_cases()
    print(f"audit-incidents: {len(table)} incident(s), each with a live catcher, "
          f"{len(controls)} distinct planted controls ({100 * len(controls) / len(table):.1f}%)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
