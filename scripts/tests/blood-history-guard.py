"""macOS CLI and MCP history controls with only synthetic data and a fixture Trash."""

import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import time


GUARDED = runpy.run_path(str(Path(__file__).with_name("blood-guarded.py")))
snapshot = runpy.run_path(str(Path(__file__).with_name("blood-parity.py")))["snapshot"]


def exercise(cli, home):
    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    journal = home / ".local/state/devtrim/journal.jsonl"
    config = home / ".config/devtrim.toml"
    config.parent.mkdir(mode=0o700)
    (home / "bin").mkdir()
    env = dict(HOME=str(home), PATH=str(home / "bin"), TMPDIR=str(home), LANG="C")
    now = int(time.time())
    moved = {}

    def seed(relative, age=90):
        path = home / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(os.urandom(4096))
        stamp = now - age * 86400
        os.utime(path, (stamp, stamp))
        return path

    def run(*args, request=b"", code=0, write=False):
        before = None if write else snapshot(home)
        result = subprocess.run([cli, *args], cwd=home, env=env, input=request,
                                capture_output=True, timeout=45)
        if not write:
            assert snapshot(home) == before, (args, "read or refusal changed fixture")
        assert result.returncode == code and result.stdout.count(b"\n") == 1, result
        return json.loads(result.stdout)

    def mcp(tool, *, write=False, refused=False, **fields):
        frame = dict(jsonrpc="2.0", id=1, method="tools/call",
                     params=dict(name=tool, arguments=dict(operation="agents", **fields)))
        reply = run("mcp", "--allow-apply", "--structured-only", write=write,
                    request=json.dumps(frame).encode() + b"\n")["result"]
        assert reply["isError"] is refused, reply
        if refused:
            return reply["content"][0]["text"]
        return reply["structuredContent"]

    def review(targets):
        plan = run("clean", "agents", "--json")
        assert not plan["applied"] and not plan["errors"], plan
        assert [row["path"] for row in plan["findings"]] == list(map(str, targets)), plan
        assert all(row["action"]["type"] == "trash" and row["rebuild_cost"] == "irreplaceable"
                   for row in plan["findings"]), plan
        return plan["plan_digest"]

    def apply(digest, *, refused=False):
        out = run("clean", "agents", "--apply", "-y", "--expect-digest", digest, "--json",
                  code=1 if refused else 0, write=not refused)
        if refused:
            assert not out["applied"] and out["errors"], out
        return out

    def remember(targets):
        for path in targets:
            data = path / "rollout.jsonl" if path.is_dir() else path
            moved[path] = (path.stat().st_ino, data.stat().st_ino, data.read_bytes())

    def check(out, targets):
        assert out["applied"] and not out["errors"] and out["summary"]["items_touched"] == len(targets), out
        assert [(r["path"], r["status"]) for r in out["results"]] == [(str(p), "ok") for p in targets]
        assert {p.name for p in trash.iterdir()} == {p.name for p in moved}
        rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
        assert len(rows) == 2 * len(moved)
        assert len({row["id"] for row in rows}) == len(moved)
        for i, (path, identity) in enumerate(moved.items()):
            dest = trash / path.name
            data = dest / "rollout.jsonl" if dest.is_dir() else dest
            assert not os.path.lexists(path) and not dest.is_symlink()
            assert (dest.stat().st_ino, data.stat().st_ino, data.read_bytes()) == identity
            start, finish = rows[2 * i:2 * i + 2]
            assert start["phase"] == "attempt" and finish["phase"] == "result"
            assert start["id"] == finish["id"] and start["target"] == str(path)
            assert start["action"] == "trash" and start["identity"]["ino"] == identity[0]
            assert finish["status"] == "ok" and "trash_entry_changed" in finish
        assert [snapshot(p) for p in controls] == retained

    shell = seed(".claude/shell-snapshots/old.sh")
    archive = seed(".codex/archived_sessions/old.jsonl")
    transcript = seed(".codex/sessions/2025/01/11/rollout.jsonl")
    day = transcript.parent
    mixed = seed(".codex/sessions/2025/01/10/old.jsonl").parent
    seed(mixed / "recent.jsonl", age=1)
    recent = seed(".codex/archived_sessions/recent.jsonl", age=1)
    middle = seed(".claude/shell-snapshots/middle.sh", age=45)
    controls = [seed("unrelated/keep.jsonl"), mixed, recent, middle]
    retained = [snapshot(p) for p in controls]
    # Default retention includes the 45-day file. A fresh transcript keeps
    # its whole day even when the other files in that day are much older.
    review([middle, shell, day, archive])
    config.write_text("retain_days = 60\n")
    targets = [shell, day, archive]
    digest = review(targets)
    stamp = transcript.stat().st_mtime_ns
    os.utime(transcript, None)
    review([shell, archive])
    assert "drifted" in apply(digest, refused=True)["errors"][0]
    os.utime(transcript, ns=(stamp, stamp))

    digest = review(targets)
    config.write_text('retain_days = 60\nprotect = ["~/.codex/sessions/2025/01/11/rollout.jsonl"]\n')
    apply(digest, refused=True)
    config.write_text("retain_days = 60\n")
    digest = review(targets)
    link = day / "linked.jsonl"
    link.symlink_to(controls[0])
    review([shell, archive])
    apply(digest, refused=True)
    link.unlink()
    digest = review(targets)
    alias = home / "alias.jsonl"
    os.link(archive, alias)
    review([shell, day])
    apply(digest, refused=True)
    alias.unlink()
    assert not journal.exists() and not any(trash.iterdir())
    digest = review(targets)
    remember(targets)
    check(apply(digest), targets)

    day = seed(".codex/sessions/2025/01/12/rollout.jsonl").parent
    archive = seed(".codex/archived_sessions/another.jsonl")
    targets = [day, archive]
    plan = mcp("plan")
    assert plan["eligible_for_mcp_apply"] and plan["plan_digest"] == review(targets), plan
    approval = dict(plan_digest=plan["plan_digest"], approved_by_user=True)
    dry = mcp("apply", **approval)
    assert dry["dry_run"] and not dry["applied"] and dry["plan_digest"] == plan["plan_digest"]
    assert "approved_by_user" in mcp("apply", refused=True, dry_run=False,
                                     plan_digest=plan["plan_digest"], approved_by_user=False)
    os.utime(archive, None)
    assert "drifted" in mcp("apply", refused=True, dry_run=False, **approval)
    stamp = now - 90 * 86400
    os.utime(archive, (stamp, stamp))
    plan = mcp("plan")
    assert plan["eligible_for_mcp_apply"] and plan["plan_digest"] == review(targets)
    remember(targets)
    check(mcp("apply", write=True, dry_run=False, approved_by_user=True,
              plan_digest=plan["plan_digest"]), targets)


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise SystemExit("Requires macOS and enabled assertions")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-history-") as directory, \
            tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-build-") as workspace:
        home = Path(directory)
        cli = GUARDED["build"](home, Path(workspace))
        assert cli.resolve(strict=True) == Path(workspace) / "devtrim"
        exercise(cli, home)
    print("Blood guarded CLI and MCP agent history controls passed")
