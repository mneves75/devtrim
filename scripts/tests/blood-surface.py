"""Compare the current Rust and Blood builds in CI, separately from release parity."""

import argparse
import hashlib
import json
from pathlib import Path
import runpy
import sys
import tempfile


FEATURES = runpy.run_path(str(Path(__file__).with_name("blood-features.py")))
PLANS = runpy.run_path(str(Path(__file__).with_name("blood-plan-parity.py")))
COMMON = FEATURES["COMMON"]


def compare(binaries, home, command, data=b"", *, diagnostics=False, fixture=None):
    before = COMMON["snapshot"](home)
    streams = []
    for role, binary in zip(("Rust", "Blood"), binaries, strict=True):
        code, out, err = COMMON["run"](binary, command, home, fixture, data=data)
        if COMMON["snapshot"](home) != before:
            raise SystemExit(f"{role} changed the fixture during {command}")
        if (not out or code not in (0, 1) or (not diagnostics and (code or err))
                or (fixture == "no-status-tools" and (code != 1 or err))):
            raise SystemExit(f"{role} failed {command} (exit {code}, stdout {len(out)}, stderr {len(err)} bytes)")
        streams.append((code, out, err))
    (rc, rust, errors), (status, blood, stderr) = streams
    if (rc, errors) != (status, stderr):
        raise SystemExit(f"Rust and Blood differ for {command} in exit or stderr ({rc} vs {status})")
    if rust != blood:
        offset = next((i for i, (a, b) in enumerate(zip(rust, blood)) if a != b), min(len(rust), len(blood)))
        line = rust.count(b"\n", 0, offset) + 1
        message = f"Rust and Blood differ for {command} at stdout line {line}, byte {offset}"
        if data and line <= min(len(rust.splitlines()), len(blood.splitlines())):
            docs = [json.loads(raw.splitlines()[line - 1]) for raw in (rust, blood)]
            fields = sorted(set(COMMON["differing_fields"](*docs)))
            message += f" (MCP fields: {fields})"
        raise SystemExit(message)
    return rust


def check_cli(binaries, home):
    root = compare(binaries, home, "--help").decode()
    commands = root.split("Commands:\n", 1)[1].split("\n\n", 1)[0]
    names = [row.split()[0] for row in commands.splitlines()]
    if sorted(names) != sorted([*COMMON["COMMANDS"], "help"]):
        raise SystemExit("Update the command coverage in blood-parity.py to match Rust --help")
    for command in COMMON["COMMANDS"]:
        out = compare(binaries, home, f"{command} --help")
        if command == "clean":
            targets = ", ".join(["all", *COMMON["CATEGORIES"]])
            if f"[possible values: {targets}]" not in out.decode():
                raise SystemExit("Update the clean categories in blood-parity.py to match Rust")
    for command in ("skill", "completions bash", "completions zsh", "completions fish",
                    "history --limit 1", "--json history --limit 1", "history --limit 1 --json"):
        out = compare(binaries, home, command)
        if "--json" in command and not COMMON["witnessed"]("history", json.loads(out), home):
            raise SystemExit(f"{command} did not return the journal fixture")
    # With no available probes the two processes observe identical inputs.
    text = compare(binaries, home, "status", diagnostics=True, fixture="no-status-tools")
    report = json.loads(compare(binaries, home, "status --json", diagnostics=True, fixture="no-status-tools"))
    assert b"health unknown (no signal could be read)" in text
    assert report["health"] == dict(score=100, missing_inputs=["disk", "memory", "load", "thermal"])
    assert report["unavailable"] and not report["top_processes"]


def check_mcp(binaries, home):
    # Never submit a live apply, even when checking opt-in capability reporting.
    data = FEATURES["tool_frames"]([("apply", dict(operation="artifacts", dry_run=True)), ("apply", {})])
    expected = sorted({name for name, _ in FEATURES["calls"]()})
    for mode in ("mcp", "mcp --structured-only", "mcp --allow-apply", "mcp --allow-apply --structured-only",
                 "mcp --root=", "mcp --structured-only --root= --root=example"):
        replies = [json.loads(line) for line in compare(binaries, home, mode, data).splitlines()]
        if [reply["id"] for reply in replies] != [0, 1, 2]:
            raise SystemExit(f"{mode} returned incomplete or reordered replies")
        listing, preview, failure = (reply["result"] for reply in replies)
        if sorted(tool["name"] for tool in listing["tools"]) != expected:
            raise SystemExit("Update the tool coverage in blood-features.py to match Rust tools/list")
        payload = preview["structuredContent"]
        enabled = "--allow-apply" in mode
        if (preview["isError"] or payload["dry_run"] is not True or payload["applied"] is not False
                or payload["allow_apply_enabled"] is not enabled or payload["eligible_for_mcp_apply"] is not enabled
                or bool(preview["content"]) != ("--structured-only" not in mode)
                or not failure["isError"] or not failure["content"][0]["text"]):
            raise SystemExit(f"Unexpected dry run, authorization or content in {mode}")


def check_metadata(binaries, home):
    """Check the versioned fields separately from the strict release comparison."""
    before = COMMON["snapshot"](home)
    pairs = []
    for binary in binaries:
        outputs = []
        for command, fixture in (("--version", None), ("manpage", None), ("mcp --structured-only", "initialize")):
            code, out, err = COMMON["run"](binary, command, home, fixture)
            assert code == 0 and not err and COMMON["snapshot"](home) == before, command
            outputs.append(out)
        version, roff, reply = outputs
        product, number = version.strip().split()
        assert product == b"devtrim" and number
        lines = roff.splitlines()
        assert lines[2].lower().startswith(b".th devtrim 1 ") and version.strip() in lines[2]
        token = b"v" + number.replace(b"-", b"\\-")
        assert lines[-4:] == [b".SH VERSION", token, b".SH AUTHORS", b"Marcus Neves"]
        server = json.loads(reply)
        assert server["result"]["serverInfo"].pop("version") == number.decode()
        pairs.append((b" ".join(lines[:2] + lines[3:-4]).split(), server))
    assert pairs[0] == pairs[1], "The manual body or MCP handshake differs beyond version and formatting"


def check_scope(binaries, home):
    # An empty default folder would hide an accidental fallback to ~/dev.
    COMMON["seed"](home, "tagged")
    project = home / "dev/app"
    project.parent.mkdir()
    (home / "example").rename(project)
    cache = home / ".cache/gh"
    cache.mkdir(parents=True)
    (cache / "data").write_bytes(b"q" * 4096)
    scopes = ("", "--root=./dev", "--root=", "--root= --root=./dev", "--root=./dev --root=", "--root= --root=")
    commands = ("scan", "scan --json", "clean artifacts --json", "clean --json", "purge --json",
                "free 1GiB --json", "worktrees --json", "largest --json", "suggest --json",
                "clean leftovers --json", "app-storage --json", "explain dev/app/cache --json",
                "explain dev/app", "explain dev/app/cache/CACHEDIR.TAG", "explain .cache/gh", "explain .cache/gh --json")
    requests = [("scan", dict(category="artifacts")), ("list_findings", dict(category="artifacts")),
                ("explain_path", dict(path="dev/app/cache")), ("explain_path", dict(path="~/.cache/gh")),
                ("free_plan", dict(size="1GiB"))]
    for operation in ("artifacts", "caches", "clean", "purge"):
        requests.extend((tool, dict(operation=operation)) for tool in ("plan", "apply"))
    # No valid authorization is ever sent to either production executable.
    requests.extend([("apply", dict(operation="free", size="1GiB", dry_run=True)),
                     ("apply", dict(operation="artifacts", dry_run=False)),
                     ("apply", dict(operation="artifacts", dry_run=False, approved_by_user=True, plan_digest="0" * 64))])
    frames = FEATURES["tool_frames"](requests)
    for scope in scopes:
        selected = [] if "--root=" in scope.split() else [str(project / "cache")]
        for command in commands:
            raw = compare(binaries, home, f"{command} {scope}", diagnostics=True)
            if command == "clean artifacts --json":
                assert [row["path"] for row in json.loads(raw)["findings"]] == selected, scope
        for mode in ("mcp --structured-only", "mcp --structured-only --allow-apply"):
            output = compare(binaries, home, f"{mode} {scope}", frames)
            replies = [json.loads(line) for line in output.splitlines()]
            assert [r["id"] for r in replies] == list(range(len(requests) + 1))
            for (tool, args), reply in zip(requests, replies[1:], strict=True):
                result = reply["result"]
                assert result["isError"] == (args.get("dry_run") is False), (scope, tool, args, result)
                if tool == "plan" and args["operation"] in ("artifacts", "caches"):
                    plan = result["structuredContent"]
                    paths = selected if args["operation"] == "artifacts" else [str(cache)]
                    assert [row["path"] for row in plan["findings"]] == paths, scope
                    assert plan["eligible_for_mcp_apply"] == ("--allow-apply" in mode)
    print(f"Matched {len(scopes) * len(commands)} CLI and {len(scopes) * 2 * len(requests)} MCP scope cases")


def check_features(binaries):
    # Each binary samples the disk and clock in its own process. The shared
    # fixture validates each sample, including the timestamp and field types.
    # The pinned release check still reports and fails every raw difference.
    samples = {
        "overview": {"$.result.structuredContent.disk.available_bytes"},
        "growth": {"$.result.structuredContent.current.free_bytes", "$.result.structuredContent.current.ts"},
        "disk": {"$.result.structuredContent.available_bytes"},
    }
    cli, tools, dashboard, terminal = FEATURES["compare_features"](binaries)
    mismatches = [record for record in cli if record["differences"]]
    for record in tools:
        fields = record["differences"]
        if not fields:
            continue
        name = record["tool"]
        if (name == "disk" and record["arguments"]["warn_below"] == "bad") or set(fields) - samples.get(name, set()):
            mismatches.append(record)
        else:
            print(f"MCP {name} live sample differences: {fields}")
    fields = dashboard["differences"]
    if fields and set(fields) != {"embedded.volume.available_bytes", "json.volume.available_bytes"}:
        mismatches.append(dashboard)
    elif fields:
        print(f"Dashboard live sample differences: {fields}")
    if mismatches:
        raise SystemExit(f"Rust and Blood feature differences: {mismatches}")
    print(f"Checked {len(cli)} CLI cases, {len(tools)} MCP calls, dashboard and {len(terminal)} terminal flows")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rust", type=Path)
    parser.add_argument("blood", type=Path)
    args = parser.parse_args()
    if sys.platform != "darwin" or not __debug__:
        parser.error("requires macOS and enabled assertions")
    binaries = [path.resolve(strict=True) for path in (args.rust, args.blood)]
    if len({hashlib.sha256(path.read_bytes()).digest() for path in binaries}) != 2:
        parser.error("Rust and Blood must be distinct executables")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-surface-") as folder:
        home = Path(folder)
        COMMON["seed"](home, "history")
        check_cli(binaries, home)
        check_mcp(binaries, home)
        check_metadata(binaries, home)
    print("Rust and Blood CLI help, completions, history and six MCP configurations matched")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-scope-") as folder:
        check_scope(binaries, Path(folder))
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-argv-") as folder:
        arguments = COMMON["compare_arguments"](binaries, Path(folder))
        if arguments["differences"] or not arguments["total"]:
            raise SystemExit(f"Rust and Blood argument differences: {arguments}")
        print(f"Checked {arguments['total']} CLI argument vectors and unchanged fixtures")
    check_features(binaries)
    plans = PLANS["compare_plans"](binaries)
    differences = [case for case in plans["cases"] if case["different"]]
    if not plans["total"] or differences:
        raise SystemExit(f"Rust and Blood plan differences: {differences}")
    print(f"Checked {plans['total']} populated previews, including ordering, exclusions and plan digests")


if __name__ == "__main__":
    main()
