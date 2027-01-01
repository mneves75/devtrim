"""Compare optimized macOS commands on one unchanged cache in alternating order."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import statistics
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[2]
PARITY = runpy.run_path(str(ROOT / "scripts/tests/blood-parity.py"))


def measure(path, command, home, expected):
    start = time.perf_counter_ns()
    proc = subprocess.run(
        ["/usr/bin/time", "-l", path, *command.split()], cwd=home, env=PARITY["environment"](home),
        input=b"", capture_output=True, check=True, timeout=45,
    )
    elapsed = (time.perf_counter_ns() - start) / 1e6
    if proc.stdout != expected:
        raise RuntimeError(f"{command} changed output during timing")
    peak, = (int(line.split()[0]) for line in proc.stderr.decode().splitlines()
             if "maximum resident set size" in line)
    return round(elapsed, 3), peak


def compare(binaries, command, home):
    reference, candidate = (PARITY["run"](path, command, home) for path in binaries)
    if candidate != reference or reference[0] or reference[2]:
        raise RuntimeError(f"{command} must succeed with identical output and no diagnostics")
    doc = json.loads(reference[1])
    if doc["errors"] or not doc["findings"] or doc["applied"]:
        raise RuntimeError(f"{command} did not produce a populated preview")
    samples = [[], []]
    for i in range(14):
        for side in (i % 2, 1 - i % 2):
            measurement = measure(binaries[side], command, home, reference[1])
            if i >= 2:
                samples[side].append(measurement)
    return dict(stdout_bytes=len(reference[1]),
                median_ms=[statistics.median(ms for ms, _ in runs) for runs in samples],
                median_peak_rss_bytes=[statistics.median(rss for _, rss in runs) for runs in samples],
                samples_ms_rss=samples)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rust", type=Path)
    parser.add_argument("blood", type=Path)
    parser.add_argument("--candidate-sha256", required=True)
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("requires macOS time -l and the arm64 reference")
    paths = [path.resolve(strict=True) for path in (args.rust, args.blood)]
    hashes = [hashlib.sha256(path.read_bytes()).hexdigest() for path in paths]
    pinned = json.loads((ROOT / "tests.json").read_bytes())["blood_candidate"]["rust_reference_sha256"]
    if hashes != [pinned, args.candidate_sha256] or hashes[0] == hashes[1]:
        parser.error("expected the verified Rust release and a distinct candidate")
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        home = Path(tmp)
        PARITY["seed"](home, "caches")
        for i in range(64):
            shard = home / PARITY["CACHE"] / f"shard-{i:03}"
            shard.mkdir()
            for j in range(32):
                (shard / str(j)).write_bytes(os.urandom(4096))
        before = PARITY["snapshot"](home)
        commands = ("clean caches --json", "scan --json", "free 1GiB --json")
        results = {cmd: compare(paths, cmd, home) for cmd in commands}
        if before != PARITY["snapshot"](home):
            raise RuntimeError("measurement changed the fixture")
        print(json.dumps(dict(order=["rust", "blood"], sha256=hashes, results=results)))


if __name__ == "__main__":
    main()
