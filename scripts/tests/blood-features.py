"""Compare populated CLI output and every advertised MCP tool using the real Mac executables."""
import argparse
import hashlib
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile


COMMON = runpy.run_path(str(Path(__file__).with_name("blood-parity.py")))
CATEGORIES = COMMON["CATEGORIES"]
CACHE = COMMON["CACHE"]


def calls():
    yield "overview", {}
    yield "scan", {}
    yield "list_findings", {}
    yield "list_findings", dict(query="pnPM", limit=1, min_bytes=1, max_danger=8, rebuild_cost="redownload")
    for category in CATEGORIES:
        yield "scan", dict(category=category)
        yield "list_findings", dict(category=category)
    for name in [*CATEGORIES, "clean", "purge", "free", "invalid"]:
        yield "plan", dict(operation=name)
        yield "apply", dict(operation=name)
    for path in ("~/" + CACHE, "example/a"):
        yield "explain_path", dict(path=path)
    yield "suggest", dict(top=2)
    yield "history", dict(limit=1)
    yield "free_plan", dict(size="1K")
    yield "free_plan", dict(size="bad")
    yield "growth", dict(since_days=1)
    yield "disk", dict(warn_below="1.5G")
    yield "disk", dict(warn_below="bad")
    yield "snapshots", {}
    yield "apply", dict(operation="free", size="1K")
    yield "apply", dict(operation="caches", dry_run=False)


def serve(binary, home, requests):
    frames = [dict(jsonrpc="2.0", id=0, method="tools/list")]
    for index, (name, args) in enumerate(requests, 1):
        frames.append(dict(jsonrpc="2.0", id=index, method="tools/call",
                           params=dict(name=name, arguments=args)))
    data = "".join(json.dumps(frame) + "\n" for frame in frames)
    # Refuse the system snapshot probe in both programs. No --allow-apply.
    profile = '(version 1)(allow default)(deny process-exec (literal "/usr/bin/tmutil"))'
    proc = subprocess.run(["/usr/bin/sandbox-exec", "-p", profile, binary, "mcp", "--structured-only"],
                          env=COMMON["environment"](home), cwd=home, input=data.encode(),
                          capture_output=True, timeout=90, check=True)
    replies = [json.loads(line) for line in proc.stdout.splitlines()]
    assert not proc.stderr and [r["id"] for r in replies] == list(range(len(frames)))
    tools = [t["name"] for t in replies[0]["result"]["tools"]]
    assert len(tools) == 12 and set(tools) == {name for name, _ in requests}
    for (name, args), reply in zip(requests, replies[1:], strict=True):
        result = reply["result"]
        payload = result.get("structuredContent", {})
        assert not payload.get("applied") and not payload.get("eligible_for_mcp_apply")
        if name == "apply" and args.get("dry_run") is False:
            assert result["isError"]
        if name == "snapshots":
            assert "tmutil" in json.dumps(result)
        if name == "plan" and args["operation"] == "caches":
            assert payload["actionable_bytes"] > 0 and len(payload["plan_digest"]) == 64
    return replies


def compare_tools(binaries, home):
    requests = list(calls())
    pristine = COMMON["snapshot"](home)
    replies = []
    for binary in binaries:
        replies.append(serve(binary, home, requests))
        assert COMMON["snapshot"](home) == pristine
    assert replies[0][0] == replies[1][0]
    records = []
    for (name, args), rust, blood in zip(requests, replies[0][1:], replies[1][1:], strict=True):
        fields = sorted(set(COMMON["differing_fields"](rust, blood)))
        records.append(dict(tool=name, arguments=args, differences=fields))
    return records


def compare_cli(binaries, home, command):
    pristine = COMMON["snapshot"](home)
    streams = []
    for binary in binaries:
        streams.append(COMMON["run"](binary, command, home))
        assert COMMON["snapshot"](home) == pristine
    code, out, err = streams[0]
    if "--expect-digest" in command:
        assert code == 2 and json.loads(out)["operation"] == command.split()[-1]
    elif "--yes" in command or "--yolo" in command:
        assert code == 0 and json.loads(out)["applied"] is False
    elif command in ("clean caches --all", "analyze ./example --top 2"):
        assert code == 2 and not out and b"tip: to pass" in err
    elif command in ("free --json", "uninstall --json", "explain --json --root ./example", "completions --json"):
        assert code == 2 and "--json" in json.loads(out)["errors"][0]
    elif command.startswith("uninstall ~/"):
        assert code == 1 and json.loads(out)["errors"][0].startswith("~/")
    elif command.startswith("scan"):
        assert code == 0 and b"Categories" in out and b"devtrim clean caches" in out
        assert (b"Review first:" in out) == ("--shred" not in command)
        assert (b"more (" in out) == ("--all" not in command)
    elif command.startswith("trash-empty") and (home / ".Trash").exists():
        assert code == 0 and b"--confirm=0" in out
    elif command.startswith("explain"):
        assert code == 0 and json.loads(out)["path"] == str(home / "~" / CACHE)
    else:
        assert code == 1 and not out and err.startswith(b"error:")
    different = [key for key, a, b in zip(("exit", "stdout", "stderr"), *streams) if a != b]
    return dict(command=command, differences=different)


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
    with tempfile.TemporaryDirectory(dir="/private/tmp") as folder:
        home = Path(folder)
        COMMON["seed"](home, "caches")
        tools = compare_tools(binaries, home)
        for name in (".cache/gh", ".cargo/registry/cache", ".cargo/registry/src", ".cache/node/corepack",
                     ".bun/install/cache", "Library/Caches/Yarn", "Library/Caches/pip",
                     "Library/Caches/CocoaPods", "Library/Caches/mise", ".ollama/models"):
            target = home / name
            target.mkdir(parents=True)
            (target / "data").write_bytes(b"x" * 8192)
        cli = [compare_cli(binaries, home, cmd) for cmd in (
            "scan", "scan --all", "scan --shred", "scan --root ./example", "explain ~/" + CACHE + " --json",
            "scan --root ./missing", "scan --root ./example/folder/..", "clean caches --all",
            "analyze ./example --top 2", "free --json", "explain --json --root ./example",
            "uninstall --json", "completions --json", "uninstall ~/Example.app --json",
            "purge --yolo --json", "--json --yes clean caches", "clean caches -y --yolo --json",
            "--json --yolo free 1K", "optimize --yes --json",
            "trash-empty", "trash-empty --only-devtrim", "uninstall DevtrimMissing",
            "--json --expect-digest invalid scan", "--json --expect-digest invalid clean caches")]
        (home / ".Trash").mkdir(mode=0o700)
        (home / ".Trash/file").write_bytes(b"x" * 8192)
        for cmd in ("trash-empty", "trash-empty --yes --json", "trash-empty --only-devtrim --yes --json"):
            cli.append(compare_cli(binaries, home, cmd))
    results = cli + tools
    matched = sum(not r["differences"] for r in results)
    print(json.dumps(dict(sha256=hashes, cli=cli, mcp=tools, matched=matched, total=len(results))))
    return int(matched != len(results))


if __name__ == "__main__":
    sys.exit(main())
