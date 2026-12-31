"""Exercise standalone Codex release cleanup against an inode-bound fixture Trash."""

import fcntl
import json
import mmap
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import time


GUARDED = runpy.run_path(str(Path(__file__).with_name("blood-guarded.py")))
PARITY = runpy.run_path(str(Path(__file__).with_name("blood-plan-parity.py")))
snapshot = PARITY["COMMON"]["snapshot"]


def installer_after_sync(work, home):
    # Consume the staged directory once, after the attempt is durable but
    # before the target is rechecked. The result append runs unmodified.
    native = work / "blood/journal_write.c"
    text = native.read_text()
    final = "return still_current(path, fds, expected + len) ? 0 : -1;"
    assert text.count(final) == 1
    staged = json.dumps(str(home / "pending-installer"))
    lock = json.dumps(str(home / ".codex/packages/standalone/install.lock.d"))
    native.write_text(text.replace(final, f"""
    if (!access({staged}, F_OK) && rename({staged}, {lock})) return -1;
    {final}"""))


def exercise(cli, home):
    (old, current, newer), lock = PARITY["seed_codex"](home)
    active = lock.parent / "current"
    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    journal = home / ".local/state/devtrim/journal.jsonl"
    (home / "bin").mkdir()
    env = dict(HOME=str(home), PATH=str(home / "bin"), LANG="C", TMPDIR=str(home))
    command = [cli, "clean", "agents", "--json"]

    def review():
        before = snapshot(home)
        result = subprocess.run(command, cwd=home, env=env, input=b"", capture_output=True, timeout=45)
        assert result.returncode == 0 and snapshot(home) == before, result
        doc = json.loads(result.stdout)
        assert not doc["applied"] and not doc["errors"], doc
        assert [(row["path"], row["action"]["type"]) for row in doc["findings"]] == [(str(old), "trash")], doc
        return doc["plan_digest"]

    def apply_command(digest):
        return [*command, "--apply", "-y", "--expect-digest", digest]

    def refuse(digest):
        before = snapshot(home)
        result = subprocess.run(apply_command(digest), cwd=home, env=env, input=b"", capture_output=True, timeout=45)
        assert result.returncode == 1 and snapshot(home) == before, result
        doc = json.loads(result.stdout)
        assert not doc["applied"] and doc["errors"], doc
        assert not journal.exists() and not any(trash.iterdir())
        return doc["errors"]

    # Exercise the vendor's macOS lockf(1) fd protocol, including the
    # interval after rename and before acknowledgement of the receipt.
    def install_lock():
        with lock.open("r+b") as installer:
            fd = installer.fileno()
            return subprocess.run(["/usr/bin/lockf", "-s", "-t", "0", str(fd)],
                                  pass_fds=(fd,), cwd=home, env=env, timeout=5).returncode

    digest = review()
    with lock.open("r+b") as installer:
        fd = installer.fileno()
        subprocess.run(["/usr/bin/lockf", str(fd)], pass_fds=(fd,), cwd=home, env=env, timeout=5, check=True)
        assert install_lock() == os.EX_TEMPFAIL
        refuse(digest)
    assert install_lock() == 0
    directory_lock = lock.parent / "install.lock.d"
    directory_lock.mkdir()
    refuse(digest)
    directory_lock.rmdir()

    digest = review()
    unknown = old / "user-data"
    unknown.write_bytes(b"keep")
    refuse(digest)
    unknown.unlink()
    digest = review()
    binary = old / "bin/codex"
    with binary.open("rb") as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as held:
        assert held[:] == b"binary"
        refuse(digest)
    assert review() == digest
    original = binary.read_bytes()
    binary.write_bytes(b"broken")
    refuse(digest)
    binary.write_bytes(original)

    # Moving current backwards makes the reviewed target active. Moving it
    # forwards leaves that target eligible but changes the whole selection.
    digest = review()
    for release in (old, newer, current):
        replacement = lock.parent / "replacement"
        replacement.symlink_to(release)
        replacement.replace(active)
        if release == old:
            refuse(digest)
        elif release == newer:
            assert "drifted" in refuse(digest)[0]

    controls = [active, current, newer, lock]
    retained = [snapshot(path) for path in controls]
    package = snapshot(old)
    inode = old.stat().st_ino
    destination = trash / old.name
    digest = review()
    staged = home / "pending-installer"
    staged.mkdir()
    installer_inode = staged.stat().st_ino
    denied = subprocess.run(apply_command(digest), cwd=home, env=env, input=b"", capture_output=True, timeout=45)
    assert denied.returncode == 1 and directory_lock.stat().st_ino == installer_inode, denied
    doc = json.loads(denied.stdout)
    assert doc["summary"]["items_touched"] == 0 and "after journaling" in doc["errors"][0], doc
    assert [(r["path"], r["status"]) for r in doc["results"]] == [(str(old), "error")], doc
    assert snapshot(old) == package and not any(trash.iterdir())
    assert [snapshot(path) for path in controls] == retained
    failed = journal.read_bytes().splitlines()
    refused, error = map(json.loads, failed)
    assert refused["phase"] == "attempt" and refused["target"] == str(old) and refused["action"] == "trash"
    assert refused["identity"]["ino"] == inode and error["id"] == refused["id"]
    assert error["phase"] == "result" and error["status"] == "error"
    assert "after journaling" in error["error"] and "trash_entry_changed" not in error
    with lock.open("rb") as installer:
        fcntl.flock(installer, fcntl.LOCK_EX | fcntl.LOCK_NB)
    directory_lock.rmdir()

    def subsequent_records():
        rows = journal.read_bytes().splitlines()
        assert rows[:len(failed)] == failed
        return [json.loads(line) for line in rows[len(failed):]]

    digest = review()
    hold = home / "hold"
    hold.touch()
    # The fixture pauses after rename, before the receipt is returned.
    # A competing installer must not acquire the lock during that window.
    with subprocess.Popen(apply_command(digest), cwd=home, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
        try:
            until = time.monotonic() + 30
            while not destination.exists() and process.poll() is None and time.monotonic() < until:
                time.sleep(0.01)
            if process.poll() is not None:
                raise AssertionError(("apply exited before the receipt gate", process.communicate()))
            assert destination.exists(), "timed out waiting for the fixture rename"
            assert destination.stat().st_ino == inode and not os.path.lexists(old)
            attempt, = subsequent_records()
            assert attempt["id"] != refused["id"]
            assert attempt["phase"] == "attempt" and attempt["target"] == str(old)
            assert attempt["action"] == "trash" and attempt["identity"]["ino"] == inode
            assert install_lock() == os.EX_TEMPFAIL
            with lock.open("rb") as installer:
                try:
                    fcntl.flock(installer, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except BlockingIOError:
                    pass
                else:
                    raise AssertionError("installer lock released before the Trash receipt")
        finally:
            hold.unlink()
            try:
                stdout, stderr = process.communicate(timeout=45)
            except subprocess.TimeoutExpired:
                process.kill()
                process.communicate()
                raise
        assert process.returncode == 0, (stdout, stderr)
    with lock.open("rb") as installer:
        fcntl.flock(installer, fcntl.LOCK_EX | fcntl.LOCK_NB)
    doc = json.loads(stdout)
    assert doc["applied"] and not doc["errors"] and doc["summary"]["items_touched"] == 1, doc
    assert [(r["path"], r["status"]) for r in doc["results"]] == [(str(old), "ok")], doc
    start, finish = subsequent_records()
    assert start == attempt and finish["phase"] == "result" and finish["id"] == start["id"]
    assert finish["status"] == "ok" and "trash_entry_changed" in finish
    assert list(trash.iterdir()) == [destination] and not os.path.lexists(old)
    assert [snapshot(path) for path in controls] == retained
    # Rename changes the directory ctime. Compare mode, inode, mtime and
    # bytes or link text for every entry at the new location.
    def contents(tree, root):
        return {path.relative_to(root): (mode, ino, mtime, data)
                for path, (mode, ino, mtime, _, data) in tree.items()}

    assert contents(snapshot(destination), destination) == contents(package, old)


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise SystemExit("Requires macOS and enabled assertions")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-codex-") as directory, \
            tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-build-") as workspace:
        home = Path(directory)
        cli = GUARDED["build"](home, Path(workspace), prepare=lambda work: installer_after_sync(work, home))
        assert cli.resolve(strict=True) == Path(workspace) / "devtrim"
        exercise(cli, home)
    print("Blood guarded Codex standalone release and installer contention controls passed")
