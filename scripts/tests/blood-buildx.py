"""Check Buildx worker binding and isolated configuration without a Docker daemon."""

import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


DOCKER = runpy.run_path(str(Path(__file__).with_name("blood-docker.py")))
GUARDED = runpy.run_path(str(Path(__file__).with_name("blood-guarded.py")))
snapshot = runpy.run_path(str(Path(__file__).with_name("blood-parity.py")))["snapshot"]


# This recorder never connects to the fixture socket or runs a plugin. A
# failed check is logged too, so a malformed probe cannot pass as a refusal.
FAKE = r'''
import json
import os
from pathlib import Path
import re
import stat
import sys

home = Path(__file__).parent
scenario = json.loads((home / "scenario.json").read_text())
journal = home / ".local/state/devtrim/journal.jsonl"
rows = journal.read_bytes().splitlines() if journal.exists() else []
args = sys.argv[1:]
event = dict(args=args, records=len(rows), valid=False)


def isolated_config():
    root = Path(os.environ["DOCKER_CONFIG"])
    assert re.fullmatch(r"/private/tmp/devtrim-buildx\.[A-Za-z0-9]{6}", str(root))
    event["config"] = str(root)
    buildx = root / "buildx"
    assert os.environ["BUILDX_CONFIG"] == str(buildx)
    instances = buildx / "instances"
    name = scenario["instance"]["Name"]
    for path, names in ((root, {"config.json", "buildx"}), (buildx, {"instances"}), (instances, {name})):
        meta = path.lstat()
        assert stat.S_ISDIR(meta.st_mode) and meta.st_uid == os.geteuid()
        assert not meta.st_mode & 0o077 and {p.name for p in path.iterdir()} == names
    for path, expected in ((root / "config.json", {"cliPluginsExtraDirs": [str(home / "bundle")]}),
                           (instances / name, scenario["instance"])):
        meta = path.lstat()
        assert stat.S_ISREG(meta.st_mode) and meta.st_uid == os.geteuid() and meta.st_nlink == 1
        assert json.loads(path.read_text()) == expected


def answer():
    assert os.getcwd() == "/"
    assert all(os.environ.get(k) == v for k, v in scenario["env"].items())
    assert not any(k in os.environ for k in ("DOCKER_CONTEXT", "BUILDX_BUILDER", "DOCKER_CERT_PATH",
                                            "DOCKER_TLS", "DOCKER_TLS_VERIFY"))
    if args in (scenario["version"], scenario["df"]):
        assert os.environ["DOCKER_CONFIG"] == "/var/empty" and "BUILDX_CONFIG" not in os.environ
        return "Fixture client and server\n" if args == scenario["version"] else scenario["output"]
    assert args in (scenario["ls"], scenario["du"], scenario["prune"])
    isolated_config()
    # Buildx writes activity records and lock state even when querying.
    state = Path(os.environ["BUILDX_CONFIG"])
    (state / ".lock").touch(mode=0o600)
    (state / "activity").mkdir(mode=0o755)
    (state / "activity" / scenario["instance"]["Name"]).write_text("fixture")
    last = json.loads(rows[-1]) if rows else {}
    pending = last.get("phase") == "attempt"
    if args == scenario["ls"]:
        builder = scenario["instance"]
        prior = [json.loads(line) for line in (home / "calls.jsonl").read_bytes().splitlines()]
        after_du = any(e["records"] == len(rows) and e["args"] == scenario["du"] for e in prior)
        changed = scenario["switch"] == "attempt" or (scenario["switch"] == "late" and after_du)
        worker = "worker-b" if pending and changed else scenario["worker"]
        event["worker"] = worker
        builder["Nodes"][0].update(Status="running", IDs=[worker])
        row = json.dumps(builder) + "\n"
        if scenario["switch"] == "conflict":
            builder["Nodes"][0]["IDs"] = ["worker-c"]
            return row + json.dumps(builder) + "\n"
        return row
    if args == scenario["du"]:
        return "Reclaimable: 500MB\nTotal: 1GB\n"
    assert pending and last["op"] == "docker" and last["argv"] == ["docker", *args]
    if scenario["switch"] == "close":
        (home / "simulate-close-error").touch()
    if scenario["switch"] == "journal":
        (home / "simulate-write-error").touch()
    return "Total reclaimed space: 0B\n"


try:
    output = answer()
    event["valid"] = True
finally:
    with (home / "calls.jsonl").open("a") as log:
        print(json.dumps(event), file=log)
print(output, end="")
'''


def exercise(cli, home):
    host = f"unix://{home}/.docker/run/docker.sock"
    env = dict(HOME=str(home), PATH=str(home / "bin"), TMPDIR=str(home), LANG="en_US.UTF-8", DOCKER_HOST=host)
    docker = home / ".docker"
    name = "local-fixture"
    instance = docker / "buildx/instances" / name
    instance.parent.mkdir(parents=True, mode=0o700)
    node = dict(Name=name + "0", Endpoint=host)
    builder = dict(Name=name, Driver="docker-container", Dynamic=False, Nodes=[node])

    def pin(endpoint):
        source = dict(builder, LastActivity="2025-01-01T00:00:00Z",
                      Nodes=[dict(node, Endpoint=endpoint, DriverOpts={"network": "fixture"},
                                  Flags=["--fixture"], Platforms=[{"os": "linux"}], Files={"extra": "YQ=="})])
        instance.write_text(json.dumps(source))

    pin(host)
    (docker / "config.json").write_text("invalid ambient Docker configuration")
    (docker / "contexts").mkdir()
    (docker / "contexts/fixture").write_text("unrelated context")
    (docker / "buildx/current").write_text(json.dumps({"Key": host, "Name": name, "Global": False}))
    journal = home / ".local/state/devtrim/journal.jsonl"
    log = home / "calls.jsonl"
    prefix = ["--host", host]
    version = [*prefix, "version"]
    df = [*prefix, "system", "df", "--format", DOCKER["FORMAT"]]
    ls = [*prefix, "buildx", "ls", "--format", "{{json .}}"]
    du = [*prefix, "buildx", "du", "--builder", name]
    prune = [*prefix, "buildx", "prune", "--builder", name, "-a", "-f"]
    child = dict(HOME="/var/empty", PATH="/usr/bin:/bin", LC_ALL="C", DOCKER_HOST=host, DOCKER_BUILDKIT="0")
    clean = ["clean", "docker", "--json"]

    def invoke(args, *, worker="worker-a", switch=False, code=0, dispatch=False):
        scenario = dict(instance=builder, version=version, df=df, ls=ls, du=du, prune=prune,
                        env=child, output=DOCKER["OTHER"], worker=worker, switch=switch)
        (home / "scenario.json").write_text(json.dumps(scenario))
        log.write_bytes(b"")
        before = snapshot(docker)
        result = subprocess.run([cli, *args], cwd=home, env=env, input=b"", capture_output=True, timeout=45)
        events = [json.loads(line) for line in log.read_bytes().splitlines()]
        assert snapshot(docker) == before, "fixture Docker state changed"
        for event in events:
            assert event["valid"], (event, result)
            if "config" in event:
                assert not os.path.lexists(event["config"]), event
        assert sum(e["args"] == prune for e in events) == int(dispatch), events
        assert result.returncode == code and result.stdout.count(b"\n") == 1, (result, events)
        return json.loads(result.stdout), events

    preview, events = invoke(clean)
    assert [e["args"] for e in events] == [version, df, ls, du], events
    finding, = preview["findings"]
    assert finding["action"] == dict(type="command", program="docker", args=prune), finding
    assert finding["size_bytes"] == 500_000_000 and not preview["errors"], preview
    digest = preview["plan_digest"]
    apply = [*clean, "--apply", "-y", "--expect-digest", digest]
    context = "desktop-linux"
    metadata = docker / "contexts/meta" / hashlib.sha256(context.encode()).hexdigest() / "meta.json"
    metadata.parent.mkdir(mode=0o700, parents=True)

    def point_at(endpoint):
        metadata.write_text(json.dumps(dict(Name=context, Endpoints=dict(docker=dict(Host=endpoint, SkipTLSVerify=False)))))

    pin(context)
    point_at(host)
    resolved, _ = invoke(clean)
    assert resolved == preview, resolved
    point_at("tcp://unreachable.invalid:1234")
    redirected, events = invoke(apply, code=1)
    assert redirected["errors"] and all(e["args"] in (version, df) for e in events) and not journal.exists()
    metadata.unlink()
    metadata.symlink_to(docker / "config.json")
    blocked, events = invoke(clean, code=1)
    assert blocked["errors"] and "plan_digest" not in blocked and all(e["args"] in (version, df) for e in events)
    pin(host)
    changed, _ = invoke(clean, worker="worker-b")
    assert changed["findings"] == preview["findings"] and changed["plan_digest"] != digest, changed
    stale, _ = invoke(apply, worker="worker-b", code=1)
    assert "drifted" in stale["errors"][0] and not journal.exists(), stale
    pin(host + ".other")
    redirected, events = invoke(apply, code=1)
    assert redirected["errors"] and not journal.exists(), redirected
    assert all(e["args"] in (version, df) for e in events), events
    pin(host)

    def receipt(offset, status):
        rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
        attempt, finish = rows[offset:]
        assert attempt["phase"] == "attempt" and attempt["op"] == "docker" and attempt["action"] == "command"
        assert attempt["argv"] == ["docker", *prune]
        assert finish["phase"] == "result" and finish["id"] == attempt["id"] and finish["status"] == status
        return attempt["id"]

    conflict, events = invoke(apply, switch="conflict", code=1)
    assert conflict["errors"] and not journal.exists() and events[-1]["args"] == ls
    refused, events = invoke(apply, switch="attempt", code=1)
    assert refused["errors"] and refused["summary"]["items_touched"] == 0, refused
    assert any(e["args"] == ls and e["records"] == 1 and e["worker"] == "worker-b" for e in events), events
    previous = receipt(0, "error")
    late, events = invoke(apply, switch="late", code=1)
    assert late["errors"] and late["summary"]["items_touched"] == 0, late
    assert events[-1]["args"] == ls and events[-1]["worker"] == "worker-b", events
    assert receipt(2, "error") != previous
    success, events = invoke(apply, dispatch=True)
    assert not success["errors"] and success["summary"]["items_touched"] == 1, success
    pending = [e["args"] for e in events if e["records"] == 5]
    assert pending[-4:] == [ls, du, ls, prune], events
    assert receipt(4, "ok") != previous
    closed, events = invoke(apply, switch="close", code=1, dispatch=True)
    assert closed["summary"]["items_touched"] == 1 and closed["results"][0]["status"] == "ok", closed
    assert "private Buildx configuration" in closed["errors"][0], closed
    receipt(6, "ok")
    (home / "simulate-close-error").unlink()
    lost, _ = invoke(apply, switch="journal", code=1, dispatch=True)
    assert lost["summary"]["items_touched"] == 0 and lost["results"][0]["status"] == "unknown", lost
    pending = journal.read_bytes()
    assert json.loads(pending.splitlines()[-1])["phase"] == "attempt"
    (home / "simulate-write-error").unlink()
    blocked, _ = invoke(apply, code=1)
    assert "previous apply outcome unknown" in blocked["errors"][0] and journal.read_bytes() == pending


def prepare(work, home, fake):
    DOCKER["prepare"](work, home, fake)
    # Simulate an error after the owned directory is actually gone. This
    # must retain a known prune outcome and leave no files on the test Mac.
    sink = work / "blood/buildx_config.c"
    source = sink.read_text()
    before = "return !close(fd) && ok ? 0 : -1;"
    assert source.count(before) == 1
    marker = json.dumps(str(home / "simulate-close-error"))
    sink.write_text(source.replace(before, f"return !close(fd) && ok && access({marker}, F_OK) ? 0 : -1;"))
    journal = work / "blood/journal_write.c"
    source = journal.read_text()
    before = "if (count != SLOTS || len < 2"
    assert source.count(before) == 1
    marker = json.dumps(str(home / "simulate-write-error"))
    journal.write_text(source.replace(before, f"if (!access({marker}, F_OK)) return -1;\n    " + before))


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise SystemExit("Requires macOS and enabled assertions")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-bx-") as directory, \
            tempfile.TemporaryDirectory(prefix="devtrim-bx-build-") as workspace:
        home = Path(directory)
        assert Path(sys.executable).is_absolute() and not any(c.isspace() for c in sys.executable)
        fake = home / "fixture-client"
        fake.write_text(f"#!{sys.executable} -IB\n" + FAKE)
        fake.chmod(0o700)
        (home / "bin").mkdir(mode=0o700)
        with DOCKER["fixture_socket"](home):
            plugin = home / "bundle/docker-buildx"
            plugin.write_bytes(bytes.fromhex("cffaedfe 0c000001 00000000 02000000"))
            plugin.chmod(0o755)
            cli = GUARDED["build"](home, Path(workspace), prepare=lambda work: prepare(work, home, fake))
            assert cli.resolve(strict=True) == Path(workspace).resolve() / "devtrim"
            exercise(cli, home)
    print("Blood isolated Buildx worker identity and command journal checks passed")
