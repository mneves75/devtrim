#!/usr/bin/env python3
"""Prove scripts/tests/planted-violations.py reports every planted fault.

The harness runs its mutation stage on isolated workers and finishes every
case before it reports, so a fault must be reported however the cases are
spread over the workers. This runs the real harness on two workers against a
doctored table built from cheap unit-test cases: one real case is the positive
control and must be caught; a no-op mutant, a mutant that does not compile, a
marker that never appears, and a worker that raises must each be reported as a
failure, by case name, with exit status 1.

Before anything is built it also proves the CI split: for every shard count
the harness accepts, the shards of the real table are disjoint, balanced, in
table order and together the whole table; a malformed `--shard` spec refuses;
and `main` runs exactly the shard it was given.
"""

from __future__ import annotations

import contextlib
import importlib.util
import io
import os
import subprocess
import sys
import time
from pathlib import Path

HARNESS_PATH = Path(__file__).resolve().parent / "planted-violations.py"
WORKER_FAULT = "planted worker fault"


def load_harness():
    # The filename holds a hyphen, so it cannot be imported by name.
    spec = importlib.util.spec_from_file_location("planted_violations", HARNESS_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def timed_out_child_releases_its_worker(harness) -> bool:
    """A process that left the killed group still holds the output pipes.

    Waiting for those pipes to close would hang the worker for as long as that
    process lives, so the harness must only reap the child it killed.
    """
    holder = "import time; time.sleep(40)"
    command = [
        sys.executable,
        "-c",
        "import subprocess, sys, time; "
        f"subprocess.Popen([sys.executable, '-c', {holder!r}], start_new_session=True); "
        "time.sleep(120)",
    ]
    started = time.monotonic()
    try:
        harness.SUPERVISOR.run(command, HARNESS_PATH.parent, HARNESS_PATH.parent, 5)
    except subprocess.TimeoutExpired:
        return time.monotonic() - started < 20
    return False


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

    def recording_run_cases(scratch, prefix, shard, jobs, test_jobs, summary):
        selected.append(harness.select_cases(prefix, shard))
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


def run_harness(harness, cases, jobs: int) -> tuple[int, str, str]:
    harness.CASES = tuple(cases)
    os.environ["DEVTRIM_PV_JOBS"] = str(jobs)
    os.environ.pop("DEVTRIM_PV_TEST_JOBS", None)
    sys.argv = [str(HARNESS_PATH)]
    stdout, stderr = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
        try:
            status = harness.main()
        except SystemExit as stop:
            status = stop.code
    return status, stdout.getvalue(), stderr.getvalue()


def main() -> int:
    # The shard checks call the harness's main, which stops its supervisor for good,
    # so they get a module of their own and every later control a fresh one.
    shard_failures = [label for label, held in shard_expectations(load_harness()) if not held]
    harness = load_harness()
    if shard_failures:
        for label in shard_failures:
            print(f"FAIL: {label}", file=sys.stderr)
        return 1
    if not timed_out_child_releases_its_worker(harness):
        print("FAIL: a timed-out child kept its worker waiting on a pipe", file=sys.stderr)
        return 1
    real = {case.name: case for case in harness.CASES}
    caught = real["report/quotes-literal"]
    other = real["journal/bounded-error"]

    def variant(name: str, basis, **changes):
        fields = {
            "name": name,
            "relative_path": basis.relative_path,
            "before": basis.before,
            "after": basis.after,
            "tests": basis.tests,
            "marker": basis.marker,
            "target": basis.target,
        }
        fields.update(changes)
        return harness.Case(**fields)

    def install_faults(module) -> None:
        # Bound to this module's own prove_case: each run has its own supervisor.
        prove_case = module.prove_case

        def faulty_prove_case(case, worker, *arguments):
            if case.name == "control/worker-fault":
                raise RuntimeError(WORKER_FAULT)
            if case.name == "control/restore-fault":
                # The restoration failed: the worker's copy keeps the mutant.
                path = worker.workspace / case.relative_path
                path.write_text(path.read_text().replace(case.before, case.after, 1))
                raise OSError("planted restoration failure")
            return prove_case(case, worker, *arguments)

        module.prove_case = faulty_prove_case

    install_faults(harness)
    status, output, errors = run_harness(
        harness,
        (
            variant("control/no-op", caught, after="    // planted no-op mutant\n" + caught.before),
            variant(
                "control/does-not-compile",
                caught,
                after='    compile_error!("planted compile failure");\n' + caught.before,
            ),
            variant("control/wrong-marker", other, marker="PV control/never-printed"),
            variant("control/worker-fault", other),
            caught,
        ),
        jobs=2,
    )
    expectations = [
        ("exit status 1", status == 1),
        ("MISSED for the no-op mutant", "MISSED control/no-op: boundary violation survived" in errors),
        ("compile failure", "ERROR control/does-not-compile: mutant did not compile" in errors),
        ("marker mismatch", "ERROR control/wrong-marker: " in errors and "not at the named assertion" in errors),
        ("worker exception", f"ERROR control/worker-fault: worker failed: {WORKER_FAULT}" in errors),
        ("positive control caught", f"CAUGHT {caught.name}: " in output),
        ("no planted fault caught", "CAUGHT control/" not in output),
    ]

    # A worker whose copy may still hold a mutant must take no further case:
    # a no-op in another file, judged by the leaked mutant's test, would pass.
    harness = load_harness()
    install_faults(harness)
    status, leak_output, leak_errors = run_harness(
        harness,
        (
            variant("control/restore-fault", caught),
            variant(
                "control/after-leak",
                other,
                after="    // planted no-op mutant\n" + other.before,
                tests=caught.tests,
                marker=caught.marker,
            ),
        ),
        jobs=1,
    )
    output, errors = output + leak_output, errors + leak_errors
    expectations += [
        ("exit status 1 after a failed restoration", status == 1),
        ("restoration failure reported", "ERROR control/restore-fault: worker failed" in leak_errors),
        ("no case proven on a contaminated copy", "CAUGHT control/after-leak" not in leak_output),
    ]

    # A worker that dies while publishing a result is a failure even when
    # every result was stored first.
    harness = load_harness()
    record = harness.MutationStage.record

    def failing_record(stage, index, outcome):
        record(stage, index, outcome)
        raise OSError("planted publication failure")

    harness.MutationStage.record = failing_record
    status, publish_output, publish_errors = run_harness(harness, (caught,), jobs=1)
    output, errors = output + publish_output, errors + publish_errors
    expectations += [
        ("exit status 1 after a publication failure", status == 1),
        ("publication failure reported", "planted publication failure" in publish_errors),
    ]

    # Integration-test mutants reuse the test binary via `--bin devtrim` only
    # after the worker compiled that test binary in its own `target_dir`, so
    # a cloned worker never executes worker 0's unmutated binary. Route both
    # cases deterministically to cloned worker 1 so worker 0 cannot mask a bug.
    harness = load_harness()
    orig_take = harness.MutationStage.take
    orig_test_build = harness.build_test_binary
    orig_bin_build = harness.build_devtrim_binary
    orig_run_one = harness.run_one_test
    worker1_test_builds = 0
    worker1_bin_builds = 0
    worker1_ran = 0
    worker0_target_dir: list[Path] = []
    wrong_baked_paths: list[str] = []

    def clone_only_take(self, worker, previous):
        if worker.index == 0:
            return None
        return orig_take(self, worker, previous)

    def tracking_test_build(workspace, target_dir, deadline, target, package="devtrim"):
        nonlocal worker1_test_builds
        if workspace.parent.name == "w1":
            worker1_test_builds += 1
        elif workspace.name == "src-copy" and not worker0_target_dir:
            worker0_target_dir.append(target_dir)
        return orig_test_build(workspace, target_dir, deadline, target, package)

    def tracking_bin_build(workspace, target_dir, deadline, cached_test_binary):
        nonlocal worker1_bin_builds
        if workspace.parent.name == "w1":
            worker1_bin_builds += 1
        return orig_bin_build(workspace, target_dir, deadline, cached_test_binary)

    def checking_run_one(binary, test, target_dir):
        nonlocal worker1_ran
        if "dashboard" in binary.name and target_dir.parent.name == "w1":
            worker1_ran += 1
            data = binary.read_bytes()
            expected_bin = str(target_dir / "debug" / "devtrim").encode()
            worker0_bin = str(worker0_target_dir[0] / "debug" / "devtrim").encode()
            if expected_bin not in data or worker0_bin in data:
                wrong_baked_paths.append(f"{binary} baked wrong CARGO_BIN_EXE_devtrim")
        return orig_run_one(binary, test, target_dir)

    harness.MutationStage.take = clone_only_take
    harness.build_test_binary = tracking_test_build
    harness.build_devtrim_binary = tracking_bin_build
    harness.run_one_test = checking_run_one
    integration_cases = (
        real["dashboard/existing-output"],
        real["dashboard/apply-flag"],
    )
    status, integ_output, integ_errors = run_harness(harness, integration_cases, jobs=2)
    output, errors = output + integ_output, errors + integ_errors
    expectations += [
        ("integration bin-only run exits 0", status == 0),
        ("integration bin-only caught both cases", all(f"CAUGHT {c.name}: " in integ_output for c in integration_cases)),
        ("cloned worker compiled integration test once", worker1_test_builds == 1),
        ("cloned worker reused integration test via binary-only rebuild", worker1_bin_builds == 1),
        ("cloned worker executed both integration tests", worker1_ran == 2),
        ("cloned worker test binary baked its own CARGO_BIN_EXE_devtrim", not wrong_baked_paths),
    ]

    missing = [label for label, held in expectations if not held]
    if missing:
        print(f"--- stdout\n{output}--- stderr\n{errors}", file=sys.stderr)
        for label in missing:
            print(f"FAIL: {label}", file=sys.stderr)
        return 1
    print("planted-violations-controls: every planted fault reported, the real case caught")
    return 0


if __name__ == "__main__":
    sys.exit(main())
