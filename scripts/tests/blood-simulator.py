"""Exercise simulator command admission with a private fake and disposable profiles only."""

import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


OLD = "60E60E60-0000-4000-8000-000000000001"
KEPT = "07E907E9-0000-4000-8000-000000000002"
LIVE = "A10A10A1-0000-4000-8000-000000000003"
LIST = ["simctl", "list", "devices", "--json"]
DELETE = ["simctl", "delete", OLD]


# The child has no subprocess or device APIs. Record even unexpected argv
# before refusing it. A lost result kills only the fixture child itself.
FAKE = r'''
import json
import os
from pathlib import Path
import signal
import sys

home = Path(__file__).parent
if os.environ.get("HOME") != str(home) or sys.stdin.isatty():
    sys.exit(90)
scenario = json.loads((home / "scenario.json").read_text())
log = home / "calls.jsonl"
journal = home / ".local/state/devtrim/journal.jsonl"
rows = journal.read_bytes().splitlines() if journal.exists() else []
args = sys.argv[1:]
with log.open("a") as stream:
    print(json.dumps([args, len(rows)]), file=stream)
if args == ["--version"]:
    print("xcrun version 71.")
elif args == ["simctl", "list", "devices", "--json"]:
    count = sum(json.loads(line)[0] == args for line in log.read_bytes().splitlines())
    devices = scenario["devices"]
    pending = rows and json.loads(rows[-1])["phase"] == "attempt"
    if scenario["swap_data"] and count == 2:
        # Keep the old directory allocated and move the very same payload
        # into the replacement so even its allocated blocks are unchanged.
        data = home / "Library/Developer/CoreSimulator/Devices" / scenario["delete"][2] / "data"
        original = data.rename(home / "original-data")
        data.mkdir()
        (original / "payload").rename(data / "payload")
    if count >= scenario["available_at"] or (scenario["after_admission"] and pending):
        devices[0]["isAvailable"] = True
    print(json.dumps({"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-18-0": devices}}))
elif args == scenario["delete"] and rows:
    attempt = json.loads(rows[-1])
    if attempt["phase"] != "attempt" or attempt["argv"] != ["xcrun", *args]:
        sys.exit(91)
    if scenario["lost"]:
        signal.raise_signal(signal.SIGKILL)
else:
    sys.exit(92)
'''


def prepare(work, home, fake):
    # Patch only the disposable build's program literals. Keep the public
    # action, digest, journal and argument validation identical to production.
    literal = 'program: "/usr/bin/xcrun"'
    account = "account_home_matches(home)"
    for name in ("simulator.blood", "simulator_apply.blood"):
        source = work / "blood" / name
        text = source.read_text()
        assert text.count(literal) == 1, name
        text = text.replace(literal, "program: " + json.dumps(str(fake)))
        if name == "simulator_apply.blood":
            assert text.count(account) == 1
            text = text.replace(account, "(home == " + json.dumps(str(home)) + ")")
        if "/usr/bin/xcrun" in text or 'program: "xcrun"' in text or account in text:
            raise AssertionError(f"unisolated simulator invocation in {name}")
        source.write_text(text)


def exercise(cli, home):
    root = home / "Library/Developer/CoreSimulator/Devices"
    journal = home / ".local/state/devtrim/journal.jsonl"
    log = home / "calls.jsonl"
    env = dict(HOME=str(home), PATH="/usr/bin:/bin", TMPDIR=str(home), LANG="en_US.UTF-8")
    data = os.urandom(8192)
    devices = []
    for udid in (OLD, KEPT, LIVE):
        folder = root / udid / "data"
        folder.mkdir(parents=True)
        (folder / "payload").write_bytes(data)
        devices.append(dict(udid=udid, dataPath=str(folder), name="fixture", dataPathSize=len(data),
                            isAvailable=udid == LIVE))
    config = home / ".config/devtrim.toml"
    config.parent.mkdir(mode=0o700)
    config.write_text(f'protect = ["~/Library/Developer/CoreSimulator/Devices/{KEPT}"]\n')

    def invoke(args, *, records=devices, available_at=1000, after_admission=False, lost=False, swap_data=False,
               request=None, code=0, dispatch=False):
        scenario = dict(devices=records, available_at=available_at, after_admission=after_admission,
                        lost=lost, swap_data=swap_data, delete=DELETE)
        (home / "scenario.json").write_text(json.dumps(scenario))
        log.write_bytes(b"")
        stdin = dict(stdin=subprocess.DEVNULL) if request is None else dict(input=request)
        result = subprocess.run([cli, *args], cwd=home, env=env, timeout=45, capture_output=True, **stdin)
        events = [json.loads(line) for line in log.read_bytes().splitlines()]
        calls = [argv for argv, _ in events]
        assert [argv for argv in calls if argv not in (["--version"], LIST)] == ([DELETE] if dispatch else []), events
        assert result.returncode == code and result.stdout.count(b"\n") == 1, (args, result, events)
        return json.loads(result.stdout), events

    clean = ["clean", "simulators", "--json"]
    preview, events = invoke(clean)
    assert [args for args, _ in events] == [["--version"], LIST], events
    commands = [row for row in preview["findings"] if row["action"]["type"] == "command"]
    assert len(commands) == 1 and commands[0]["action"]["program"] == "xcrun", preview
    assert commands[0]["action"]["args"] == DELETE and not commands[0].get("path")
    assert any(row["action"]["type"] == "none" and LIVE in row["note"] for row in preview["findings"])
    assert KEPT not in json.dumps(preview["findings"]) and not journal.exists()
    digest = preview["plan_digest"]
    apply = [*clean, "--apply", "-y", "--expect-digest", digest]

    def mcp(tool, **arguments):
        params = dict(name=tool, arguments=dict(operation="simulators", **arguments))
        request = dict(jsonrpc="2.0", id=1, method="tools/call", params=params)
        reply, _ = invoke(["mcp", "--allow-apply", "--structured-only"],
                          request=json.dumps(request).encode() + b"\n")
        return reply["result"]

    plan = mcp("plan")["structuredContent"]
    assert not plan["eligible_for_mcp_apply"] and plan["plan_digest"] == digest
    denied = mcp("apply", approved_by_user=True, dry_run=False, plan_digest=digest)
    assert denied["isError"] and "typed command" in denied["content"][0]["text"], denied

    for invalid in ([*devices, devices[0]], [dict(devices[0], udid="unavailable")]):
        denied, _ = invoke(clean, records=invalid, code=1)
        assert denied["errors"] and "plan_digest" not in denied, denied
    drift = [dict(device, isAvailable=device["udid"] == OLD) for device in devices]
    denied, _ = invoke(apply, records=drift, code=1)
    assert "drifted" in denied["errors"][0], denied
    denied, events = invoke(apply, available_at=2, code=1)
    assert denied["errors"] and sum(args == LIST for args, _ in events) >= 2, events
    assert not journal.exists()

    # Swap only data between the initial plan and the first admission check.
    # The wire digest stays stable. This process must reject the old approval.
    folder = root / OLD / "data"
    device, original, payload = folder.parent.stat(), folder.stat(), (folder / "payload").stat()
    denied, events = invoke(apply, swap_data=True, code=1)
    assert denied["errors"] and events.count([LIST, 0]) >= 2 and not journal.exists(), events
    assert os.path.samestat(device, folder.parent.stat()) and not os.path.samestat(original, folder.stat())
    assert os.path.samestat(original, (home / "original-data").stat())
    current = (folder / "payload").stat()
    assert os.path.samestat(payload, current) and current.st_blocks == payload.st_blocks
    fresh, _ = invoke(clean)
    assert fresh == preview, fresh

    # A prior check and a second list under the journal lock must precede
    # the single command. Available and protected devices stay out of argv.
    success, events = invoke(apply, dispatch=True)
    assert success["summary"]["items_touched"] == 1 and not success["errors"], success
    assert [n for args, n in events if args == LIST].count(0) >= 2
    assert [LIST, 1] in events and events[-1] == [DELETE, 1], events
    start, finish = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert start["phase"] == "attempt" and start["op"] == "simulators"
    assert start["action"] == "command" and start["argv"] == ["xcrun", *DELETE]
    assert finish["phase"] == "result" and finish["id"] == start["id"] and finish["status"] == "ok"

    # Flip availability only once the second attempt is durable. Unlike a
    # lost reply, this is a known refusal that must close its journal pair.
    denied, events = invoke(apply, after_admission=True, code=1)
    assert denied["errors"] and [LIST, 3] in events, (denied, events)
    rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert len(rows) == 4 and rows[:2] == [start, finish]
    attempt, refused = rows[2:]
    assert attempt["phase"] == "attempt" and attempt["argv"] == start["argv"]
    assert refused["phase"] == "result" and refused["status"] == "error" and refused["id"] == attempt["id"]

    invoke(clean)
    terminal_commands(cli, home, env, b"5", 1, digest, "xcrun simctl delete " + OLD)
    events = [json.loads(line) for line in log.read_bytes().splitlines()]
    assert [a for a, _ in events if a not in (["--version"], LIST)] == [DELETE], events
    assert [LIST, 5] in events and events[-1] == [DELETE, 5], events
    rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert len(rows) == 6 and rows[-2]["argv"] == start["argv"]
    assert rows[-1]["id"] == rows[-2]["id"] and rows[-1]["status"] == "ok"

    unknown, _ = invoke(apply, lost=True, dispatch=True, code=1)
    assert unknown["errors"] and unknown["summary"]["items_touched"] == 0, unknown
    pending = journal.read_bytes()
    rows = [json.loads(line) for line in pending.splitlines()]
    assert len(rows) == 7 and rows[-1]["phase"] == "attempt" and rows[-1]["argv"] == start["argv"]
    assert len({start["id"], attempt["id"], rows[-1]["id"]}) == 3
    for _ in range(2):
        blocked, _ = invoke(apply, code=1)
        assert "previous apply outcome unknown" in blocked["errors"][0], blocked
        assert journal.read_bytes() == pending
    for device in devices:
        assert (Path(device["dataPath"]) / "payload").read_bytes() == data


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise SystemExit("Requires macOS and enabled assertions")
    guarded = runpy.run_path(str(Path(__file__).with_name("blood-guarded.py")))
    build, terminal_commands = guarded["build"], guarded["terminal_commands"]
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-sim-") as directory, \
            tempfile.TemporaryDirectory(prefix="devtrim-sim-build-") as workspace:
        home = Path(directory)
        fake = home / "fixture-probe"
        assert Path(sys.executable).is_absolute() and not any(c.isspace() for c in sys.executable)
        fake.write_text(f"#!{sys.executable} -IB\n" + FAKE)
        fake.chmod(0o700)
        work = Path(workspace)
        cli = build(home, work, prepare=lambda copy: prepare(copy, home, fake))
        for name in ("simulator.blood", "simulator_apply.blood"):
            copied = (work / "blood" / name).read_text()
            assert str(fake) in copied and "/usr/bin/xcrun" not in copied
        exercise(cli, home)
    print("Blood isolated simulator admission and lost-result controls passed")
