"""macOS positive controls using only a disposable, inode-bound fixture home."""

import json
import os
import re
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile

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

    # Scope the two substitutions to the public Trash move in this copy.
    # Keep the reviewed authority, post-move verification and every other
    # entry point, including the permanent-removal account checks, intact.
    sink = work / "blood/trash_move.c"
    source = sink.read_text()
    first = source.index("int32_t devtrim_trash_move(")
    end = source.index("\n}", first) + 2
    move = source[first:end]
    assert move.count("devtrim_account_home(home)") == move.count("TO_TRASH, foundation_move") == 1
    move = move.replace("devtrim_account_home(home)", "fixture_home(home)")
    move = move.replace("TO_TRASH, foundation_move", "TO_TRASH, fixture_rename")
    st = home.stat()
    fixture = (f"#define FIXTURE_HOME {json.dumps(str(home))}\n"
               f"#define FIXTURE_DEVICE {st.st_dev}ULL\n"
               f"#define FIXTURE_INODE {st.st_ino}ULL\n"
               + Path(__file__).with_name("blood-fixture.c").read_text())
    sink.write_text(source[:first] + fixture + "\n" + move + source[end:])
    cli = home / "devtrim"
    subprocess.run(["blood", "build", "devtrim_cli.main", "--dev", "--frozen", "-o", cli],
                   cwd=work, timeout=300, check=True)

    # Only the throwaway Desktop binary may pair under the sticky /private/tmp
    # parent. It must reject the login home. The already-built CLI still
    # limits its only fixture move to the exact device and inode above.
    assert home.parent == Path("/private/tmp") and home.name.startswith("devtrim-fixture-")
    def substitute(name, before, after):
        path = work / name
        text = path.read_text()
        assert text.count(before) == 1, (name, before)
        path.write_text(text.replace(before, after))

    substitute("blood-desktop/main.blood", "pub fn main()", "pub fn live_main()")
    substitute("blood-desktop/approval.blood", "devtrim.Volume.account_home(base) != 1",
               f'home != "{home}" || devtrim.Volume.account_home(base) == 1')
    substitute("blood/desktop.blood",
               'config_permission_error(dir.borrow(), st, "directory", parent, false)?.is_some() { return .None }\n        let child',
               'config_permission_error(dir.borrow(), st, "directory", parent, '
               f'parent == "{home}" && part == "{home.name}")?.is_some() {{ return .None }}\n        let child')
    shutil.copyfile(ROOT / "scripts/tests/blood-fixture.blood", work / "blood-desktop/fixture.blood")
    subprocess.run(["blood", "build", "devtrim_desktop.main", "--dev", "--frozen",
                    "-o", home / "devtrim-desktop"], cwd=work, timeout=300, check=True)
    return cli


def exercise(cli, home):
    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    (home / "bin").mkdir()
    env = dict(HOME=str(home), PATH=str(home / "bin"), LANG="en_US.UTF-8", TMPDIR=str(home))
    journal = home / ".local/state/devtrim/journal.jsonl"
    data = os.urandom(8192)
    completed = set()

    def run(*args, request=b"", expected=0):
        result = subprocess.run([cli, *args], cwd=home, env=env, capture_output=True,
                                input=request, timeout=45)
        assert result.returncode == expected, (args, result.stdout[:600], result.stderr[:300])
        assert result.stdout.count(b"\n") == 1, result.stdout[:600]
        return json.loads(result.stdout)

    def prepare(relative):
        target = home / relative
        target.mkdir(parents=True)
        (target / "payload").write_bytes(data)
        return target, target.stat().st_ino

    def check(target, inode):
        moved = trash / target.name
        assert not target.exists() and moved.stat().st_ino == inode
        assert (moved / "payload" if moved.is_dir() else moved).read_bytes() == data
        rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
        assert len(rows) == 2 * (len(completed) + 1)
        start, finish = rows[-2:]
        assert start["phase"] == "attempt" and finish["phase"] == "result" and finish["status"] == "ok"
        assert start["id"] == finish["id"] and start["id"] not in completed
        assert start["identity"]["ino"] == inode and start["target"] == str(target)
        assert start["action"] == "trash" and "trash_entry_changed" in finish
        completed.add(start["id"])

    def apply(relative, *args):
        target, inode = prepare(relative)
        plan = run(*args, "--json")
        assert [f["path"] for f in plan["findings"]] == [str(target)], plan
        out = run(*args, "--apply", "--expect-digest", plan["plan_digest"], "-y", "--json")
        assert out["summary"]["items_touched"] == 1 and not out["errors"], out
        check(target, inode)

    desktop = home / "devtrim-desktop"
    target, inode = prepare("Library/Caches/Yarn")
    (home / "example").mkdir()
    original = home / "original-cli"
    cli.rename(original)
    cli.symlink_to(original)
    refused = subprocess.run([desktop], cwd=home, env=env, capture_output=True, timeout=45)
    assert refused.returncode == 4 and not journal.exists(), refused
    cli.unlink()
    original.rename(cli)
    for scope in ({}, {"TEST_ALL": "1"}):
        refused = subprocess.run([desktop], cwd=home, env=dict(env, TEST_DRIFT="1", **scope),
                                 capture_output=True, timeout=45)
        assert refused.returncode == 1 and b"drifted" in refused.stderr, refused
        assert target.stat().st_ino == inode and not journal.exists()
    subprocess.run([desktop], cwd=home, env=env, timeout=45, check=True)
    check(target, inode)
    (home / "example").rename(home / "retired-root")
    apply("Library/Caches/pnpm/v10/metadata", "free", "1")

    def mcp(name, *, failed=False, **arguments):
        frame = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=name, arguments=arguments))
        reply = run("mcp", "--allow-apply", "--structured-only", request=json.dumps(frame).encode() + b"\n")
        assert reply["result"]["isError"] == failed, reply
        return reply["result"]["structuredContent"]

    target, inode = prepare(".cache/gh")
    plan = mcp("plan", operation="caches")
    assert plan["eligible_for_mcp_apply"], plan
    out = mcp("apply", operation="caches", plan_digest=plan["plan_digest"], approved_by_user=True, dry_run=False)
    assert out["applied"] and out["summary"]["items_touched"] == 1 and not out["errors"], out
    check(target, inode)

    installer = home / "Downloads/old.dmg"
    installer.parent.mkdir()
    installer.write_bytes(data)
    os.utime(installer, (1577836800, 1577836800))
    inode = installer.stat().st_ino
    plan = run("clean", "installers", "--json")
    out = run("clean", "installers", "--apply", "-y", "--expect-digest", plan["plan_digest"], "--json")
    assert out["summary"]["items_touched"] == 1 and not out["errors"], out
    check(installer, inode)
    apply(".claude/cache", "clean", "agents")
    apply("Library/Developer/Xcode/iOS DeviceSupport/Device 19", "clean", "xcode")

    target, inode = prepare("Library/Caches/pip")
    session = Session(cli, home, arguments=["tui"])
    session.environment = dict(env, TERM="xterm-256color")
    with session as s:
        s.wait_for_screen("Caches")
        s.send(b"2")
        s.wait_for_screen("Selected 1/1")
        s.send(b"a")
        s.wait_for_screen("Review selection", "SHA-256", str(target), "Type ")
        screen = screen_text(render_screen(s.output, s.rows, s.columns))
        challenge = re.search(r"Type ([0-9a-f]{8}) ", screen)[1]
        for index, digit in enumerate(challenge):
            s.send(digit.encode())
            s.wait_for_screen("Input: " + challenge[:index + 1])
        s.send(b"\r")
        s.wait_for_screen("1 item(s) moved to Trash.")
        s.quit()
    check(target, inode)

    # Reuse the dated standalone checkout from the Rust comparison.
    common = runpy.run_path(str(ROOT / "scripts/tests/blood-parity.py"))
    common["seed"](home, "tagged")
    repo = home / "example"
    (repo / "cache").rename(home / "tagged-cache")
    (repo / "package.json").write_text("{}")
    (repo / "package-lock.json").write_text("{}")
    (repo / "Cargo.toml").write_text("[workspace]\n")
    apply("example/node_modules", "clean", "node-modules", "--root", str(repo))
    apply("example/target", "purge", "--root", str(repo))

    def attempt():
        digest = run("clean", "caches", "--json")["plan_digest"]
        return run("clean", "caches", "--apply", "--expect-digest", digest, "-y", "--json", expected=1)

    target, inode = prepare("Library/Caches/mise")
    unknown = attempt()
    assert not target.exists() and (trash / target.name).stat().st_ino == inode
    assert unknown["results"][0]["status"] == "unknown" and unknown["summary"]["items_touched"] == 0
    pending = journal.read_bytes()
    assert len(pending.splitlines()) == 2 * len(completed) + 1
    last = json.loads(pending.splitlines()[-1])
    assert last["phase"] == "attempt" and last["target"] == str(target) and last["id"] not in completed
    target, inode = prepare("Library/Caches/typescript")
    refused = attempt()
    assert "previous apply outcome unknown" in refused["errors"][0], refused
    assert refused["results"][0]["status"] == "not_attempted"
    assert target.stat().st_ino == inode and journal.read_bytes() == pending
    digest = mcp("plan", operation="caches")["plan_digest"]
    for _ in range(2):
        blocked = mcp("apply", failed=True, operation="caches", plan_digest=digest,
                      approved_by_user=True, dry_run=False)
        assert not blocked["applied"] and blocked["results"][0]["status"] == "not_attempted"
        assert "previous apply outcome unknown" in blocked["errors"][0]
        assert target.stat().st_ino == inode and journal.read_bytes() == pending


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise SystemExit("Requires macOS and enabled assertions")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-fixture-") as directory, \
            tempfile.TemporaryDirectory(prefix="devtrim-build-") as workspace:
        home = Path(directory)
        exercise(build(home, Path(workspace)), home)
    print("Blood guarded CLI, MCP, TUI, paired Desktop and lost receipt controls passed")
