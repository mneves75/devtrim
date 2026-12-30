"""macOS integration of the real Desktop worker and a fixture-only Trash CLI."""

import argparse
import json
import os
from pathlib import Path
import runpy
import shutil
import stat
import subprocess
import sys
import tempfile


TESTS = Path(__file__).resolve().parent


def build_pair(home, work):
    # Build the guarded CLI FIRST. Its only Trash sink is the fixture's
    # inode-checked rename. Do not rebuild it with the Desktop test profile.
    guarded = runpy.run_path(str(TESTS / "blood-guarded.py"))
    cli = guarded["build"](home, work)
    move = (work / "blood/trash_move.c").read_text()
    assert "TO_TRASH, fixture_rename" in move and "TO_TRASH, foundation_move" not in move
    profile = move[move.index("#define FIXTURE_HOME "):move.index("static int fixture_rename(")]
    assert f"#define FIXTURE_HOME {json.dumps(str(home))}" in profile
    assert "static int fixture_home(" in profile

    # Limit the disposable Desktop's account check to exactly the same inode.
    # Leave DesktopHost, the trusted path walk, the version probe and argv intact.
    volume = work / "blood/volume.c"
    source = volume.read_text()
    signature = "int32_t devtrim_account_home(const char *home) {"
    assert source.count(signature) == 1
    start = source.index(signature)
    end = source.index("\n}", start) + 2
    volume.write_text(source[:start] + profile + signature + "\n    return fixture_home(home);\n}" + source[end:])
    main = work / "blood-desktop/main.blood"
    source = main.read_text()
    entry = Path(__file__).with_suffix(".blood").read_text()
    prefix = "namespace devtrim_desktop\n"
    assert source.count("pub fn main()") == 1 and entry.startswith(prefix)
    main.write_text(source[:source.index("pub fn main()")] + entry[len(prefix):])
    worker = work / "desktop-worker"
    subprocess.run(["blood", "build", "devtrim_desktop.main", "--dev", "--frozen", "-o", worker],
                   cwd=work, timeout=600, check=True)
    return cli, worker


def stage(src, dest):
    shutil.copyfile(src, dest)
    dest.chmod(0o700)


def exercise(home, work, install):
    cli, worker = build_pair(home, work)
    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    journal = home / ".local/state/devtrim/journal.jsonl"
    payload = os.urandom(8192)

    def prepare(name):
        target = home / "Library/Caches" / name
        target.mkdir(parents=True)
        (target / "payload").write_bytes(payload)
        return target, target.stat().st_ino

    def invoke(executable, scenario):
        # Both PATH and cwd offer a working devtrim. Neither may substitute
        # for a missing, redirected, untrusted or mismatched native sibling.
        env = dict(HOME=str(home), TMPDIR=str(home), PATH=str(work),
                   LANG="en_US.UTF-8", TEST_SCENARIO=scenario)
        result = subprocess.run([executable], cwd=work, env=env, input=b"",
                                capture_output=True, timeout=90)
        assert result.returncode == 0, (executable.parent.name, scenario,
                                        result.returncode, result.stderr[:500])

    def bundle(name):
        directory = install / name / "Contents/MacOS"
        directory.mkdir(parents=True, mode=0o700)
        runner = directory / "devtrim-desktop"
        stage(worker, runner)
        return runner, directory / "devtrim"

    target, inode = prepare("Yarn")
    for variant in ("missing", "redirect", "mismatch", "writable"):
        runner, sibling = bundle(variant)
        if variant == "redirect":
            sibling.symlink_to(cli)
        elif variant == "mismatch":
            stage("/usr/bin/true", sibling)
        elif variant == "writable":
            stage(cli, sibling)
            sibling.chmod(0o720)
        invoke(runner, "unavailable")
        assert target.stat().st_ino == inode and not journal.exists() and not list(trash.iterdir())

    runner, sibling = bundle("devtrim Blood.app")
    stage(cli, sibling)
    invoke(runner, "stale")
    assert target.stat().st_ino == inode and not journal.exists() and not list(trash.iterdir())
    invoke(runner, "move")
    moved = trash / target.name
    assert not target.exists() and moved.stat().st_ino == inode
    assert (moved / "payload").read_bytes() == payload
    rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert len(rows) == 2 and [row["phase"] for row in rows] == ["attempt", "result"]
    assert rows[0]["id"] == rows[1]["id"] and rows[1]["status"] == "ok"
    assert rows[0]["identity"]["ino"] == inode and rows[0]["target"] == str(target)

    # The guarded sink deliberately loses the receipt for this leaf. The CLI
    # exits 1 with an applied batch, which must never be labeled a refusal.
    target, inode = prepare("mise")
    invoke(runner, "lost")
    moved = trash / target.name
    assert not target.exists() and moved.stat().st_ino == inode
    assert (moved / "payload").read_bytes() == payload
    after = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert len(after) == 3 and after[:2] == rows
    assert after[-1]["phase"] == "attempt" and after[-1]["target"] == str(target)
    assert after[-1]["identity"]["ino"] == inode and after[-1]["id"] != rows[0]["id"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--install-parent", type=Path, required=True,
                        help="existing private scratch directory on an ownership-enforcing macOS volume")
    args = parser.parse_args()
    if sys.platform != "darwin" or not __debug__ or not os.getuid():
        parser.error("requires macOS, a non-root user and enabled assertions")
    parent = args.install_parent.resolve(strict=True)
    if not parent.is_dir() or parent.stat().st_uid != os.getuid():
        parser.error("install parent must be a user-owned scratch directory")
    for directory in (parent, *parent.parents):
        info = directory.stat()
        if info.st_uid not in (0, os.getuid()) or info.st_mode & (stat.S_IWGRP | stat.S_IWOTH):
            parser.error(f"untrusted installation ancestor {directory} (includes sticky shared directories)")
    os.environ.update(BLOOD_TOOLCHAIN="local", BLOOD_OFFLINE="1")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-desktop-profile-") as profile, \
            tempfile.TemporaryDirectory(prefix="devtrim-desktop-build-") as workspace, \
            tempfile.TemporaryDirectory(dir=parent, prefix="devtrim-desktop-pair-") as install:
        exercise(Path(profile), Path(workspace).resolve(), Path(install))
    print("Blood Desktop verified sibling lookup, stale refusal, guarded Trash and unknown receipt passed")


if __name__ == "__main__":
    main()
