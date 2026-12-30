"""Run Blood UI's windowless scene test beside an unchanged copy of the Desktop sources."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[2]


def main():
    cache = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
    blood_cache = Path(os.environ.get("BLOOD_CACHE_DIR") or cache / "blood")
    packages = Path(os.environ.get("BLOOD_PKG_CACHE") or blood_cache / "v1/pkgs")
    with tempfile.TemporaryDirectory(prefix="devtrim-desktop-") as tmp:
        base = Path(tmp).resolve()
        home, work = base / "home", base / "workspace"
        home.mkdir(mode=0o700)
        work.mkdir()
        for name in ("workspace.blood", "package.lock"):
            shutil.copyfile(ROOT / name, work / name)
        for package in ("blood", "blood-cli", "blood-desktop"):
            destination = work / package
            destination.mkdir()
            for src in (ROOT / package).iterdir():
                if src.suffix in (".blood", ".c", ".h"):
                    shutil.copyfile(src, destination / src.name)
        target = Path("blood-desktop/interaction_tests.blood")
        shutil.copyfile(Path(__file__).with_suffix(".blood"), work / target)
        env = dict(HOME=str(home), TMPDIR=str(base), PATH=os.environ["PATH"],
                   BLOOD_TOOLCHAIN="local", BLOOD_OFFLINE="1",
                   BLOOD_CACHE_DIR=str(base / "cache"), BLOOD_PKG_CACHE=str(packages.resolve(strict=True)),
                   CLANG_MODULE_CACHE_PATH=str(base / "modules"), LANG="en_US.UTF-8")
        subprocess.run(["blood", "test", "--frozen", "--engine", "native", str(target)],
                       cwd=work, env=env, check=True, timeout=600)


if __name__ == "__main__":
    main()
