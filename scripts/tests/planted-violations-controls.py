#!/usr/bin/env python3
"""Prove scripts/tests/planted-violations.py reports every planted fault.

The harness compiles every mutant into one build and tells each test process
which one it proves, so it could be wrong in ways a failing test would hide.
This runs the real harness on a doctored table. Three real cases are the
positive controls and must be caught: a unit test, a test that starts devtrim
with a cleared environment, and a case with a build of its own. A no-op
mutant, one that does not compile, a marker that never appears, a case whose
number never reaches its test, and a test that cannot start must each be
reported as a failure, never as proof.

Before anything is built it also proves that the planted source differs from
the real one by the table's edits only, and the CI split: for every shard
count the harness accepts, the shards of the real table are disjoint,
balanced, in table order and together the whole table; a malformed `--shard`
spec refuses; and `main` runs exactly the shard it was given.
"""

from __future__ import annotations

import contextlib
import importlib.util
import io
import os
import sys
import tempfile
from pathlib import Path

HARNESS_PATH = Path(__file__).resolve().parent / "planted-violations.py"
PLANTED_FAULT = "planted fault"


def load_harness():
    # The filename holds a hyphen, so it cannot be imported by name.
    spec = importlib.util.spec_from_file_location("planted_violations", HARNESS_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def timed_out_test_lets_go(harness) -> bool:
    """A test that ran out of time frees its worker and takes its number along.

    A process that left the killed group still holds the output pipes, and
    waiting for them to close would hang the worker for as long as it lives. A
    number left behind would switch a case on in the next process given that id.
    """
    harness.TEST_TIMEOUT_SECONDS = 5
    with tempfile.TemporaryDirectory() as directory:
        scratch = Path(directory)
        (scratch / "running").mkdir()
        slow = scratch / "slow"
        slow.write_text(
            f"#!{sys.executable}\n"
            "import subprocess, sys, time\n"
            "subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(40)'], start_new_session=True)\n"
            "time.sleep(120)\n"
        )
        slow.chmod(0o755)
        result, seconds = harness.execute(harness.Run(7, slow, "test"), scratch)
        return result is None and seconds < 20 and list((scratch / "running").iterdir()) == []


def partition_errors(cases, shard_cases) -> list[str]:
    """Why the shards of each count fail to split `cases` exactly, if they do."""
    errors = []
    for count in range(1, 17):
        shards = [shard_cases(cases, index, count) for index in range(1, count + 1)]
        seen: dict[int, int] = {}
        for shard in shards:
            for case in shard:
                seen[id(case)] = seen.get(id(case), 0) + 1
        repeated = [case.name for case in cases if seen.get(id(case), 0) > 1]
        missing = [case.name for case in cases if id(case) not in seen]
        foreign = len(set(seen) - {id(case) for case in cases})
        if repeated:
            errors.append(f"{count} shards repeat {repeated[0]}")
        if missing:
            errors.append(f"{count} shards miss {missing[0]}")
        if foreign:
            errors.append(f"{count} shards hold {foreign} case(s) outside the table")
        for index, shard in enumerate(shards, 1):
            positions = [cases.index(case) for case in shard]
            if positions != sorted(positions):
                errors.append(f"shard {index}/{count} leaves table order")
        sizes = [len(shard) for shard in shards]
        if max(sizes) - min(sizes) > 1:
            errors.append(f"{count} shards are unbalanced: {sizes}")
    return errors


def refusal(harness, arguments: list[str]) -> str | None:
    """The usage error `arguments` draws, or None when they are accepted."""
    stderr = io.StringIO()
    with contextlib.redirect_stderr(stderr):
        try:
            harness.parse_arguments(arguments)
        except SystemExit as stop:
            return stderr.getvalue() if stop.code == 1 else f"exit {stop.code}"
    return None


def shard_expectations(harness) -> list[tuple[str, bool]]:
    """Shards split the table exactly, a bad spec refuses, and main uses both.

    Pure checks on the real table, run before anything is built.
    """
    cases = list(harness.CASES)
    expectations = [("shards split the real table", partition_errors(cases, harness.shard_cases) == [])]
    # Positive controls: the partition check itself sees a dropped and a repeated case.
    def dropping(table, index, count):
        shard = harness.shard_cases(table, index, count)
        return shard[:-1] if index == count else shard

    def repeating(table, index, count):
        return harness.shard_cases(table, 1, count)

    expectations.append(("partition check reports a dropped case", has(partition_errors(cases, dropping), "miss")))
    expectations.append(("partition check reports a repeated case", has(partition_errors(cases, repeating), "repeat")))

    invalid = ["0/4", "5/4", "1/17", "17/17", "04/4", "1/04", "+1/4", "-1/4", "1/4 ", " 1/4",
               "1/4\n", "１/4", "١/٤", "1/", "/4", "a/4", "1/4/4", "1:4", ""]
    for spec in invalid:
        message = refusal(harness, ["--shard", spec])
        expectations.append((f"shard spec {spec!r} refused", message is not None and "shard must be K/N" in message))
    for arguments in (["--shard"], ["--shard", "1/4", "x"], ["--shard=1/4"], ["a", "b"],
                      ["--shard", "1/4", "--shard", "2/4"], ["-x"]):
        message = refusal(harness, arguments)
        expectations.append((f"arguments {arguments!r} refused", message is not None and "usage:" in message))
    for arguments, wanted in ((["--shard", "1/4"], ("", (1, 4))), (["dashboard/", "--shard", "16/16"], ("dashboard/", (16, 16))),
                              ([], ("", None)), (["dashboard/"], ("dashboard/", None))):
        expectations.append((f"arguments {arguments!r} accepted", harness.parse_arguments(arguments) == wanted))

    # main hands the parsed shard to the run, which proves exactly that shard.
    selected: list = []

    def recording_run_cases(scratch, cases, jobs):
        selected.append(cases)
        return 0

    original = harness.run_cases
    harness.run_cases = recording_run_cases
    sys.argv = [str(HARNESS_PATH), "--shard", "2/4"]
    try:
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            status = harness.main()
    finally:
        harness.run_cases = original
    expectations.append(("main runs exactly the shard it was given",
                         status == 0 and len(selected) == 1 and selected[0] == harness.shard_cases(cases, 2, 4)))
    return expectations


def has(errors: list[str], word: str) -> bool:
    return any(word in error for error in errors)


def plant_expectations(harness) -> list[tuple[str, bool]]:
    """The copy's source is the table's edits and nothing else. Nothing is built."""
    sample = (
        "const fn fixed() -> usize { 1 }\n"
        "fn each() -> impl Iterator<Item = u8> { [1].into_iter() }\n"
        "trait T { fn declared(&self); }\n"
        "/* fn no() { /* { */ */\n"
        "fn quoted(open: fn(&str) -> char) -> char {\n"
        "    // }\n"
        "    let _ = (r#\"}\"#, \"\\\"}\", '}', b'{', \"split\\\n        here\");\n"
        "    fn inner() {}\n"
        "    open(\"guard\")\n"
        "}\n"
    )
    bodies = harness.function_bodies(sample)
    case = harness.Case("control/plant", "src/lib.rs", 'open("guard")', "'x'", ("t",))
    planted, spans = harness.plant(sample, [(7, case)])
    version = planted.encode()[slice(*spans[0][:2])].decode()
    expectations = [
        ("only a function that can hold two versions is planted",
         [sample[start:end] for start, end in bodies] == [sample[sample.index("{\n    // }") : -1]]),
        ("a version holds its edit and the original keeps its own",
         version.startswith("7 => {") and "'x'" in version and planted.count('open("guard")') == 1),
        ("a planted version adds no line", "\n" not in version and planted.count("\n") == sample.count("\n")),
        ("a source without a case is untouched", harness.plant(sample, []) == (sample, [])),
    ]
    for path in sorted({case.relative_path for case in harness.CASES}):
        text = (harness.REPOSITORY / path).read_text()
        bodies = harness.function_bodies(text)
        shared = [
            (number, case)
            for number, case in enumerate(harness.CASES, 1)
            if case.relative_path == path
            and all(harness.enclosing(bodies, text, before) for before, _ in case.edits)
        ]
        planted, _ = harness.plant(text, shared)
        expectations.append((f"{path} keeps its line numbers", planted.count("\n") == text.count("\n")))
    return expectations


def run_harness(harness, cases, jobs: int) -> tuple[object, str, str]:
    harness.CASES = tuple(cases)
    os.environ["DEVTRIM_PV_JOBS"] = str(jobs)
    sys.argv = [str(HARNESS_PATH)]
    stdout, stderr = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
        try:
            status = harness.main()
        except SystemExit as stop:
            status = stop.code
        except OSError as error:
            status = str(error)
    return status, stdout.getvalue(), stderr.getvalue()


def main() -> int:
    # The shard checks call the harness's main, which stops its supervisor for good,
    # so they get a module of their own and every later control a fresh one.
    expectations = shard_expectations(load_harness()) + plant_expectations(load_harness())
    harness = load_harness()
    expectations.append(("a timed-out test frees its thread and its number", timed_out_test_lets_go(load_harness())))
    real = {case.name: case for case in harness.CASES}

    def variant(name: str, basis, **changes):
        fields = {
            "relative_path": basis.relative_path,
            "before": basis.edits[0][0],
            "after": basis.edits[0][1],
            "tests": basis.tests,
            "marker": basis.marker,
            "target": basis.target,
        }
        return harness.Case(name, **{**fields, **changes})

    # A test that cannot start is not a failed test, which would read as proof.
    harness.build = lambda *arguments: harness.Build(
        {case.program: Path("/usr/bin/false") for case in harness.CASES}, []
    )

    def refuse(run, scratch):
        raise OSError(PLANTED_FAULT)

    harness.execute = refuse
    status, output, errors = run_harness(harness, (real["report/quotes-literal"],), jobs=2)
    expectations.append(("a test that cannot start stops the run", status == PLANTED_FAULT and "CAUGHT" not in output))

    # One real run: two cases share the build, one through a devtrim started
    # with a cleared environment, one is built alone, and every fault is named.
    harness = load_harness()
    caught, spawned = real["report/quotes-literal"], real["dashboard/existing-output"]
    alone, other = real["desktop/escape-shown"], real["journal/bounded-error"]
    execute = harness.execute

    def misdirected(run, scratch):
        """Runs `control/unswitched` as a process no case is written for."""
        return execute(run._replace(number=0) if run.number == 4 else run, scratch)

    harness.execute = misdirected
    status, output, errors = run_harness(
        harness,
        (
            variant("control/no-op", caught, after=" /* planted no-op */ " + caught.edits[0][0]),
            variant("control/does-not-compile", caught, after=' compile_error!("planted"); ' + caught.edits[0][0]),
            variant("control/wrong-marker", other, marker="PV control/never-printed"),
            variant("control/unswitched", other),
            variant("control/alone-no-op", alone, after="// planted no-op\n" + alone.edits[0][0]),
            caught,
            spawned,
            alone,
        ),
        jobs=2,
    )
    expectations += [
        ("exit status 1", status == 1),
        ("a no-op is missed", "MISSED control/no-op: boundary violation survived" in errors),
        ("a mutant that does not compile is named", "ERROR control/does-not-compile: mutant did not compile" in errors),
        ("another assertion's failure is no proof",
         "ERROR control/wrong-marker: " in errors and "not at the named assertion" in errors),
        ("a case that never runs is missed", "MISSED control/unswitched: boundary violation survived" in errors),
        ("a no-op built alone is missed", "MISSED control/alone-no-op: boundary violation survived" in errors),
        ("no planted fault is caught", "CAUGHT control/" not in output),
        *((f"{case.name} is caught", f"CAUGHT {case.name}: " in output) for case in (caught, spawned, alone)),
    ]

    missing = [label for label, held in expectations if not held]
    if missing:
        print(f"--- status {status}\n--- stdout\n{output}--- stderr\n{errors}", file=sys.stderr)
        for label in missing:
            print(f"FAIL: {label}", file=sys.stderr)
        return 1
    print("planted-violations-controls: every planted fault reported, the real cases caught")
    return 0


if __name__ == "__main__":
    sys.exit(main())
