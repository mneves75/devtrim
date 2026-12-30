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


def compare(binaries, home, command, request, expected, *, excluded=(), digests_seen=None):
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
        if [row["path"] for row in doc["findings"] if row["action"]["type"] == "none"] != list(excluded):
            raise AssertionError(f"incorrect exclusions for {command} {request}")
        if proc.returncode or paths != expected or doc["errors"] or doc.get("applied"):
            raise AssertionError(f"unexpected {binary.name} preview for {command} {request}: {paths}, {doc['errors']}")
        digest = doc.get("plan_digest")
        if len(excluded) == len(expected):
            if "plan_digest" in doc:
                raise AssertionError("a disclosure alone cannot authorize a plan")
        elif len(bytes.fromhex(digest)) != 32:
            raise AssertionError("missing or invalid plan digest")
        digests.append(digest)
        responses.append((proc.returncode, proc.stdout, proc.stderr))
    diff = [key for key, a, b in zip(("exit", "stdout", "stderr"), *responses) if a != b]
    if digests[0] != digests[1]:
        diff.append("plan_digest")
    if digests_seen is not None:
        digests_seen.append(digests)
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


def compare_growth(binaries, home, required=("caches", "installers"), flags=()):
    """Compare both representations without masking errors or zero coverage."""
    original = COMMON["snapshot"](home)
    forecasts = []
    for binary in binaries:
        result = subprocess.run([binary, "growth", "--json", *flags], cwd=home,
                                env=COMMON["environment"](home), capture_output=True, timeout=45)
        if result.returncode or COMMON["snapshot"](home) != original:
            raise AssertionError("growth failed or changed its inputs")
        value = json.loads(result.stdout)
        if value["errors"] or value["recorded"]:
            raise AssertionError("expected a complete read-only forecast")
        forecasts.append((value["current"]["categories"], value["categories"]))
    totals, _ = forecasts[0]
    if forecasts[0] != forecasts[1] or not all(totals[k] for k in required):
        raise AssertionError(f"growth category mismatch: {forecasts}")
    return totals


def xcode_cases(binaries, home):
    base = home / "Library/Developer/Xcode"
    archive = base / "Archives"
    device = base / "iOS DeviceSupport/Phone 19"
    build = base / "DerivedData/App/Build"
    checkout = build.parent / "SourcePackages/checkouts/Foo"
    previews = []
    digests = []
    for folder in (device, archive / "Important.xcarchive"):
        folder.mkdir(parents=True)
        (folder / "data").write_bytes(os.urandom(8192))
        excluded = [str(archive)] if archive.exists() else []
        previews.append(compare(binaries, home, "clean xcode --json", None, [str(device), *excluded],
                                excluded=excluded, digests_seen=digests))
    if digests[0] != digests[1]:
        raise AssertionError("adding an excluded archive changed the device plan")
    previews.append(compare(binaries, home, "free 1GiB --json", None, [str(device)]))
    previews.append(compare(binaries, home, "mcp --structured-only", ("plan", {"operation": "xcode"}),
                            [str(device), str(archive)], excluded=[str(archive)]))
    for folder in (build, checkout):
        folder.mkdir(parents=True)
        (folder / "data").write_bytes(os.urandom(8192))
    previews.append(compare(binaries, home, "clean xcode --json", None,
                            list(map(str, [device, build, archive])), excluded=[str(archive)]))
    previews.append(compare(binaries, home, "clean --json", None, list(map(str, [device, build]))))
    compare_growth(binaries, home, ("xcode",))
    return previews


def toolchain_cases(binaries, home):
    root = home / "Library/Developer/Toolchains"
    active = root / "swift-6.4-RELEASE.xctoolchain"
    old = root / "swift-6.0-RELEASE.xctoolchain"
    managed = root / "swift-6.1-RELEASE.xctoolchain"
    for directory in (active, old, managed):
        directory.mkdir(parents=True)
        (directory / "compiler").write_bytes(os.urandom(8192))
    (root / "swift-latest.xctoolchain").symlink_to(active.name)
    config = home / ".swiftly/config.json"
    config.parent.mkdir()
    config.write_text(json.dumps(dict(inUse="6.1.0", installedToolchains=["6.1.0"])))
    previews = [
        compare(binaries, home, "clean toolchains --json", None,
                [str(old), str(managed)], excluded=[str(managed)]),
        compare(binaries, home, "free 1GiB --json", None, [str(old)]),
    ]
    compare_growth(binaries, home, ("toolchains",))
    (root / "dangling.xctoolchain").symlink_to("missing")
    before = COMMON["snapshot"](home)
    code, data, _ = COMMON["run"](binaries[1], "clean toolchains --json", home)
    doc = json.loads(data)
    if code != 1 or "plan_digest" in doc or not doc["errors"] or COMMON["snapshot"](home) != before:
        raise AssertionError("invalid toolchain links must invalidate the preview")
    return previews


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
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(xcode_cases(binaries, Path(tmp)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(toolchain_cases(binaries, Path(tmp)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        home = Path(tmp)
        archive = home / "Library/Developer/Xcode/Archives"
        archive.mkdir(parents=True)
        (archive / "release").write_bytes(os.urandom(8192))
        results.append(compare(binaries, home, "clean xcode --json", None, [str(archive)], excluded=[str(archive)]))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        home = Path(tmp)
        COMMON["seed"](home, "tagged")
        compare_growth(binaries, home, ("artifacts",), ("--root", "./example"))
    passed = sum(not result["different"] for result in results)
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        states = check_liveness(binaries[1], Path(tmp))
    print(json.dumps(dict(sha256=hashes, cases=results, matched=passed, total=len(results),
                          candidate_liveness=states, growth_bytes=totals)))
    return int(passed != len(results))


if __name__ == "__main__":
    sys.exit(main())
