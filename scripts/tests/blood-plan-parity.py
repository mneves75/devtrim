"""Compare populated CLI and MCP previews with devtrim 0.28.0 on one Mac."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import time

COMMON = runpy.run_path(str(Path(__file__).with_name("blood-parity.py")))


def compare(binaries, home, command, request, expected):
    original = COMMON["snapshot"](home)
    data = b""
    if request:
        name, args = request
        frame = dict(id=1, jsonrpc="2.0", method="tools/call", params=dict(name=name, arguments=args))
        data = (json.dumps(frame) + "\n").encode()
    responses = []
    digests = []
    for binary in binaries:
        proc = subprocess.run(
            ["devtrim", *command.split()], executable=binary, cwd=home,
            env=COMMON["environment"](home), input=data, capture_output=True, timeout=45,
        )
        if COMMON["snapshot"](home) != original:
            raise AssertionError("a preview changed the fixture")
        doc = json.loads(proc.stdout)
        if request:
            doc = doc["result"]["structuredContent"]
            if doc.get("eligible_for_mcp_apply") or doc.get("applied"):
                raise AssertionError("MCP default must be read-only")
        paths = [row["path"] for row in doc["findings"]]
        if proc.returncode or paths != expected or doc["errors"] or doc.get("applied"):
            raise AssertionError(f"missing or unexpected preview items for {command} {request}")
        if len(bytes.fromhex(doc["plan_digest"])) != 32:
            raise AssertionError("missing or invalid plan digest")
        digests.append(doc["plan_digest"])
        responses.append((proc.returncode, proc.stdout, proc.stderr))
    diff = [key for key, a, b in zip(("exit", "stdout", "stderr"), *responses) if a != b]
    if digests[0] != digests[1]:
        diff.append("plan_digest")
    return dict(command=command, tool=request[0] if request else None, items=len(expected), different=diff)


def check_liveness(binary, home):
    COMMON["seed"](home, "tagged")
    original = COMMON["snapshot"](home)
    states = []
    for busy in (False, True, False):
        # The Python process waits on an empty pipe. It cannot write into
        # the checkout and requires no signal to stop.
        with subprocess.Popen(
            ["/usr/bin/python3", "-B", "-I", "-S", "-"],
            cwd=home / "example/cache" if busy else home,
            stdin=subprocess.PIPE,
        ) as worker:
            code, raw, _ = COMMON["run"](binary, "clean artifacts --root ./example --json", home)
            if worker.poll() is not None:
                raise AssertionError("process ended before the liveness check")
            worker.communicate(b"")
        doc = json.loads(raw)
        if COMMON["snapshot"](home) != original or doc.get("applied"):
            raise AssertionError("a liveness preview changed the fixture")
        states.append((code, "plan_digest" in doc, [row["action"]["type"] for row in doc["findings"]]))
    if states != [(0, True, ["trash"]), (1, False, ["info"]), (0, True, ["trash"])]:
        raise AssertionError(f"unexpected idle, busy and idle states {states}")
    return states


def compare_growth(binaries, home):
    """Compare both representations without masking errors or zero coverage."""
    original = COMMON["snapshot"](home)
    forecasts = []
    for binary in binaries:
        result = subprocess.run([binary, "growth", "--json"], cwd=home,
                                env=COMMON["environment"](home), capture_output=True, timeout=45)
        if result.returncode or COMMON["snapshot"](home) != original:
            raise AssertionError("growth failed or changed its inputs")
        value = json.loads(result.stdout)
        if value["errors"] or value["recorded"]:
            raise AssertionError("expected a complete read-only forecast")
        forecasts.append((value["current"]["categories"], value["categories"]))
    totals, _ = forecasts[0]
    if forecasts[0] != forecasts[1] or not totals["caches"] or not totals["installers"]:
        raise AssertionError(f"growth category mismatch: {forecasts}")
    return totals


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--candidate-sha256", required=True)
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("requires the macOS reference executable")
    binaries = [p.resolve(strict=True) for p in (args.reference, args.candidate)]
    hashes = [hashlib.sha256(p.read_bytes()).hexdigest() for p in binaries]
    manifest = json.loads((Path(__file__).resolve().parents[2] / "tests.json").read_bytes())
    if hashes[0] == hashes[1] or hashes != [manifest["blood_candidate"]["rust_reference_sha256"],
                                          args.candidate_sha256.lower()]:
        parser.error("binary identity mismatch")
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        home = Path(tmp)
        COMMON["seed"](home, "caches")
        small = home / ".cache/gh"
        small.mkdir(parents=True)
        (small / "data").write_bytes(os.urandom(4096))
        large = home / COMMON["CACHE"]
        (large / "extra").write_bytes(os.urandom(65536))
        declared = [str(small), str(large)]
        ranked = list(reversed(declared))
        # Static roots precede pnpm in a clean plan. A goal prioritizes the
        # larger of equal-cost, equal-danger items and stops once it is met.
        cases = [
            ("clean caches --json", None, declared),
            ("clean --json", None, declared),
            ("free 1 --json", None, ranked[:1]),
            ("free 1GiB --json", None, ranked),
            ("mcp --structured-only", ("plan", {"operation": "caches"}), declared),
            ("mcp --structured-only", ("free_plan", {"size": "1GiB"}), ranked),
            ("mcp --structured-only", ("apply", {"operation": "caches", "dry_run": True}), declared),
        ]
        results = [compare(binaries, home, *case) for case in cases]
        downloads = home / "Downloads"
        downloads.mkdir()
        installer = downloads / "Release.DmG"
        installer.write_bytes(os.urandom(8192))
        old = time.time() - 41 * 86400
        os.utime(installer, (old, old))
        (downloads / "current.pkg").write_bytes(os.urandom(4096))
        (downloads / "alias.iso").symlink_to(installer)
        for command, request in (
            ("clean installers --json", None),
            ("free 1 --json", None),
            ("mcp --structured-only", ("plan", {"operation": "installers"})),
        ):
            results.append(compare(binaries, home, command, request, [str(installer)]))
        totals = compare_growth(binaries, home)
    passed = sum(not result["different"] for result in results)
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        states = check_liveness(binaries[1], Path(tmp))
    print(json.dumps(dict(sha256=hashes, cases=results, matched=passed, total=len(results),
                          candidate_liveness=states, growth_bytes=totals)))
    return int(passed != len(results))


if __name__ == "__main__":
    sys.exit(main())
