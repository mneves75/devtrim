"""macOS positive control for the guarded CLI, MCP, TUI and Desktop paths."""

import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys
import tempfile
import time

from tui import Session, render_screen, screen_text


ROOT = Path(__file__).resolve().parents[2]


def build(home, work):
    for name in ("workspace.blood", "package.lock"):
        shutil.copyfile(ROOT / name, work / name)
    for name in ("blood", "blood-cli", "blood-desktop"):
        dest = work / name
        dest.mkdir()
        for source in (ROOT / name).iterdir():
            if source.suffix in (".blood", ".c", ".h"):
                shutil.copyfile(source, dest / source.name)
    # Replace only the system dispatch in this private build. Leave the
    # production account check and NSFileManager implementation untouched.
    sink = work / "blood/trash_move.c"
    prefix, boundary, _ = sink.read_text().partition("int32_t devtrim_trash_move(")
    assert boundary and "static int move_in_home(" in prefix
    sink.write_text(prefix + "#define FIXTURE_HOME " + json.dumps(str(home)) + "\n"
                    + (ROOT / "scripts/tests/blood-fixture.c").read_text())
    for name in ("devtrim", "devtrim-desktop"):
        if name == "devtrim-desktop":
            shutil.copyfile(ROOT / "scripts/tests/blood-fixture.blood", work / "blood-cli/main.blood")
        subprocess.run(["blood", "build", "devtrim_cli.main", "--dev", "--frozen", "-o", home / name],
                       cwd=work, timeout=300, check=True)


def exercise(home):
    cli = home / "devtrim"
    desktop = home / "devtrim-desktop"
    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    (home / "bin").mkdir()
    env = dict(HOME=str(home), PATH=str(home / "bin"), LANG="en_US.UTF-8")
    journal = home / ".local/state/devtrim/journal.jsonl"
    data = os.urandom(8192)

    def run(*args, request=None, expected=0):
        result = subprocess.run([cli, *args], cwd=home, env=env, capture_output=True,
                                input=request or b"", timeout=45)
        assert result.returncode == expected, (args, result.stdout[:600], result.stderr[:300])
        return json.loads(result.stdout)

    def prepare(relative):
        target = home / relative
        payload = target if target.suffix == ".dmg" else target / "payload"
        payload.parent.mkdir(parents=True, exist_ok=True)
        payload.write_bytes(data)
        past = time.time() - 60 * 86400
        os.utime(payload, (past, past))
        return target, target.stat().st_ino

    def check(target, inode, pairs):
        moved = trash / target.name
        assert not target.exists() and moved.stat().st_ino == inode
        assert (moved / "payload" if moved.is_dir() else moved).read_bytes() == data
        rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
        assert len(rows) == 2 * pairs
        start, finish = rows[-2:]
        assert start["phase"] == "attempt" and finish["phase"] == "result" and finish["status"] == "ok"
        assert start["id"] == finish["id"] and start["identity"]["ino"] == inode
        assert "trash_entry_changed" in finish

    for i, (path, args) in enumerate([
        ("Downloads/old.dmg", ["clean", "installers"]),
        ("Library/Caches/pnpm/v10/metadata", ["free", "1B"]),
        (".claude/cache", ["clean", "agents"]),
        ("Library/Developer/Xcode/iOS DeviceSupport/Device 19", ["clean", "xcode"]),
    ], 1):
        target, inode = prepare(path)
        plan = run(*args, "--json")
        assert [f["path"] for f in plan["findings"]] == [str(target)]
        out = run(*args, "--apply", "--expect-digest", plan["plan_digest"], "-y", "--json")
        assert out["summary"]["items_touched"] == 1 and not out["errors"]
        check(target, inode, i)

    def mcp(name, **arguments):
        request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=name, arguments=arguments))
        reply = run("mcp", "--allow-apply", "--structured-only", request=json.dumps(request).encode() + b"\n")
        assert not reply["result"]["isError"], reply
        return reply["result"]["structuredContent"]

    builder, _ = prepare(".codex/cache")
    link = builder / "alias"
    link.symlink_to("payload")
    plan = mcp("plan", operation="agents")
    assert not plan["eligible_for_mcp_apply"], plan
    link.unlink()
    assert mcp("plan", operation="agents")["eligible_for_mcp_apply"]
    earlier = run("clean", "--json")["plan_digest"]
    log = journal.read_bytes()
    gradle = home / ".gradle/wrapper/dists"
    gradle.mkdir(parents=True)
    assert not mcp("free_plan", size="1B")["eligible_for_mcp_apply"]
    refused = subprocess.run([desktop], cwd=home, env=dict(env, TEST_ALL_DIGEST=earlier),
                             capture_output=True, timeout=30)
    assert refused.returncode == 1 and b"paired CLI refused" in refused.stderr, refused
    assert journal.read_bytes() == log and (builder / "payload").read_bytes() == data
    gradle.rename(home / "inactive-dists")
    assert mcp("free_plan", size="1B")["eligible_for_mcp_apply"]
    builder.rename(home / "retired")

    target, inode = prepare(".cache/gh")
    digest = mcp("plan", operation="caches")["plan_digest"]
    assert mcp("apply", operation="caches", plan_digest=digest, approved_by_user=True, dry_run=False)["applied"]
    check(target, inode, 5)

    target, inode = prepare("Library/Caches/pip")
    session = Session(cli, home, arguments=["tui"])
    session.environment.pop("XDG_CACHE_HOME")
    session.environment.pop("XDG_STATE_HOME")
    with session as s:
        s.wait_for_screen("Caches")
        s.send(b"2")
        s.wait_for_screen("Selected 1/1")
        s.send(b"a")
        s.wait_for_screen("Move to Trash?", "Type ")
        screen = screen_text(render_screen(s.output, s.rows, s.columns))
        code = re.search(r"Type ([0-9a-f]{8}) then Enter", screen)[1]
        for i, char in enumerate(code):
            s.send(char.encode())
            s.wait_for_screen("Input: " + code[:i + 1])
        s.send(b"\r")
        s.wait_for_screen("Moved to Trash")
        s.quit()
    check(target, inode, 6)

    target, inode = prepare("Library/Caches/Yarn")
    old = home / "original-cli"
    cli.rename(old)
    cli.symlink_to(old)
    refused = subprocess.run([desktop], cwd=home, env=env, capture_output=True, timeout=30)
    assert refused.returncode == 1 and b"Cannot verify the paired" in refused.stderr, refused
    assert target.stat().st_ino == inode
    cli.unlink()
    old.rename(cli)
    refused = subprocess.run([desktop], cwd=home, env=dict(env, TEST_DRIFT="1"), capture_output=True, timeout=30)
    assert refused.returncode == 1 and b"paired CLI refused" in refused.stderr, refused
    assert target.stat().st_ino == inode
    subprocess.run([desktop], cwd=home, env=env, timeout=45, check=True)
    check(target, inode, 7)

    # Reuse the dated, standalone Git checkout from the Rust comparison.
    common = runpy.run_path(str(ROOT / "scripts/tests/blood-parity.py"))
    common["seed"](home, "tagged")
    repo = home / "example"
    (repo / "cache").rename(home / "tagged-cache")
    (repo / "package.json").write_text("{}")
    (repo / "package-lock.json").write_text("{}")
    (repo / "Cargo.toml").write_text("[workspace]\n")
    for count, (name, args) in enumerate([
        ("node_modules", ["clean", "node-modules"]),
        ("target", ["purge"]),
    ], start=8):
        target, inode = prepare("example/" + name)
        args += ["--root", str(repo)]
        plan = run(*args, "--json")
        assert [f["path"] for f in plan["findings"]] == [str(target)], plan
        out = run(*args, "--apply", "--expect-digest", plan["plan_digest"], "-y", "--json")
        assert out["summary"]["items_touched"] == 1 and not out["errors"]
        check(target, inode, count)

    def attempt():
        digest = run("clean", "caches", "--json")["plan_digest"]
        return run("clean", "caches", "--apply", "--expect-digest", digest, "-y", "--json", expected=1)

    target, inode = prepare("Library/Caches/mise")
    unknown = attempt()
    assert not target.exists() and (trash / target.name).stat().st_ino == inode
    assert unknown["results"][0]["status"] == "unknown" and unknown["summary"]["items_touched"] == 0
    pending = journal.read_bytes()
    assert len(pending.splitlines()) == 19 and json.loads(pending.splitlines()[-1])["phase"] == "attempt"
    target, inode = prepare("Library/Caches/typescript")
    refused = attempt()
    assert "previous apply outcome unknown" in refused["errors"][0], refused
    assert target.stat().st_ino == inode and journal.read_bytes() == pending


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise SystemExit("Requires macOS and enabled assertions")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-fixture-") as directory, \
            tempfile.TemporaryDirectory(prefix="devtrim-build-") as workspace:
        home = Path(directory)
        build(home, Path(workspace))
        exercise(home)
    print("Blood guarded CLI, MCP, TUI and paired Desktop fixture moves passed")
