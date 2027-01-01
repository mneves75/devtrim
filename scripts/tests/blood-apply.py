"""Exercise reviewed actions without touching an account's Trash."""
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def check_rotation(journal, invoke, flags, start, finish):
    # Leave less than two maximum-length records free. Every individual
    # record still fits and every completed operation has its own ID.
    def full_log(offset):
        return b"".join(
            json.dumps(dict(record, id=f"{offset + i:032x}")).encode().ljust(60000) + b"\n"
            for i in range(87) for record in (start, finish)
        )

    generations = [journal.with_name(f"journal.jsonl.{i}") for i in (1, 2, 3)]
    command = dict(id="abcdef", ts=1, op="optimize", action="command",
                   argv=["fixture", "one argument", "two"], size_bytes=0)
    older = b"".join(json.dumps(dict(command, **fields)).encode() + b"\n" for fields in (
        dict(phase="attempt"), dict(phase="result", status="ok"),
    ))
    generations[0].touch(mode=0o600)
    generations[0].write_bytes(older)
    full = full_log(0)
    pending = full + json.dumps(start).encode() + b"\n"
    journal.write_bytes(pending)
    refused = invoke(*flags, code=1)
    assert "unknown" in refused["errors"][0] and refused["results"][0]["status"] == "not_attempted"
    assert journal.read_bytes() == pending and generations[0].read_bytes() == older
    assert not generations[1].exists() and not generations[2].exists()

    journal.write_bytes(full)
    denied = invoke(*flags, code=1)
    assert denied["results"][0]["status"] == "error", denied
    assert journal.stat().st_mode & 0o777 == 0o600
    attempt, result = map(json.loads, journal.read_bytes().splitlines())
    assert attempt["phase"] == "attempt" and result["phase"] == "result"
    assert attempt["id"] == result["id"] and result["status"] == "error"
    assert generations[0].read_bytes() == full and generations[1].read_bytes() == older
    assert not generations[2].exists()

    # All slots occupied. Never evict even the oldest completed pair.
    generations[2].touch(mode=0o600)
    generations[2].write_bytes(older.replace(b"abcdef", b"fedcba"))
    journal.write_bytes(full_log(100))
    files = [journal, *generations]
    before = [path.read_bytes() for path in files]
    refused = invoke(*flags, code=1)
    assert "cannot rotate" in refused["errors"][0] and refused["results"][0]["status"] == "not_attempted"
    assert [path.read_bytes() for path in files] == before


def exercise(cli, home):
    empty = home / "bin"
    empty.mkdir()
    env = dict(HOME=str(home), PATH=str(empty), LANG="C")
    cache = home / ".cache/gh"
    cache.mkdir(parents=True)
    data = os.urandom(4096)
    (cache / "data").write_bytes(data)
    journal = home / ".local/state/devtrim/journal.jsonl"

    def invoke(*flags, code=0, command=("clean", "caches")):
        result = subprocess.run(
            [cli, *command, "--json", *flags], cwd=home, env=env,
            capture_output=True, input=b"", timeout=25,
        )
        assert result.returncode == code, (result.returncode, result.stdout, result.stderr)
        assert result.stdout.count(b"\n") == 1
        doc = json.loads(result.stdout)
        assert (cache / "data").read_bytes() == data
        assert bool(doc["errors"]) == bool(code), doc
        return doc

    first = invoke()["plan_digest"]
    if sys.platform == "darwin":
        goal = invoke(command=("free", "1"))
        assert [row["path"] for row in goal["findings"]] == [str(cache)]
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
    if sys.platform == "darwin":
        stale = invoke("--apply", "--expect-digest", goal["plan_digest"], "-y",
                       command=("free", "1"), code=1)
        assert "drifted" in stale["errors"][0] and not stale["applied"]
        assert not journal.parent.exists()
    link = cache / "linked"
    link.symlink_to(cache / "data")
    assert "plan_digest" not in invoke(code=1)
    link.unlink()
    retained = cache / "nested/sOuRcEpAcKaGeS"
    retained.mkdir(parents=True)
    (retained / "checkout").write_bytes(data)
    assert "plan_digest" not in invoke(code=1)
    assert not journal.parent.exists()
    (cache / "nested").rename(home / "retained")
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
    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    sample = trash / "fixture"
    sample.write_bytes(data)
    for extra, reason in (
        (("--only-devtrim",), "preview-only"),
        (("--yolo",), "--confirm"),
        (("--confirm=99", "--yolo"), "previewed items"),
        (("--confirm=0", "-y"), "typed confirmation"),
        (("--confirm=0", "--yolo"), "account"),
    ):
        denied = invoke("--apply", *extra, command=("trash-empty",), code=1)
        assert reason in str(denied["errors"]), (extra, denied)
        assert sample.read_bytes() == data and not journal.parent.exists()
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
    refreshed = invoke(command=("free", "1"))["plan_digest"]
    assert refreshed != goal["plan_digest"]
    denied = invoke("--apply", "--expect-digest", refreshed, "-y", command=("free", "1"), code=1)
    assert denied["results"][0]["status"] == "error" and denied["summary"]["items_touched"] == 0
    assert "Trash destination" in denied["errors"][0], denied
    lines = journal.read_bytes().splitlines(keepends=True)
    assert len(lines) == 4 and json.loads(lines[2])["id"] != start["id"]
    free_start, free_finish = map(json.loads, lines[2:])
    assert free_start["op"] == free_finish["op"] == "free"
    assert free_start["id"] == free_finish["id"] and free_finish["status"] == "error"
    permanent = invoke("--shred")
    assert permanent["plan_digest"] != current
    denied = invoke("--shred", "--apply", "--expect-digest", permanent["plan_digest"], "--yolo", code=1)
    assert denied["summary"]["items_touched"] == 0 and denied["results"][0]["status"] == "error"
    last = list(map(json.loads, journal.read_bytes().splitlines()[-2:]))
    assert last[0]["id"] == last[1]["id"] and last[1]["status"] == "error"
    assert all(row["action"] == "shred" and "identity" not in row for row in last)
    assert sample.read_bytes() == data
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
    check_rotation(journal, invoke, flags, start, finish)
    original = journal.read_bytes()
    os.link(journal, home / "alias")
    assert "securely open" in invoke(*flags, code=1)["errors"][0]
    assert journal.read_bytes() == original


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    base = "/private/tmp" if sys.platform == "darwin" else Path(__file__).resolve().parents[2]
    with tempfile.TemporaryDirectory(prefix="devtrim-wal-", dir=base) as tmp:
        exercise(Path(sys.argv[1]).resolve(strict=True), Path(tmp).resolve())
    print("Blood reviewed apply, permanent removal and journal guards passed")
