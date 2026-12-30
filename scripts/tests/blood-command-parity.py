"""Compare raw 0.28.0 CLI and MCP plans with one disposable Blood fixture build."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[2]
DOCKER = runpy.run_path(str(Path(__file__).with_name("blood-docker.py")))
SIM = runpy.run_path(str(Path(__file__).with_name("blood-simulator.py")))


# Both binaries use these same files. The table contains only preview replies.
# The fake neither delegates commands nor implements a mutation.
FAKE = r'''
import json
from pathlib import Path
import sys

script = Path(__file__)
home = script.parent.parent
call = [script.name, *sys.argv[1:]]
with (home / "calls.jsonl").open("a") as stream:
    print(json.dumps(call), file=stream)
for expected, reply, code in json.loads((home / "replies.json").read_bytes()):
    if call == expected:
        print(reply, end="", file=sys.stderr if code else sys.stdout)
        sys.exit(code)
sys.exit(97)
'''


def path_lookup(operation):
    # Production Rust uses Command::new with bare names and passes them to
    # BoundedCommand unchanged. Skip a changed lookup instead of probing it.
    source = (ROOT / "src/ops" / f"{operation}.rs").read_text().split("#[cfg(test)]")[0]
    programs = re.findall(r"Command::new\(([^)]*)\)", source)
    expected = ['"docker"'] if operation == "docker" else ['"xcrun"'] * 3
    return programs == expected and not re.search(r'\.env_clear\(|\.env(?:_remove)?\("PATH"', source)


def prepare(work, home):
    folder = home / "bin"
    DOCKER["prepare"](work, home, home / "reference/docker")
    SIM["prepare"](work, home, folder / "xcrun")
    # Keep /usr/bin out of both launch environments. Only the copied probe's
    # eligibility check needs the synthetic PATH entry.
    source = work / "blood/simulator.blood"
    text = source.read_text()
    literal = 'path.split(":").contains("/usr/bin")'
    assert text.count(literal) == 1
    source.write_text(text.replace(literal, f'path.split(":").contains({json.dumps(str(folder))})'))


def buildx_fixtures(home, host, prefix, context):
    # Match the checked bundle layout without providing executable code.
    plugin = home / "bundle/docker-buildx"
    plugin.write_bytes(bytes.fromhex("cffaedfe 0c000001 00000000 02000000"))
    plugin.chmod(0o755)
    instances = home / ".docker/buildx/instances"
    instances.mkdir(parents=True, mode=0o700)
    # alpha and zeta identify the same workers through different node names,
    # node order and ID order. The selected alias still binds its own nodes.
    workers = {
        "zeta": [("zeta1", ["worker-z", "worker-b", "worker-z"]), ("zeta0", ["worker-d"])],
        "idle": [("idle0", ["worker-i"])],
        "middle": [("middle0", ["worker-m"])],
        "alpha": [("alpha1", ["worker-d"]), ("alpha0", ["worker-b", "worker-z"])],
    }
    for name, nodes in workers.items():
        instance = dict(Name=name, Driver="docker-container", Dynamic=False,
                        Nodes=[dict(Name=node, Endpoint=host) for node, _ in nodes])
        (instances / name).write_text(json.dumps(instance))

    for current in (True, False):
        # Rust sees the current alias in ls. Blood reconstructs it from
        # the pinned selection without exposing that file to the client.
        selection = dict(Key=host, Name="zeta" if current else "", Global=False)
        (instances.parent / "current").write_text(json.dumps(selection))
        listing = []
        for name, nodes in workers.items():
            status = "stopped" if name == "idle" else "running"
            listing.append(json.dumps(dict(
                Name=name, Driver="docker-container", Current=current and name == "zeta",
                Nodes=[dict(Name=node, Endpoint=host, Status=status, IDs=ids) for node, ids in nodes])))
            # A templated ls may print the same builder for each of its nodes.
            if current:
                listing.extend([listing[-1]] * len(nodes))
        output = DOCKER["OTHER"]
        commands = []
        if not current:
            output = DOCKER["IMAGES"] + output + DOCKER["CACHE"]
            commands.extend(prefix + [kind, "prune", "-a", "-f"] for kind in ("image", "builder"))
        calls = [(prefix + ["version"], "Fixture version\n", 0),
                 (prefix + ["system", "df", "--format", DOCKER["FORMAT"]], output, 0),
                 (prefix + ["buildx", "ls", "--format", "{{json .}}"], "\n".join(listing) + "\n", 0)]
        # Rust prefers Current, then the lexical alias, and probes winners
        # by name. No du query may reach the losing alias or stopped worker.
        for name in (("middle", "zeta") if current else ("alpha", "middle")):
            reclaimable = "1GB" if name == "middle" else "500MB"
            usage = f"Reclaimable: {reclaimable}\nTotal: 1GB\n"
            calls.append((prefix + ["buildx", "du", "--builder", name], usage, 0))
            commands.append(prefix + ["buildx", "prune", "--builder", name, "-a", "-f"])
        rust = [(["docker", "context", "inspect"], context, 0), *calls]
        cmd, lines, status = calls[2]
        calls[2] = cmd, lines.replace('"Current": true', '"Current": false'), status
        yield "docker", "buildx-current" if current else "buildx-mixed", rust, calls, commands


def fixtures(home, host):
    prefix = ["docker", "--host", host]
    context = json.dumps([{"Endpoints": {"docker": {"Host": host}}}])
    for builder in (False, True):
        output = DOCKER["IMAGES"] + DOCKER["OTHER"] + (DOCKER["CACHE"] if builder else "")
        common = [(prefix + ["version"], "Fixture version\n", 0),
                  (prefix + ["system", "df", "--format", DOCKER["FORMAT"]], output, 0)]
        buildx = prefix + ["buildx", "ls", "--format", "{{json .}}"]
        rust = [(["docker", "context", "inspect"], context, 0), *common,
                (buildx, "" if builder else "unknown command: buildx\n", 0 if builder else 1)]
        commands = [prefix + [kind, "prune", "-a", "-f"] for kind in (["image", "builder"] if builder else ["image"])]
        yield "docker", "image-build" if builder else "no-buildx", rust, common, commands

    yield from buildx_fixtures(home, host, prefix, context)

    devices = []
    for udid in (SIM["OLD"], SIM["LIVE"]):
        data = home / "Library/Developer/CoreSimulator/Devices" / udid / "data"
        data.mkdir(parents=True)
        (data / "payload").write_bytes(os.urandom(8192))
        devices.append(dict(udid=udid, name="fixture", dataPath=str(data), dataPathSize=8192,
                            isAvailable=udid == SIM["LIVE"]))
    output = json.dumps({"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-18-0": devices}})
    calls = [(["xcrun", "--version"], "xcrun version 71.\n", 0), (["xcrun", *SIM["LIST"]], output, 0)]
    yield "simulators", "available-unavailable", calls, calls, [["xcrun", *SIM["DELETE"]]]


def compare(binaries, home, env, fixture, mcp):
    operation, name, original, candidate, commands = fixture
    params = dict(name="plan", arguments=dict(operation=operation))
    frame = dict(id=1, jsonrpc="2.0", method="tools/call", params=params)
    stdin = (json.dumps(frame) + "\n").encode() if mcp else b""
    args = ["mcp", "--structured-only"] if mcp else ["clean", operation, "--json"]
    calls = home / "calls.jsonl"
    streams = []
    problems = []
    for binary, replies in zip(binaries, (original, candidate)):
        (home / "replies.json").write_text(json.dumps(replies))
        calls.write_bytes(b"")
        assert env["PATH"].split(":") == [str(home / "bin")]
        path = home / ("reference" if binary == binaries[0] else "bin")
        proc = subprocess.run(["devtrim", *args], executable=binary, cwd=home, env=dict(env, PATH=str(path)),
                              input=stdin, capture_output=True, timeout=45)
        streams.append((proc.returncode, proc.stdout, proc.stderr))
        observed = [json.loads(line) for line in calls.read_bytes().splitlines()]
        if observed != [row[0] for row in replies]:
            problems.append(f"{binary.name} unexpected probes {observed!r}")
        try:
            assert proc.returncode == 0 and proc.stdout.count(b"\n") == 1
            plan = json.loads(proc.stdout)
            if mcp:
                plan = plan["result"]["structuredContent"]
                assert plan["eligible_for_mcp_apply"] is False
            assert not plan.get("applied") and not plan["errors"]
            assert len(bytes.fromhex(plan["plan_digest"])) == 32
            actions = [row["action"] for row in plan["findings"]]
            expected = [dict(type="command", program=a[0], args=a[1:]) for a in commands]
            if operation == "simulators":
                expected.append(dict(type="none"))
                assert SIM["LIVE"] in plan["findings"][-1]["note"]
            assert actions == expected
        except (AssertionError, KeyError, TypeError, ValueError, IndexError):
            problems.append(f"{binary.name} invalid preview")
    diff = [key for key, left, right in zip(("exit", "stdout", "stderr"), *streams) if left != right]
    result = dict(case=name, surface="mcp" if mcp else "cli", different=diff, errors=problems)
    if diff or problems:
        for label, (code, out, err) in zip(("rust", "blood"), streams):
            print(f"{name} {result['surface']} {label} exit={code} stdout={out!r} stderr={err!r}", file=sys.stderr)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    if sys.platform != "darwin" or not __debug__:
        parser.error("requires macOS and enabled assertions")
    reference = args.reference.resolve(strict=True)
    digest = hashlib.sha256(reference.read_bytes()).hexdigest()
    manifest = json.loads((ROOT / "tests.json").read_bytes())
    if digest != manifest["blood_candidate"]["rust_reference_sha256"]:
        parser.error("Reference SHA-256 differs from tests.json")
    build = runpy.run_path(str(Path(__file__).with_name("blood-guarded.py")))["build"]
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-commands-") as directory, \
            tempfile.TemporaryDirectory(prefix="devtrim-commands-build-") as workspace:
        home = Path(directory)
        folder = home / "bin"
        folder.mkdir(mode=0o700)
        assert Path(sys.executable).is_absolute() and not any(c.isspace() for c in sys.executable)
        (home / "reference").mkdir(mode=0o700)
        for fake in (home / "reference/docker", home / "reference/xcrun", folder / "xcrun"):
            fake.write_text(f"#!{sys.executable} -IB\n" + FAKE)
            fake.chmod(0o700)
        with DOCKER["fixture_socket"](home):
            cli = build(home, Path(workspace), prepare=lambda work: prepare(work, home))
            hashes = [digest, hashlib.sha256(cli.read_bytes()).hexdigest()]
            host = f"unix://{home}/.docker/run/docker.sock"
            env = dict(HOME=str(home), TMPDIR=str(home), LANG="en_US.UTF-8", PATH=str(folder), DOCKER_HOST=host)
            results, skipped = [], []
            for fixture in fixtures(home, host):
                if not path_lookup(fixture[0]):
                    skipped.append(fixture[1])
                    continue
                for mcp in (False, True):
                    results.append(compare((reference, cli), home, env, fixture, mcp))
            assert not (home / ".local/state/devtrim/journal.jsonl").exists()
    matched = sum(not row["different"] and not row["errors"] for row in results)
    print(json.dumps(dict(sha256=hashes, cases=results, matched=matched, total=len(results), skipped=skipped)))
    return int(bool(skipped) or matched != len(results))


if __name__ == "__main__":
    sys.exit(main())
