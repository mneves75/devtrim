"""Exercise the cache apply boundary without touching an account's Trash."""
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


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
    base = "/private/tmp" if sys.platform == "darwin" else Path(__file__).resolve().parents[2]
    with tempfile.TemporaryDirectory(prefix="devtrim-wal-", dir=base) as tmp:
        exercise(Path(sys.argv[1]).resolve(strict=True), Path(tmp).resolve())
    print("Blood cache apply guard contracts passed")
