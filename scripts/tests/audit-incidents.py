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
import subprocess
import sys
from pathlib import Path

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
    text = Path("scripts/tests/planted-violations.py").read_text(encoding="utf-8")
    policy = Path("scripts/tests/workflow-policy.rb").read_text(encoding="utf-8")
    refusals = re.findall(r'"([^"]+)"\],$', policy.partition("--plant")[2], re.MULTILINE)
    return set(re.findall(r'^\s*name="([^"]+)",$', text, re.MULTILINE)) | {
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
            problem = None
        else:
            problem = test_problem(catcher, tests, definitions)
        if problem:
            failures.append(f"{label}: Catcher `{catcher}` {problem}")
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
    failures = audit(ledger.read_text(encoding="utf-8"))
    for failure in failures:
        print(f"FAIL {failure}")
    if failures:
        return 1
    print(f"audit-incidents: {len(rows(ledger.read_text(encoding='utf-8')))} incident(s), each with a live catcher")
    return 0


if __name__ == "__main__":
    sys.exit(main())
