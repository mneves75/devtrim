"""Exercise Docker plans and command admission with a private socket and no daemon."""

import json
import os
from pathlib import Path
import runpy
import socket
import subprocess
import sys
import tempfile


CLIENT = "/Applications/Docker.app/Contents/Resources/bin/docker"
FORMAT = "{{.Type}}\t{{.Size}}\t{{.Reclaimable}}\t{{.Active}}"
IMAGES = "Images\t1GB\t500MB (50%)\t1\n"
CACHE = "Build Cache\t2GiB\t500MB\t0\n"
OTHER = "Containers\t10GB\t9GB\t1\nLocal Volumes\t5GB\t5GB\t0\n"


# No socket or subprocess API. Simulate a disappearing image estimate only
# after the first successful prune in this invocation. The builder persists.
FAKE = r'''
import json
import os
from pathlib import Path
import signal
import sys

home = Path(__file__).parent
scenario = json.loads((home / "scenario.json").read_text())
journal = home / ".local/state/devtrim/journal.jsonl"
rows = journal.read_bytes().splitlines() if journal.exists() else []
log = home / "calls.jsonl"
prior = [json.loads(line)[0] for line in log.read_bytes().splitlines()]
args = sys.argv[1:]
with log.open("a") as stream:
    print(json.dumps([args, len(rows)]), file=stream)
if os.getcwd() != "/" or any(os.environ.get(k) != v for k, v in scenario["env"].items()):
    sys.exit(90)
if args == scenario["version"]:
    print("Fixture client and server")
elif args == scenario["df"]:
    pending = rows and json.loads(rows[-1])["phase"] == "attempt"
    if scenario["image"] in prior or (scenario["mode"] == "changed" and pending):
        print(scenario["remaining"], end="")
    else:
        print(scenario["output"], end="")
elif args in (scenario["image"], scenario["builder"]) and rows:
    last = json.loads(rows[-1])
    if last["phase"] != "attempt" or last["argv"] != ["docker", *args] or last["op"] != "docker":
        sys.exit(91)
    if scenario["mode"] == "lost":
        signal.raise_signal(signal.SIGKILL)
    if scenario["mode"] == "failed":
        sys.exit(37)
    print("Total reclaimed space: 0B")
else:
    sys.exit(92)
'''


def prepare(work, home, fake):
    # Substitute the deployment paths, root UID and account lookup in the
    # isolated build. Keep the directory walk, binary/ACL checks, socket
    # fstatat and change detection, even though the recorder never connects.
    source = work / "blood/docker_client.blood"
    text = source.read_text()
    for before, after, count in (
        ('"/usr/local/bin/docker"', json.dumps(str(home / "bin/docker")), 1),
        ('"/usr/local/bin"', json.dumps(str(home / "bin")), 1),
        ('"/Applications/Docker.app/Contents/Resources/bin"', json.dumps(str(home / "bundle")), 1),
        ('"/Applications/Docker.app/Contents/Resources/cli-plugins"', json.dumps(str(home / "bundle")), 1),
        (json.dumps(CLIENT), json.dumps(str(home / "bundle/docker")), 1),
        ('program: docker_program()', "program: " + json.dumps(str(fake)), 1),
        ('account_home_matches(home)', "(home == " + json.dumps(str(home)) + ")", 1),
        ('std.sys.stat_uid(named) != 0', f'std.sys.stat_uid(named) != {os.geteuid()}', 1),
        ('std.sys.stat_uid(st) != 0', f'std.sys.stat_uid(st) != {os.geteuid()}', 2),
        ('if (root_only &&', 'if (root_only && std.sys.stat_uid(st) != 0 &&', 1),
        ('"Docker directory", path, false', '"Docker directory", path, path.starts_with("/private/tmp/")', 1),
    ):
        assert text.count(before) == count, before
        text = text.replace(before, after)
    source.write_text(text)
    apply = work / "blood/docker_apply.blood"
    text = apply.read_text()
    account = "account_home_matches(home)"
    assert text.count(account) == 1
    apply.write_text(text.replace(account, "(home == " + json.dumps(str(home)) + ")"))
    for path in (work / "blood").glob("docker*.blood"):
        text = path.read_text()
        assert CLIENT not in text and "/usr/local/bin/docker" not in text, path


def fixture_socket(home):
    # Use only the shape read by the Mach-O check. This header has no code.
    executable = home / "bundle/docker"
    executable.parent.mkdir(mode=0o700)
    executable.write_bytes(bytes.fromhex("cffaedfe 0c000001 00000000 02000000"))
    executable.chmod(0o755)
    (home / "bin/docker").symlink_to(executable)
    path = home / ".docker/run/docker.sock"
    path.parent.mkdir(mode=0o700, parents=True)
    endpoint = socket.socket(socket.AF_UNIX)
    endpoint.bind(str(path))
    return endpoint


def exercise(cli, home):
    host = f"unix://{home}/.docker/run/docker.sock"
    env = dict(HOME=str(home), PATH=str(home / "bin"), TMPDIR=str(home), LANG="en_US.UTF-8", DOCKER_HOST=host)
    prefix = ["--host", host]
    version = [*prefix, "version"]
    df = [*prefix, "system", "df", "--format", FORMAT]
    image, builder = ([*prefix, name, "prune", "-a", "-f"] for name in ("image", "builder"))
    journal = home / ".local/state/devtrim/journal.jsonl"
    log = home / "calls.jsonl"
    clean = ["clean", "docker", "--json"]

    def invoke(args, *, mode="ok", output=IMAGES + OTHER + CACHE, endpoint=host,
               request=b"", code=0, dispatch=()):
        child = dict(HOME="/var/empty", DOCKER_CONFIG="/var/empty", PATH="/usr/bin:/bin",
                     LC_ALL="C", DOCKER_HOST=host, DOCKER_BUILDKIT="0")
        scenario = dict(version=version, df=df, image=image, builder=builder, env=child,
                        mode=mode, output=output, remaining=OTHER + CACHE)
        (home / "scenario.json").write_text(json.dumps(scenario))
        log.write_bytes(b"")
        result = subprocess.run([cli, *args], cwd=home, env=dict(env, DOCKER_HOST=endpoint),
                                input=request, capture_output=True, timeout=45)
        events = [json.loads(line) for line in log.read_bytes().splitlines()]
        assert [a for a, _ in events if a not in (version, df)] == list(dispatch), events
        assert result.returncode == code and result.stdout.count(b"\n") == 1, (args, result, events)
        return json.loads(result.stdout), events

    def refused():
        result, calls = invoke(clean, code=1)
        assert result["errors"] and "plan_digest" not in result and not calls and not journal.exists(), result

    # A lookalike regular file, symlink, writable binary or writable parent
    # must fail before the first version probe.
    sock = home / ".docker/run/docker.sock"
    real = sock.rename(sock.with_name("saved.sock"))
    sock.touch()
    refused()
    sock.unlink()
    sock.symlink_to(real)
    refused()
    sock.unlink()
    real.rename(sock)
    binary = home / "bundle/docker"
    for path in (binary, binary.parent, sock.parent):
        mode = path.stat().st_mode & 0o777
        path.chmod(mode | 0o020)
        refused()
        path.chmod(mode)
    preview, events = invoke(clean)
    assert [a for a, _ in events] == [version, df], events
    assert [r["action"] for r in preview["findings"]] == [
        dict(type="command", program="docker", args=a) for a in (image, builder)
    ], preview
    assert [r["size_bytes"] for r in preview["findings"]] == [500_000_000, 2**31]
    digest = preview["plan_digest"]
    apply = [*clean, "--apply", "-y", "--expect-digest", digest]

    def mcp(tool, **arguments):
        params = dict(name=tool, arguments=dict(operation="docker", **arguments))
        request = dict(jsonrpc="2.0", id=1, method="tools/call", params=params)
        reply, _ = invoke(["mcp", "--allow-apply", "--structured-only"],
                          request=json.dumps(request).encode() + b"\n")
        return reply["result"]

    plan = mcp("plan")["structuredContent"]
    assert not plan["eligible_for_mcp_apply"] and plan["plan_digest"] == digest
    denied = mcp("apply", approved_by_user=True, dry_run=False, plan_digest=digest)
    assert denied["isError"] and "typed command" in denied["content"][0]["text"], denied

    invalid, _ = invoke(clean, output=IMAGES + "Build Cache\t1GB\tbad\t3\n", code=1)
    assert invalid["errors"] and "plan_digest" not in invalid, invalid
    stale, _ = invoke(apply, output=IMAGES.replace("500MB", "400MB") + CACHE, code=1)
    assert "drifted" in stale["errors"][0], stale
    different, events = invoke(apply, endpoint=host + ".other", code=1)
    assert different["errors"] and not events and not journal.exists(), different

    def rows():
        return [json.loads(line) for line in journal.read_bytes().splitlines()]

    def pair(offset, command, status):
        records = rows()
        start, finish = records[offset:offset + 2]
        assert start["phase"] == "attempt" and start["op"] == "docker" and start["action"] == "command"
        assert start["argv"] == ["docker", *command]
        assert finish["phase"] == "result" and finish["id"] == start["id"] and finish["status"] == status

    success, events = invoke(apply, dispatch=(image, builder))
    assert success["summary"]["items_touched"] == 2 and not success["errors"], success
    # Both estimates come from one coherent df observation in each of
    # preview and preflight. Each journaled command then gets a fresh pair.
    assert [args for args, records in events if not records] == [version, df] * 2, events
    assert len(rows()) == 4
    for offset, command in ((0, image), (2, builder)):
        pair(offset, command, "ok")
        assert events.index([df, offset + 1]) < events.index([command, offset + 1]), events

    changed, events = invoke(apply, mode="changed", code=1)
    assert changed["errors"] and [df, 5] in events and len(rows()) == 6, (changed, events)
    pair(4, image, "error")
    failed, _ = invoke(apply, mode="failed", code=1, dispatch=(image,))
    assert "exit status: 37" in failed["errors"][0] and len(rows()) == 8, failed
    assert [item["status"] for item in failed["results"]] == ["error", "not_attempted"], failed
    pair(6, image, "error")

    # Exercise the same pinned recorder from the PTY, including rechecks
    # under each journal lock and receipt accounting for both commands.
    invoke(clean)
    terminal_commands(cli, home, env, b"7", 2, digest, "image prune -a -f")
    events = [json.loads(line) for line in log.read_bytes().splitlines()]
    assert [a for a, _ in events if a not in (version, df)] == [image, builder], events
    assert len(rows()) == 12
    for offset, command in ((8, image), (10, builder)):
        pair(offset, command, "ok")
        assert events.index([df, offset + 1]) < events.index([command, offset + 1]), events

    lost, _ = invoke(apply, mode="lost", code=1, dispatch=(image,))
    assert lost["errors"] and lost["summary"]["items_touched"] == 0, lost
    assert [item["status"] for item in lost["results"]] == ["unknown", "not_attempted"], lost
    pending = journal.read_bytes()
    assert len(rows()) == 13 and rows()[-1]["phase"] == "attempt" and rows()[-1]["argv"] == ["docker", *image]
    blocked, _ = invoke(apply, code=1)
    assert "previous apply outcome unknown" in blocked["errors"][0] and journal.read_bytes() == pending


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise SystemExit("Requires macOS and enabled assertions")
    guarded = runpy.run_path(str(Path(__file__).with_name("blood-guarded.py")))
    build, terminal_commands = guarded["build"], guarded["terminal_commands"]
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-docker-") as directory, \
            tempfile.TemporaryDirectory(prefix="devtrim-docker-build-") as workspace:
        home = Path(directory)
        assert Path(sys.executable).is_absolute() and not any(c.isspace() for c in sys.executable)
        header = f"#!{sys.executable} -IB\n"
        fake = home / "fixture-client"
        fake.write_text(header + FAKE)
        fake.chmod(0o700)
        (home / "bin").mkdir(mode=0o700)
        with fixture_socket(home):
            cli = build(home, Path(workspace), prepare=lambda copy: prepare(copy, home, fake))
            exercise(cli, home)
    print("Blood isolated Docker admission and journal checks passed")
