"""Run the scene and the real toolchain worker with a private profile."""

import os
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parents[2]


def main():
    cache = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
    blood_cache = Path(os.environ.get("BLOOD_CACHE_DIR") or cache / "blood")
    packages = Path(os.environ.get("BLOOD_PKG_CACHE") or blood_cache / "v1/pkgs")
    with tempfile.TemporaryDirectory(prefix="devtrim-desktop-") as tmp, \
            tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-worker-") as fixture:
        base = Path(tmp).resolve()
        home, work = Path(fixture), base / "workspace"
        # A size sort would split the two cache rows around the installer.
        for path, size in (("Library/Caches/pip", 12288), ("Library/Caches/pnpm/v10/metadata", 4096)):
            folder = home / path
            folder.mkdir(parents=True)
            (folder / "data").write_bytes(os.urandom(size))
        installer = home / "Downloads/older.dmg"
        installer.parent.mkdir()
        installer.write_bytes(os.urandom(8192))
        old = int(time.time()) - 120 * 86400
        os.utime(installer, (old, old))
        sample = home / "forecast/devtrim/snapshots.jsonl"
        sample.parent.mkdir(parents=True)
        sample.write_text(json.dumps(dict(ts=int(time.time()) - 7 * 86400, total_bytes=2**55,
                                          free_bytes=2**54, categories={})) + "\n")
        sample.chmod(0o600)
        root = home / "Library/Developer/Toolchains"
        for name in ("6.0", "6.1", "6.4"):
            tool = root / f"swift-{name}-RELEASE.xctoolchain"
            tool.mkdir(parents=True)
            (tool / "compiler").write_bytes(os.urandom(4096))
        (root / "swift-latest.xctoolchain").symlink_to("swift-6.4-RELEASE.xctoolchain")
        swiftly = home / "custom-swiftly"
        swiftly.mkdir()
        (swiftly / "config.json").write_text(json.dumps(dict(inUse="6.1.0", installedToolchains=["6.1.0"])))
        work.mkdir()
        for name in ("workspace.blood", "package.lock"):
            shutil.copyfile(ROOT / name, work / name)
        for package in ("blood", "blood-cli", "blood-desktop"):
            destination = work / package
            destination.mkdir()
            for src in (ROOT / package).iterdir():
                if src.suffix in (".blood", ".c", ".h", ".m"):
                    shutil.copyfile(src, destination / src.name)
        growth = work / "blood/growth.blood"
        source = growth.read_text()
        assert source.count("let local = snapshots()") == 1
        growth.write_text(source.replace("let local = snapshots()",
                                         r'let local = parse_snapshots("com.apple.TimeMachine.fixture\n")'))
        target = Path("blood-desktop/interaction_tests.blood")
        shutil.copyfile(Path(__file__).with_suffix(".blood"), work / target)
        env = dict(HOME=str(home), TMPDIR=str(base), PATH=os.environ["PATH"], SWIFTLY_HOME_DIR=str(swiftly),
                   BLOOD_TOOLCHAIN="local", BLOOD_OFFLINE="1",
                   BLOOD_CACHE_DIR=str(base / "cache"), BLOOD_PKG_CACHE=str(packages.resolve(strict=True)),
                   CLANG_MODULE_CACHE_PATH=str(base / "modules"), LANG="en_US.UTF-8")
        subprocess.run(["blood", "test", "--frozen", "--engine", "native", str(target)],
                       cwd=work, env=env, check=True, timeout=600)


if __name__ == "__main__":
    main()
