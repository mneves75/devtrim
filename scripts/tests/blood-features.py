"""Compare populated CLI output and every advertised MCP tool using the real Mac executables."""
import argparse
import hashlib
import json
import os
import plistlib
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import time

from tui import Session, render_screen, screen_text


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


def tool_frames(requests):
    frames = [dict(jsonrpc="2.0", id=0, method="tools/list")]
    for index, (name, args) in enumerate(requests, 1):
        frames.append(dict(jsonrpc="2.0", id=index, method="tools/call",
                           params=dict(name=name, arguments=args)))
    return b"".join(json.dumps(frame).encode() + b"\n" for frame in frames)


def check_space(sample, available="available_bytes", total="total_bytes"):
    assert type(sample[available]) is int and type(sample[total]) is int
    assert sample[total] > 0 and 0 <= sample[available] <= sample[total]


def serve(binary, home, requests):
    # Refuse the system snapshot probe in both programs. No --allow-apply.
    profile = '(version 1)(allow default)(deny process-exec (literal "/usr/bin/tmutil"))'
    started = int(time.time())
    proc = subprocess.run(["/usr/bin/sandbox-exec", "-p", profile, binary, "mcp", "--structured-only"],
                          env=COMMON["environment"](home), cwd=home, input=tool_frames(requests),
                          capture_output=True, timeout=90, check=True)
    replies = [json.loads(line) for line in proc.stdout.splitlines()]
    assert not proc.stderr and [r["id"] for r in replies] == list(range(len(requests) + 1))
    tools = [t["name"] for t in replies[0]["result"]["tools"]]
    assert len(tools) == 12 and set(tools) == {name for name, _ in requests}
    for (name, args), reply in zip(requests, replies[1:], strict=True):
        result = reply["result"]
        payload = result.get("structuredContent", {})
        assert not payload.get("applied") and not payload.get("eligible_for_mcp_apply")
        if name == "apply" and args.get("dry_run") is False:
            assert result["isError"]
        if name == "overview":
            check_space(payload["disk"])
        if name == "growth":
            sample = payload["current"]
            check_space(sample, available="free_bytes")
            assert type(sample["ts"]) is int and started <= sample["ts"] <= int(time.time())
        if name == "disk" and args["warn_below"] != "bad":
            check_space(payload)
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


def compare_options(binaries, home):
    COMMON["seed"](home, "caches")
    pristine = COMMON["snapshot"](home)
    commands = ["help", "-h", "scan -h", *("help " + name for name in COMMON["COMMANDS"]),
                "clean", "clean all", "clean all --json", "clean caches", "clean agents", "purge", "free 1",
                "optimize", "optimize --task fonts --task quicklook", "worktrees --root example",
                "app-storage --root example", "app-storage --root example --json", "analyze --json ./example",
                "history --limit 1", "history --limit 1 --json", "suggest --top 1", "suggest --top 1 --json",
                "largest --top 1", "largest --top 1 --json", "explain example/a", "explain example/a --json"]
    for command in commands:
        streams = []
        for binary in binaries:
            code, out, err = COMMON["run"](binary, command, home)
            assert code == 0 and out and COMMON["snapshot"](home) == pristine
            if "--json" in command:
                assert not json.loads(out).get("applied", False)
            if command in ("clean", "clean all", "clean caches", "free 1"):
                assert b"pnpm" in out and b"dry-run" in out
            streams.append((out, err))
        yield dict(command=command, differences=[k for k, x, y in zip(("stdout", "stderr"), *streams) if x != y])


def compare_partial(binaries, home):
    COMMON["seed"](home, "caches")
    root = "above'!\\\n4\u202e"
    (home / root).mkdir()
    before = COMMON["snapshot"](home)
    replies = []
    for binary in binaries:
        proc = subprocess.run([binary, "scan", "--root", root], env=COMMON["environment"](home),
                              cwd=home, input=b"", capture_output=True, timeout=45, check=True)
        assert COMMON["snapshot"](home) == before
        assert br"\047\041\\\0124\342\200\256" in proc.stdout and b"\xe2\x80\xae" not in proc.stdout
        replies.append((proc.stdout, proc.stderr))
    yield dict(command="scan --root", fixture="control characters",
               differences=[k for k, x, y in zip(("stdout", "stderr"), *replies) if x != y])
    closed = home / "example/folder"
    trash = home / ".Trash/closed"
    trash.mkdir(mode=0o700, parents=True)
    trash.parent.chmod(0o700)
    closed.chmod(0)
    trash.chmod(0)
    try:
        for command in ("scan --root example", "scan --root example --json", "clean artifacts --root example --json",
                        "trash-empty", "trash-empty --json", "trash-empty"):
            before = COMMON["snapshot"](home)
            streams = []
            for binary in binaries:
                code, out, err = COMMON["run"](binary, command, home)
                assert code == 1 and b"Permission denied" in out and COMMON["snapshot"](home) == before
                if "--json" in command:
                    doc = json.loads(out)
                    assert doc["errors"] and not doc["applied"] and "plan_digest" not in doc
                if command == "scan --root example":
                    assert b"and 3 error(s)" in out and b"Review first:" not in out
                if command == "trash-empty" and not (trash.parent / "available").exists():
                    assert b"nothing offered" in out
                streams.append((out, err))
            yield dict(command=command, fixture="partial" if (trash.parent / "available").exists() else "denied",
                       differences=[k for k, x, y in zip(("stdout", "stderr"), *streams) if x != y])
            if command == "trash-empty --json":
                (trash.parent / "available").write_bytes(b"a" * 4096)
    finally:
        closed.chmod(0o700)
        trash.chmod(0o700)


def compare_app(binaries, home):
    app = home / "Applications/DevtrimFixture.app"
    identifier = "org.example.DevtrimFixture"
    (app / "Contents").mkdir(parents=True)
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps(dict(CFBundleIdentifier=identifier)))
    for name in (identifier, identifier + "Extra"):
        path = home / "Library/Caches" / name
        path.mkdir(parents=True)
        (path / "payload").write_bytes(b"x" * 4096)
    original = COMMON["snapshot"](home)
    # Rust needs system plutil and ps. Only this report uses the system PATH.
    env = dict(COMMON["environment"](home), PATH="/usr/bin:/bin")
    for command in ("uninstall DevtrimFixture --json", "uninstall DevtrimFixture"):
        streams = []
        for binary in binaries:
            result = subprocess.run([binary, *command.split()], env=env, cwd=home, input=b"",
                                    capture_output=True, timeout=45, check=True)
            assert COMMON["snapshot"](home) == original and not result.stderr
            if "--json" in command:
                rows = json.loads(result.stdout)["findings"]
                assert [r["path"] for r in rows] == [str(app), str(home / "Library/Caches" / identifier)]
                assert all(r["action"]["type"] == "info" for r in rows)
            streams.append(result.stdout)
        yield dict(command=command, differences=[] if streams[0] == streams[1] else ["stdout"])


def compare_dashboard(binaries, folder):
    home = folder / "profile"
    home.mkdir(mode=0o700)
    COMMON["seed"](home, "caches")
    deep = home / "example/1/2/3/4/5/6/7"
    deep.mkdir(parents=True)
    (deep / "data").write_bytes(b"d" * 8192)
    os.link(home / "example/a", home / "example/z")
    (home / "alias").symlink_to("example")
    (home / "<img> & __CSS__").write_bytes(b"x" * 512)
    original = COMMON["snapshot"](home)
    documents, embedded, styles, scripts = [], [], [], []
    for i, binary in enumerate(binaries):
        path = folder / "report.html"
        code, out, err = COMMON["run"](binary, f"dashboard --no-open --json --output {path}", home)
        assert code == 0 and not err and path.stat().st_mode & 0o777 == 0o600
        assert COMMON["snapshot"](home) == original
        doc = json.loads(out)
        assert doc["coverage"]["summarized_entries"] >= 2
        assert doc["recommendations"]["categories"][0]["preview_command"] == "devtrim clean caches"
        assert not doc["errors"] and doc["inventory"]["bytes"] > 0
        page = path.read_text()
        path.rename(folder / f"saved-{i}.html")
        assert "<img>" not in page and page.count("<script") == 2
        documents.append(doc)
        embedded.append(json.loads(page.split('type="application/json">')[1].split("</script>")[0]))
        check_space(doc["volume"], total="capacity_bytes")
        assert embedded[-1]["volume"] == doc["volume"]
        styles.append(page.split("<style>")[1].split("</style>")[0])
        scripts.append(page.split("<script>")[1].split("</script>")[0])
    differences = []
    for key, pair in (("json", documents), ("embedded", embedded), ("css", styles), ("js", scripts)):
        differences.extend(COMMON["differing_fields"](*pair, prefix=key))
    return dict(command="dashboard", differences=sorted(set(differences)))


def compare_terminal(binaries, home, locale):
    payload = home / "Library/Caches/pip/payload"
    payload.parent.mkdir(parents=True)
    payload.write_bytes(b"x" * 8192)
    for binary in binaries:
        session = Session(binary, home, rows=28, columns=100, arguments=["tui"])
        session.environment.pop("XDG_CACHE_HOME")
        session.environment.update(DEVTRIM_LANG=locale, LANG=locale.replace("-", "_") + ".UTF-8")
        original = COMMON["snapshot"](home)
        with session as s:
            s.wait_for_screen("Caches")
            s.send(b"2")
            s.wait_for_screen("pip")
            s.send(b"s")
            s.wait_for_screen("PERMANENTE" if locale == "pt-BR" else "PERMANENT", "1/1", "pip")
            screen = screen_text(render_screen(s.output, s.rows, s.columns))
            assert ("danger-9" in screen or "risco-9" in screen) and "1/1" in screen
            s.send(b"s")
            s.wait_for_screen("1/1", "pip", "risco-3" if locale == "pt-BR" and binary == binaries[1] else "danger-3")
            assert "PERMANENT" not in screen_text(render_screen(s.output, s.rows, s.columns))
            s.quit()
        assert COMMON["snapshot"](home) == original
    return dict(flow="cache selection, permanent risk preview, restore Trash, quit", locale=locale)


def compare_features(binaries):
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
    with tempfile.TemporaryDirectory(dir="/private/tmp") as folder:
        cli.extend(compare_options(binaries, Path(folder)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as folder:
        cli.extend(compare_partial(binaries, Path(folder)))
    with tempfile.TemporaryDirectory(dir="/private/tmp") as folder:
        cli.extend(compare_app(binaries, Path(folder)))
        dashboard = compare_dashboard(binaries, Path(folder))
    terminal = []
    for locale in ("en-US", "pt-BR"):
        with tempfile.TemporaryDirectory(dir="/private/tmp") as folder:
            terminal.append(compare_terminal(binaries, Path(folder), locale))
    return cli, tools, dashboard, terminal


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
    cli, tools, dashboard, terminal = compare_features(binaries)
    # PTY assertions cover the interaction, not byte equality of terminal frames.
    results = cli + tools + [dashboard]
    matched = sum(not r["differences"] for r in results)
    print(json.dumps(dict(sha256=hashes, cli=cli, mcp=tools, dashboard=dashboard,
                          terminal=terminal, matched=matched, total=len(results))))
    return int(matched != len(results))


if __name__ == "__main__":
    sys.exit(main())
