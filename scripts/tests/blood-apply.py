"""Exercise guarded CLI and MCP applies without touching an account's Trash."""
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def exercise_mcp(cli, home):
    cache = home / ".cache/gh"
    cache.mkdir(parents=True)
    data = os.urandom(4096)
    (cache / "data").write_bytes(data)
    journal = home / ".local/state/devtrim/journal.jsonl"
    env = dict(HOME=str(home), PATH=str(home / "empty"), LANG="C")
    (home / "empty").mkdir()

    def call(tool, arguments, *, enabled=True, dispatch=False):
        request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": tool, "arguments": arguments}}
        argv = [cli, "mcp", "--structured-only"]
        if enabled:
            argv.append("--allow-apply")
        result = subprocess.run(argv, cwd=home, env=env, capture_output=True,
                                input=json.dumps(request).encode() + b"\n", timeout=25)
        assert result.returncode == 0 and not result.stderr, (argv, result.stderr)
        assert result.stdout.count(b"\n") == 1, result.stdout
        reply = json.loads(result.stdout)
        assert reply["id"] == 1 and reply["jsonrpc"] == "2.0"
        assert (cache / "data").read_bytes() == data
        if not dispatch or sys.platform != "darwin":
            assert not journal.parent.exists(), request
        return reply

    def preview(tool, args, enabled=True):
        result = call(tool, args, enabled=enabled)["result"]
        assert not result["isError"] and result["content"] == [], result
        doc = result["structuredContent"]
        assert doc["eligible_for_mcp_apply"] is enabled and not doc["errors"], doc
        assert [row["path"] for row in doc["findings"]] == [str(cache)]
        if tool == "apply":
            assert doc["dry_run"] and not doc["applied"] and doc["allow_apply_enabled"] is enabled
        return doc["plan_digest"]

    operation = {"operation": "caches"}
    first = preview("plan", operation, enabled=False)
    assert preview("apply", operation, enabled=False) == first
    assert preview("plan", operation) == first
    # Equal bytes and spelling, new target identity.
    cache.rename(home / "retired")
    cache.mkdir()
    (home / "retired/data").rename(cache / "data")
    digest = preview("plan", operation)
    assert digest != first
    approved = dict(operation, approved_by_user=True, plan_digest=digest)
    assert preview("apply", approved) == digest
    assert preview("apply", dict(approved, dry_run=True)) == digest
    free = preview("free_plan", {"size": "1GiB"})
    assert preview("apply", {"operation": "free", "size": "1GiB"}) == free

    live = dict(approved, dry_run=False)
    for enabled, args, reason in (
        (False, live, "read-only"),
        (True, dict(live, approved_by_user=False), "approved_by_user"),
        (True, dict(operation, dry_run=False, plan_digest=digest), "approved_by_user"),
        (True, dict(operation, dry_run=False, approved_by_user=True), "missing"),
        (True, dict(live, plan_digest=first), "drifted"),
        (True, dict(live, plan_digest=free), "drifted"),
    ):
        refused = call("apply", args, enabled=enabled)["result"]
        assert refused["isError"] and reason in refused["content"][0]["text"], refused
    for extra in ({"dry_run": "false"}, {"approved_by_user": 1}, {"plan_digest": 1},
                  {"plan_digest": "x" * 64}, {"plan_digest": digest[:-1]},
                  {"size": "1"}, {"unknown": True}):
        invalid = call("apply", live | extra)
        assert invalid["error"]["code"] == -32602, invalid

    # Only this request should reach the writer. A private temporary HOME
    # differs from the account home, so dispatch must refuse before Foundation.
    refused = call("apply", live, dispatch=True)["result"]
    assert refused["isError"] and refused["content"], refused
    if sys.platform != "darwin":
        assert "macOS" in refused["content"][0]["text"], refused
        return
    outcome = refused["structuredContent"]
    assert json.loads(refused["content"][0]["text"]) == outcome
    assert not outcome["applied"] and not outcome["dry_run"] and outcome["errors"]
    assert outcome["operation"] == "caches" and outcome["plan_digest"] == digest
    assert outcome["summary"]["items_touched"] == 0
    item, = outcome["results"]
    assert item["path"] == str(cache) and item["status"] == "error", item
    start, finish = map(json.loads, journal.read_bytes().splitlines())
    assert start["phase"] == "attempt" and finish["phase"] == "result"
    assert start["id"] == finish["id"] and finish["status"] == "error"
    assert start["identity"]["ino"] == cache.stat().st_ino
    assert "trash_entry_changed" not in finish


def exercise_routes(cli, home):
    empty = home / "empty"
    empty.mkdir()
    env = dict(HOME=str(home), PATH=str(empty), LANG="C")
    metadata = home / "Library/Caches/pnpm/v10/metadata"
    metadata.mkdir(parents=True)
    package = metadata / "data"
    data = os.urandom(4096)
    package.write_bytes(data)
    installer = home / "Downloads/Old.dmg"
    archive = os.urandom(8192)

    def invoke(*args, code=0):
        result = subprocess.run([cli, *args, "--json"], cwd=home, env=env,
                                capture_output=True, input=b"", timeout=25)
        assert result.returncode == code, (args, result.stdout, result.stderr)
        assert result.stdout.count(b"\n") == 1, result.stdout
        doc = json.loads(result.stdout)
        assert not doc["applied"] and bool(doc["errors"]) == bool(code), doc
        assert package.read_bytes() == data
        if installer.parent.exists():
            assert installer.read_bytes() == archive
        assert not (home / ".local/state/devtrim").exists()
        return doc

    def check_route(args, path):
        plan = invoke(*args)
        assert [row["path"] for row in plan["findings"]] == [str(path)], plan
        digest = plan["plan_digest"]
        invoke(*args, "--apply", "-y", code=2)
        wrong = invoke(*args, "--apply", "-y", "--expect-digest", "0" * 64, code=1)
        assert "drifted" in wrong["errors"][0], wrong
        # No confirmation on stdin. A supported plan must get as far as
        # the platform/confirmation guard, without opening the journal.
        refused = invoke(*args, "--apply", "--expect-digest", digest, code=1)
        reason = "non-interactive" if sys.platform == "darwin" else "macOS"
        assert reason in refused["errors"][0], refused
        return digest

    for args in (("clean", "caches"), ("clean",), ("free", "1")):
        check_route(args, metadata)
    installer.parent.mkdir()
    installer.write_bytes(archive)
    old = time.time() - 45 * 86400
    os.utime(installer, (old, old))
    digest = check_route(("clean", "installers"), installer)
    installer.rename(home / "retired.dmg")
    installer.write_bytes(archive)
    os.utime(installer, (old, old))
    stale = invoke("clean", "installers", "--apply", "-y", "--expect-digest", digest, code=1)
    assert "drifted" in stale["errors"][0] and (home / "retired.dmg").read_bytes() == archive
    invoke("trash-empty", "--apply", "-y", "--expect-digest", digest, code=2)


def exercise(cli, home):
    empty = home / "bin"
    empty.mkdir()
    env = dict(HOME=str(home), PATH=str(empty), LANG="C")
    cache = home / ".cache/gh"
    cache.mkdir(parents=True)
    data = os.urandom(4096)
    (cache / "data").write_bytes(data)
    journal = home / ".local/state/devtrim/journal.jsonl"

    def invoke(*flags, code=0):
        result = subprocess.run(
            [cli, "clean", "caches", "--json", *flags], cwd=home, env=env,
            capture_output=True, input=b"", timeout=25,
        )
        assert result.returncode == code, (result.returncode, result.stdout, result.stderr)
        assert result.stdout.count(b"\n") == 1
        doc = json.loads(result.stdout)
        assert (cache / "data").read_bytes() == data
        assert bool(doc["errors"]) == bool(code), doc
        return doc

    first = invoke()["plan_digest"]
    # Even a Gradle layout with no measured files must keep the writer closed.
    gradle = home / ".gradle/wrapper/dists"
    gradle.mkdir(parents=True)
    refused = invoke("--apply", "--expect-digest", first, "-y", code=1)
    assert "Gradle" in refused["errors"][0] and not journal.parent.exists()
    gradle.rename(home / "inactive-dists")
    retired = home / "old"
    cache.rename(retired)
    cache.mkdir()
    (retired / "data").rename(cache / "data")
    stale = invoke("--apply", "--expect-digest", first, "-y", code=1)
    assert "drifted" in stale["errors"][0] and not stale["applied"]
    link = cache / "linked"
    link.symlink_to(cache / "data")
    assert "plan_digest" not in invoke(code=1)
    link.unlink()
    current = invoke()["plan_digest"]
    assert first != current
    flags = ("--apply", "--expect-digest=" + current)
    invoke(*flags, "--expect-digest", first, "-y", code=2)
    refused = invoke(*flags, code=1)
    assert not refused["applied"] and not journal.parent.exists()
    if sys.platform != "darwin":
        assert "macOS" in invoke(*flags, "-y", code=1)["errors"][0]
        assert not journal.parent.exists()
        return

    # A temporary HOME cannot satisfy the account-home check. It is safe
    # to reach dispatch, which must record a refusal and never call Cocoa.
    assert home.parent == Path("/private/tmp")
    assert "non-interactive" in refused["errors"][0]
    flags += ("-y",)
    alias = home / ".cache/GH"
    if alias.exists() and alias.samefile(cache):
        env["XDG_STATE_HOME"] = str(alias / "state")
        assert not invoke(*flags, code=1)["applied"]
        assert not (cache / "state").exists()
        del env["XDG_STATE_HOME"]
    denied = invoke(*flags, code=1)
    assert denied["results"][0]["status"] == "error", denied
    assert denied["summary"]["items_touched"] == 0
    assert journal.stat().st_mode & 0o777 == 0o600
    attempt, result = journal.read_bytes().splitlines(keepends=True)
    start, finish = json.loads(attempt), json.loads(result)
    assert start["phase"] == "attempt" and finish["phase"] == "result"
    assert start["id"] == finish["id"] and finish["status"] == "error"
    assert start["identity"]["ino"] == cache.stat().st_ino
    assert "trash_entry_changed" not in finish
    # A complete pair allows another attempt. Losing the second result
    # must block replay even though the target still matches the digest.
    invoke(*flags, code=1)
    lines = journal.read_bytes().splitlines(keepends=True)
    assert len(lines) == 4 and json.loads(lines[2])["id"] != start["id"]
    for tail, reason in ((lines[2], "unknown"), (lines[2][:-1], "incomplete"),
                         (result, "invalid"), (b"{}\n", "invalid")):
        original = attempt + result + tail
        journal.write_bytes(original)
        refused = invoke(*flags, code=1)
        assert reason in refused["errors"][0] and journal.read_bytes() == original, refused
        assert refused["results"][0]["status"] == "not_attempted"
    journal.write_bytes(attempt + result)
    with journal.with_name("journal.lock").open("r+") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        assert "lock" in invoke(*flags, code=1)["errors"][0]
    os.link(journal, home / "alias")
    assert "securely open" in invoke(*flags, code=1)["errors"][0]
    assert journal.read_bytes() == attempt + result


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    cli = Path(sys.argv[1]).resolve(strict=True)
    base = Path("/private/tmp" if sys.platform == "darwin" else "/tmp")
    for check in (exercise_mcp, exercise_routes, exercise):
        with tempfile.TemporaryDirectory(prefix="devtrim-wal-", dir=base) as tmp:
            home = Path(tmp).resolve()
            assert home.parent == base and home != Path.home().resolve()
            check(cli, home)
    print("Blood CLI and MCP apply guard contracts passed")
