"""Compare populated CLI and MCP previews with devtrim 0.28.0 on one Mac."""

import argparse
import fcntl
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


def compare(binaries, home, command, request, expected, *, excluded=(), info=(), digests_seen=None):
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
            result = doc.get("result", {})
            if result.get("isError") or "structuredContent" not in result:
                messages = [item.get("text", "") for item in result.get("content", [])]
                reason = " ".join(messages) or doc.get("error", {}).get("message", "missing structuredContent")
                raise AssertionError(f"{binary.name} {request} refused: {reason[:400]!r}")
            doc = result["structuredContent"]
            if doc.get("eligible_for_mcp_apply") or doc.get("applied"):
                raise AssertionError("MCP default must be read-only")
        paths = [row["path"] for row in doc["findings"]]
        if [row["path"] for row in doc["findings"] if row["action"]["type"] == "none"] != list(excluded):
            raise AssertionError(f"incorrect exclusions for {command} {request}")
        if [row["path"] for row in doc["findings"] if row["action"]["type"] == "info"] != list(info):
            raise AssertionError(f"incorrect informational rows for {binary.name} {command} {request}: {paths}")
        if proc.returncode or paths != expected or doc["errors"] or doc.get("applied"):
            raise AssertionError(f"unexpected {binary.name} preview for {command} {request}: {paths}, {doc['errors']}")
        digest = doc.get("plan_digest")
        if "--shred" in command:
            for row in doc["findings"]:
                if row["path"] not in excluded and (row["action"]["type"] != "shred" or row["danger"] < 9):
                    raise AssertionError("a permanent preview must flag the higher risk")
        if command.startswith("scan ") or len(excluded) + len(info) == len(expected):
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
    states = []
    for position in ("idle", "inside", "deleted-inside", "deleted-outside",
                     "deleted-tree", "deleted-long", "deleted-replaced", "idle"):
        directory = home / "example/cache" if "inside" in position else home
        removed = position.startswith("deleted-")
        if removed:
            if position == "deleted-tree":
                directory = directory / "prior"
                directory.mkdir()
            if position == "deleted-long":
                directory = directory / ("a" * 140) / ("b" * 140)
                directory.mkdir(parents=True)
            directory = directory / "transient"
            directory.mkdir()
        # The Python process waits on an empty pipe. It cannot write into
        # the checkout and requires no signal to stop.
        with subprocess.Popen(
            ["/usr/bin/python3", "-B", "-I", "-S", "-c",
             "import sys; print('ready', flush=True); sys.stdin.read()"],
            cwd=directory, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        ) as worker:
            if worker.stdout.readline() != b"ready\n":
                raise AssertionError("liveness child did not start")
            if removed:
                directory.rmdir()
                if position == "deleted-tree":
                    directory.parent.rmdir()
                if position == "deleted-replaced":
                    directory.mkdir()
            original = COMMON["snapshot"](home)
            code, raw, _ = COMMON["run"](binary, "clean artifacts --root ./example --json", home)
            if worker.poll() is not None:
                raise AssertionError("process ended before the liveness check")
            worker.communicate(b"")
        doc = json.loads(raw)
        if COMMON["snapshot"](home) != original or doc.get("applied"):
            raise AssertionError("a liveness preview changed the fixture")
        states.append((code, "plan_digest" in doc, [row["action"]["type"] for row in doc["findings"]]))
    idle, busy = (0, True, ["trash"]), (1, False, ["info"])
    if states != [idle, busy, busy, idle, idle, busy, busy, idle]:
        raise AssertionError(f"unexpected working-directory decisions {states}")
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


def claude_cases(binaries, home, bundled):
    versions = home / ".local/share/claude/versions"
    versions.mkdir(parents=True)
    expected = []
    for version in ("2.1.334", "2.1.335", "2.1.336", "2.1.337", "2.2.0"):
        file = versions / version
        if bundled:
            storage = versions / "bundles" / f"{version}@ab4ef419b2ae.fae5bba6"
            target = storage / "claude.app/Contents/MacOS/claude"
            target.parent.mkdir(parents=True)
            file.symlink_to(target.relative_to(versions))
        else:
            storage = target = file
        target.write_bytes(os.urandom(8192))
        target.chmod(0o755)
        if len(expected) < 2:
            expected.append(str(storage))
    active = home / ".local/bin/claude"
    active.parent.mkdir()
    active.symlink_to(versions / "2.1.337")
    (versions / "2.1.330").symlink_to("2.1.330")
    return [compare(binaries, home, "clean agents --json", None, expected, info=expected),
            compare(binaries, home, "clean --json", None, [])]


def gradle_cases(binaries, home):
    caches = home / ".gradle/caches"
    wrapper = home / ".gradle/wrapper/dists"
    for folder in (caches / "modules-2", wrapper / "gradle-9.8.1-bin"):
        folder.mkdir(parents=True)
        (folder / "download").write_bytes(os.urandom(8192))
    expected = list(map(str, [caches, wrapper]))
    results = [compare(binaries, home, "clean caches --json", None, expected),
               compare(binaries, home, "mcp --structured-only", ("plan", {"operation": "caches"}), expected)]
    compare_growth(binaries, home, ("caches",))
    with subprocess.Popen(["/usr/bin/python3", "-B", "-I", "-S", "-", "org.gradle.launcher.daemon.bootstrap.GradleDaemon"],
                          stdin=subprocess.PIPE, cwd=home) as child:
        code, data, _ = COMMON["run"](binaries[1], "clean caches --json", home)
        if child.poll() is not None or code != 1 or "plan_digest" in json.loads(data):
            raise AssertionError("a live Gradle command must invalidate the cache preview")
        child.communicate(b"")
    return results


def git_cases(binaries, home):
    COMMON["seed"](home, "tagged")
    objects = home / "example/.git/objects"
    temporary = objects / "tmp_objdir-check"
    temporary.mkdir()
    (temporary / "payload").write_bytes(os.urandom(4096))
    pack = objects / "pack/tmp_pack_example"
    pack.write_bytes(os.urandom(8192))
    expected = list(map(str, [temporary, pack]))
    return [compare(binaries, home, "clean leftovers --root ./example --json", None, expected, info=expected)]


def scratch_cases(binaries, home):
    COMMON["seed"](home, "tagged")
    root = home / "example"
    scratch = root / ".scratch"
    build = scratch / "build"
    build.mkdir(parents=True)
    payload = build / "output"
    payload.write_bytes(os.urandom(8192))
    (scratch / "loose").write_text("private")
    (scratch / "alias").symlink_to(home / "example/folder")
    command = "clean leftovers --root ./example --json"
    cases = [compare(binaries, home, command, None, [])]
    (root / ".gitignore").write_text("/.scratch/\n")
    cases.append(compare(binaries, home, command, None, [str(build)], info=[str(build)]))
    env = dict(COMMON["environment"](home), GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null")
    subprocess.run(["/usr/bin/git", "add", "-f", "--", ".scratch/build/output"],
                   cwd=root, env=env, check=True, timeout=20, capture_output=True)
    cases.append(compare(binaries, home, command, None, []))
    return cases


def seed_codex(home):
    standalone = home / ".codex/packages/standalone"
    target = "aarch64-apple-darwin"
    folders = []
    for version in ("0.155.1", "0.156.1", "0.157.0"):
        release = standalone / "releases" / f"{version}-{target}"
        folders.append(release)
        for name in ("bin/codex", "bin/codex-code-mode-host", "codex-path/rg"):
            path = release / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"binary")
            path.chmod(0o755)
        (release / "codex").symlink_to("bin/codex")
        voice = release / "codex-resources/voice"
        voice.mkdir(parents=True)
        (voice / "runtime.json").write_bytes(b"{}")
        hashes = {name: hashlib.sha256((release / name).read_bytes()).hexdigest()
                  for name in ("bin/codex", "codex-resources/voice/runtime.json")}
        (voice / "manifest.json").write_text(json.dumps(dict(
            schemaVersion=1, appVersion=version, appTarget=target, voiceTarget=target, sha256=hashes)))
        (release / "codex-package.json").write_text(json.dumps(dict(
            layoutVersion=1, version=version, target=target, variant="codex",
            entrypoint="bin/codex", resourcesDir="codex-resources", pathDir="codex-path")))
    (standalone / "current").symlink_to(folders[1])
    lock = standalone / "install.lock"
    lock.touch()
    return folders, lock


def codex_cases(binaries, home):
    (old, current, _newer), lock = seed_codex(home)
    command = "clean agents --json"
    cases = [compare(binaries, home, command, None, [str(old)])]
    cases.append(compare(binaries, home, "mcp --structured-only",
                         ("plan", {"operation": "agents"}), [str(old)]))

    def require_withheld():
        before = COMMON["snapshot"](home)
        proc = subprocess.run([binaries[1], *command.split()], env=COMMON["environment"](home),
                              cwd=home, capture_output=True, timeout=30, check=False)
        doc = json.loads(proc.stdout)
        if (proc.returncode not in (0, 1) or "plan_digest" in doc or
                any(f["action"]["type"] != "info" for f in doc["findings"]) or
                not (doc["errors"] or doc["findings"]) or COMMON["snapshot"](home) != before):
            raise AssertionError("Codex inventory failed to disclose an unverified release")

    with lock.open("rb") as stream:
        fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        require_withheld()
    # A changed previous binary is no longer a vendor package. The active
    # package is essential to the comparison and cannot be skipped.
    (old / "bin/codex").write_bytes(b"changed")
    cases.append(compare(binaries, home, command, None, []))
    (current / "bin/codex").write_bytes(b"changed")
    require_withheld()
    return cases


def agent_cases(binaries, home):
    caches = [
        ".claude/cache", ".codex/cache", ".codex-work/cache", ".pi/web-search-cache", ".cache/opencode",
    ]
    (home / ".config").mkdir(mode=0o700)
    (home / ".config/devtrim.toml").write_text('codex_homes = ["~/.codex-work"]\n')
    for relative in caches:
        folder = home / relative
        folder.mkdir(parents=True)
        (folder / "data").write_bytes(os.urandom(8192))
    expected = [str(home / relative) for relative in caches]
    previews = [compare(binaries, home, "clean agents --json", None, expected)]
    old = int(time.time()) - 45 * 86400
    for relative in (".claude/shell-snapshots/old.sh", ".codex/shell_snapshots/old.sh",
                     ".codex-work/shell_snapshots/old.sh", ".codex/sessions/2025/01/11",
                     ".codex/archived_sessions/old.jsonl"):
        path = home / relative
        payload = path / "session.jsonl" if "/sessions/" in relative else path
        payload.parent.mkdir(parents=True, exist_ok=True)
        payload.write_bytes(os.urandom(8192))
        os.utime(payload, (old, old))
        os.utime(path, (old, old))
        expected.append(str(path))
    (home / ".codex/archived_sessions/recent.jsonl").write_bytes(os.urandom(4096))
    (home / ".codex/shell_snapshots/link.sh").symlink_to("old.sh")
    previews.append(compare(binaries, home, "clean agents --json", None, expected))
    previews.append(compare(binaries, home, "mcp --structured-only", ("plan", {"operation": "agents"}), expected))
    compare_growth(binaries, home, ("agents",))
    os.utime(home / ".codex/sessions/2025/01/11", None)
    previews.append(compare(binaries, home, "clean agents --json", None, expected))
    (home / ".codex/sessions/2025/01/11/recent.jsonl").write_bytes(os.urandom(4096))
    expected.remove(str(home / ".codex/sessions/2025/01/11"))
    previews.append(compare(binaries, home, "clean agents --json", None, expected))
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
    (old / "swiftc").symlink_to("compiler")
    (old / "external").symlink_to(active)
    config = home / ".swiftly/config.json"
    config.parent.mkdir()
    config.write_text(json.dumps(dict(inUse="6.1.0", installedToolchains=["6.1.0"])))
    previews = [
        compare(binaries, home, "clean toolchains --json", None,
                [str(old), str(managed)], excluded=[str(managed)]),
        compare(binaries, home, "clean toolchains --shred --json", None,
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


def uv_wheel_layout(uv):
    # Observed with uv 0.14.0 on macOS. chmod bypasses the test runner's
    # umask so both of uv's empty lock files really are world-writable.
    archive = uv / "archive-v0/j8aa3przpo3ow7oh1pt910pw"
    archive.mkdir(parents=True)
    (archive / "module.py").write_bytes(os.urandom(8192))
    wheel = uv / "wheels-v8/url/db0124ea25475e1c/trimfixture/0.1-py3-none-any"
    wheel.parent.mkdir(parents=True)
    wheel.symlink_to("../../../../archive-v0/j8aa3przpo3ow7oh1pt910pw")
    nested = wheel.with_name(wheel.name + ".lock")
    for lock in (uv / ".lock", nested):
        lock.touch(exist_ok=False)
        lock.chmod(0o666)
    return wheel, nested, archive


def uv_cases(binaries, home):
    uv = home / ".cache/uv"
    uv.mkdir(parents=True)
    (uv / "archive").write_bytes(os.urandom(8192))
    results = [compare(binaries, home, cmd, None, [str(uv)]) for cmd in
               ("clean caches --json", "free 1 --json")]
    (uv / "CACHEDIR.TAG").write_text("Signature: 8a477f597d28d172789f06886806bc55\n")
    marker = uv / "sdists-v9/.git"
    marker.parent.mkdir()
    marker.touch()
    results.append(compare(binaries, home, "clean caches --json", None, [str(uv)]))
    compare_growth(binaries, home, required=("caches",))
    # Real binaries only preview. The fixture-bound Trash sink in
    # blood-guarded.py exercises both the contested and idle lock.
    assert not os.path.lexists(uv / ".lock")
    candidate = binaries[1]

    def refused(command="clean caches --json"):
        before = COMMON["snapshot"](home)
        code, raw, _ = COMMON["run"](candidate, command, home)
        doc = json.loads(raw)
        if code != 1 or "plan_digest" in doc or not doc["errors"] or COMMON["snapshot"](home) != before:
            raise AssertionError(f"an unverified uv tree must withhold the plan for {command}")

    for name in (".git", "alias", "sdists-v9/.git"):
        path = uv / name
        if path == marker:
            marker.write_text("gitdir: ../worktree\n")
        elif name == ".git":
            path.mkdir()
        else:
            path.symlink_to(uv / "archive")
        refused()
        if path == marker:
            marker.write_bytes(b"")
        elif path.is_symlink():
            path.unlink()
        else:
            path.rmdir()
    wheel, nested, archive = uv_wheel_layout(uv)
    results.append(compare(binaries, home, "clean caches --json", None, [str(uv)]))
    refused("clean caches --shred --json")
    for lock in (uv / ".lock", nested):
        lock.write_bytes(b"not an empty uv lock")
        refused()
        lock.write_bytes(b"")
    # A fifth parent escapes the cache even when the destination exists.
    outside = uv.parent / archive.relative_to(uv)
    outside.parent.mkdir()
    outside.write_bytes(b"untouched")
    wheel.unlink()
    wheel.symlink_to("../../../../../" + str(archive.relative_to(uv)))
    refused()
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--candidate-sha256", required=True)
    args = parser.parse_args()
    if sys.platform != "darwin" or not __debug__:
        parser.error("requires macOS and enabled assertions")
    binaries = [p.resolve(strict=True) for p in (args.reference, args.candidate)]
    hashes = [hashlib.sha256(p.read_bytes()).hexdigest() for p in binaries]
    manifest = json.loads((Path(__file__).resolve().parents[2] / "tests.json").read_bytes())
    if hashes[0] == hashes[1] or hashes != [manifest["blood_candidate"]["rust_reference_sha256"],
                                          args.candidate_sha256.lower()]:
        parser.error("binary identity mismatch")
    report = compare_plans(binaries)
    print(json.dumps(dict(sha256=hashes, **report)))
    return int(not report["total"] or report["matched"] != report["total"])


def compare_plans(binaries):
    """Exercise the same disposable projects for the pinned release and checkout builds."""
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
            ("scan --json", None, declared),
            ("scan --shred --json", None, declared),
            ("clean caches --json", None, declared),
            ("clean caches --shred --json", None, declared),
            ("clean --json", None, declared),
            ("free 1 --json", None, ranked[:1]),
            ("free 1 --shred --json", None, ranked[:1]),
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
        results.extend(uv_cases(binaries, Path(tmp)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(xcode_cases(binaries, Path(tmp)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(toolchain_cases(binaries, Path(tmp)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(agent_cases(binaries, Path(tmp)))
    for bundled in (False, True):
        with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
            results.extend(claude_cases(binaries, Path(tmp), bundled))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(gradle_cases(binaries, Path(tmp)))
    for category, output in (("node-modules", "node_modules"), ("artifacts", "target"), ("artifacts", "cache")):
        with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
            home = Path(tmp)
            COMMON["seed"](home, "tagged")
            root = home / "example"
            if output != "cache":
                (root / "cache").rename(home / "other")
            if output == "node_modules":
                (root / "package.json").write_text("{}")
                (root / "package-lock.json").write_text("{}")
            if output == "target":
                (root / "Cargo.toml").write_text("[workspace]\n")
            nested = root / output / "bin"
            nested.mkdir(parents=True)
            (nested / "compiler").write_bytes(os.urandom(8192))
            (nested / "tool").symlink_to("compiler")
            (nested / "external").symlink_to(root / ".git")
            (nested / "loop").symlink_to("loop")
            (nested / "unresolved").symlink_to("missing")
            results.append(compare(binaries, home, f"clean {category} --root ./example --shred --json",
                                   None, [str(root / output)]))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(git_cases(binaries, Path(tmp)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(scratch_cases(binaries, Path(tmp)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        results.extend(codex_cases(binaries, Path(tmp)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        home = Path(tmp)
        disk = home / "Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw"
        disk.parent.mkdir(parents=True)
        with disk.open("wb") as image:
            image.write(os.urandom(16384))
            image.truncate(64 * 1024**2)
        results.append(compare(binaries, home, "clean docker --json", None, [str(disk)], excluded=[str(disk)]))
        models = home / ".ollama/models"
        models.mkdir(parents=True)
        (models / "blob").write_bytes(os.urandom(8192))
        results.append(compare(binaries, home, "clean leftovers --json", None, [str(models)], info=[str(models)]))
        results.append(compare(binaries, home, "scan --json", None, [str(disk), str(models)],
                               excluded=[str(disk)], info=[str(models)]))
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
    return dict(cases=results, matched=passed, total=len(results),
                candidate_liveness=states, growth_bytes=totals)


if __name__ == "__main__":
    sys.exit(main())
