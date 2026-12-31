"""Run Desktop through its real sibling with pinned files and command recorders."""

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
DOCKER = runpy.run_path(str(TESTS / "blood-docker.py"))
SIM = runpy.run_path(str(TESTS / "blood-simulator.py"))


def build_pair(home, work):
    assert home.resolve(strict=True) == home and home.parent == Path("/private/tmp")
    assert home.name.startswith("devtrim-desktop-profile-")
    # Build the guarded CLI FIRST. Its only Trash sink is the fixture's
    # inode-checked rename. Do not rebuild it with the Desktop test profile.
    guarded = runpy.run_path(str(TESTS / "blood-guarded.py"))
    def prepare(copy):
        guarded["allow_fixture_permanent"](copy)
        assert Path(sys.executable).is_absolute() and not any(c.isspace() for c in sys.executable)
        for name, fixture in (("client", DOCKER), ("probe", SIM)):
            fake = home / f"fixture-{name}"
            fake.write_text(f"#!{sys.executable} -IB\n" + fixture["FAKE"])
            fake.chmod(0o700)
            fixture["prepare"](copy, home, fake)

    cli = guarded["build"](home, work, prepare=prepare)
    assert cli == work / "devtrim" and cli.is_file() and not cli.is_symlink()
    move = (work / "blood/trash_move.c").read_text()
    assert "TO_TRASH, fixture_rename" in move and "TO_TRASH, foundation_move" not in move
    profile = move[move.index("#define FIXTURE_HOME "):move.index("static int fixture_rename(")]
    assert f"#define FIXTURE_HOME {json.dumps(str(home))}" in profile
    assert f"#define FIXTURE_DEVICE {home.stat().st_dev}ULL" in profile
    assert f"#define FIXTURE_INODE {home.stat().st_ino}ULL" in profile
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
    (home / "example").mkdir(mode=0o700)
    (home / ".config").mkdir(mode=0o700)
    (home / ".config/devtrim.toml").write_text('roots = ["~/example"]\n')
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
        if scenario == "docker":
            env.update(PATH=str(home / "bin"), DOCKER_HOST=f"unix://{home}/.docker/run/docker.sock")
        if scenario == "simulators":
            env["PATH"] = "/usr/bin:/bin"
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
    for variant in ("missing", "redirect", "mismatch", "writable", "hardlink"):
        runner, sibling = bundle(variant)
        if variant == "redirect":
            sibling.symlink_to(cli)
        elif variant == "mismatch":
            stage("/usr/bin/true", sibling)
        elif variant == "writable":
            stage(cli, sibling)
            sibling.chmod(0o720)
        elif variant == "hardlink":
            stage(cli, sibling)
            os.link(sibling, sibling.with_name("other-name"))
        invoke(runner, "unavailable")
        assert target.stat().st_ino == inode and not journal.exists() and not list(trash.iterdir())

    runner, sibling = bundle("devtrim Blood.app")
    stage(cli, sibling)
    for scenario in ("changed", "stale", "stale-all"):
        invoke(runner, scenario)
        assert target.stat().st_ino == inode and not journal.exists() and not list(trash.iterdir())
    invoke(runner, "move")
    moved = trash / target.name
    assert not target.exists() and moved.stat().st_ino == inode
    assert (moved / "payload").read_bytes() == payload
    rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert len(rows) == 2 and [row["phase"] for row in rows] == ["attempt", "result"]
    assert rows[0]["id"] == rows[1]["id"] and rows[1]["status"] == "ok"
    assert rows[0]["identity"]["ino"] == inode and rows[0]["target"] == str(target)

    def receipt(operation, **expected):
        start, finish = [json.loads(line) for line in journal.read_bytes().splitlines()[len(rows):]]
        assert start["op"] == operation and start["phase"] == "attempt" and all(start[key] == value for key, value in expected.items()), start
        assert finish["id"] == start["id"] and finish["phase"] == "result" and finish["status"] == "ok"
        rows.extend((start, finish))

    # All four permanent workflows must leave the original Trash move intact.
    swift = home / "Library/Developer/Toolchains"
    active = swift / "swift-6.4-RELEASE.xctoolchain"
    active.mkdir(parents=True)
    (swift / "swift-latest.xctoolchain").symlink_to(active.name)
    (home / ".swiftly").mkdir()
    (home / ".swiftly/config.json").write_text(json.dumps(dict(inUse=None, installedToolchains=[])))
    for name, path in (
        ("shred", home / "Library/Caches/pip"),
        ("installers", home / "Downloads/archive.dmg"),
        ("xcode", home / "Library/Developer/Xcode/iOS DeviceSupport/Device 19"),
        ("toolchains", swift / "swift-6.0-RELEASE.xctoolchain"),
    ):
        content = path if name == "installers" else path / "payload"
        content.parent.mkdir(parents=True)
        content.write_bytes(payload)
        os.utime(content, (1577836800, 1577836800))
        if name == "toolchains":
            sentinel = active / "compiler"
            sentinel.write_bytes(payload)
            (path / "swiftc").symlink_to(content.name)
            (path / "external").symlink_to(active)
            (path / "unresolved").symlink_to("missing")
            (path / "loop").symlink_to("loop")
        invoke(runner, name)
        if name == "toolchains":
            assert sentinel.read_bytes() == payload
        receipt("caches" if name == "shred" else name, action="shred", target=str(path))
        assert not path.exists() and list(trash.iterdir()) == [moved] and active.is_dir()

    log = home / "calls.jsonl"
    config = home / "scenario.json"
    (home / "bin").mkdir(mode=0o700)
    with DOCKER["fixture_socket"](home):
        host = f"unix://{home}/.docker/run/docker.sock"
        prefix = ["--host", host]
        image = [*prefix, "image", "prune", "-a", "-f"]
        df = [*prefix, "system", "df", "--format", DOCKER["FORMAT"]]
        version = [*prefix, "version"]
        env = dict(HOME="/var/empty", DOCKER_CONFIG="/var/empty", PATH="/usr/bin:/bin",
                   LC_ALL="C", DOCKER_HOST=host, DOCKER_BUILDKIT="0")
        config.write_text(json.dumps(dict(version=version, df=df, image=image, builder=[], env=env, mode="ok",
                                          output=DOCKER["IMAGES"] + DOCKER["OTHER"], remaining=DOCKER["OTHER"])))
        log.write_bytes(b"")
        invoke(runner, "docker")
        receipt("docker", argv=["docker", *image])
        calls = [json.loads(line)[0] for line in log.read_bytes().splitlines()]
        assert [call for call in calls if call not in (version, df)] == [image], calls

    data = home / "Library/Developer/CoreSimulator/Devices" / SIM["OLD"] / "data"
    data.mkdir(parents=True)
    (data / "payload").write_bytes(payload)
    device = dict(udid=SIM["OLD"], dataPath=str(data), name="fixture", dataPathSize=len(payload), isAvailable=False)
    config.write_text(json.dumps(dict(devices=[device], delete=SIM["DELETE"], swap_data=False, lost=False,
                                      after_admission=False, available_at=1000)))
    log.write_bytes(b"")
    invoke(runner, "simulators")
    receipt("simulators", argv=["xcrun", *SIM["DELETE"]])
    calls = [json.loads(line)[0] for line in log.read_bytes().splitlines()]
    assert [call for call in calls if call not in (["--version"], SIM["LIST"])] == [SIM["DELETE"]], calls
    assert (data / "payload").read_bytes() == payload

    # The guarded sink deliberately loses the receipt for this leaf. The CLI
    # exits 1 with an applied batch, which must never be labeled a refusal.
    target, inode = prepare("mise")
    invoke(runner, "lost")
    moved = trash / target.name
    assert not target.exists() and moved.stat().st_ino == inode
    assert (moved / "payload").read_bytes() == payload
    after = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert after[:-1] == rows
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
    if parent != args.install_parent.absolute():
        parser.error("install parent must be a canonical path without symlinks")
    if not parent.is_dir() or parent.stat().st_uid != os.getuid() or parent.stat().st_mode & 0o077:
        parser.error("install parent must be a private user-owned scratch directory (0700)")
    if os.statvfs(parent).f_flag & 0x00200000:  # Darwin MNT_IGNORE_OWNERSHIP
        parser.error("install parent must enforce ownership")
    for directory in (parent, *parent.parents):
        info = directory.stat()
        if info.st_uid not in (0, os.getuid()) or info.st_mode & (stat.S_IWGRP | stat.S_IWOTH):
            parser.error(f"untrusted installation ancestor {directory} (includes sticky shared directories)")
    os.environ.update(BLOOD_TOOLCHAIN="local", BLOOD_OFFLINE="1")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-desktop-profile-") as profile, \
            tempfile.TemporaryDirectory(prefix="devtrim-desktop-build-") as workspace, \
            tempfile.TemporaryDirectory(dir=parent, prefix="devtrim-desktop-pair-") as install:
        exercise(Path(profile), Path(workspace).resolve(), Path(install))
    print("Blood Desktop sibling checks, guarded Trash, permanent actions, both recorders and unknown receipt passed")


if __name__ == "__main__":
    main()
