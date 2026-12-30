"""Exercise the real installer using only disposable user profiles."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def exercise(home, binary):
    installer = Path(__file__).resolve().parents[1] / "install-blood.sh"
    bindir = home / ".local/bin"
    selected = bindir / "devtrim-blood"
    default = bindir / "devtrim"
    backup = bindir / "devtrim-rust"
    receipt = home / ".local/lib/devtrim-blood/default-link"
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    env = {"HOME": str(home), "PATH": f"{bindir}:/usr/bin:/bin", "TMPDIR": str(home)}

    def run(*args, fail=False):
        result = subprocess.run([installer, *args], env=env, cwd=home, timeout=30,
                                stdin=subprocess.DEVNULL, capture_output=True)
        assert (result.returncode != 0) == fail, (args, result.stderr[:512])

    run("--default", binary, "0" * 64, fail=True)
    assert not default.is_symlink() and not selected.is_symlink()
    run("--default", binary, digest)
    run("--default", binary, digest)
    assert default.samefile(selected) and hashlib.sha256(default.read_bytes()).hexdigest() == digest
    assert subprocess.check_output(["devtrim", "--version"], env=env, timeout=10) == \
        subprocess.check_output([binary, "--version"], env=env, timeout=10)
    run("--rollback")
    assert selected.exists() and not default.is_symlink()

    # Simulate interruption after the receipt is durable but before publication.
    receipt.write_text(json.dumps({"original": None, "selected": str(selected)}))
    receipt.chmod(0o600)
    run("--rollback")
    assert not receipt.exists() and not default.is_symlink()
    prior = home / "previous"
    prior.write_bytes(b"prior executable")
    prior.chmod(0o700)
    default.symlink_to(prior)
    run("--default", binary, digest, fail=True)
    run("--default", "--preserve-link", home / "wrong", binary, digest, fail=True)
    assert default.samefile(prior) and not backup.is_symlink()
    for backed_up in (False, True):
        receipt.write_text(json.dumps({"original": str(prior), "selected": str(selected)}))
        receipt.chmod(0o600)
        if backed_up:
            backup.symlink_to(prior)
        run("--rollback")
        assert default.samefile(prior) and not backup.is_symlink() and not receipt.exists()
    run("--default", "--preserve-link", prior, binary, digest)
    assert default.samefile(selected) and backup.samefile(prior)
    run("--default", binary, digest)
    run("--rollback")
    run("--rollback")
    assert os.readlink(default) == str(prior) and not backup.is_symlink()
    assert prior.read_bytes() == b"prior executable" and not receipt.exists()


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    with tempfile.TemporaryDirectory(prefix="devtrim-user-") as tmp:
        exercise(Path(tmp).resolve(), Path(sys.argv[1]).resolve(strict=True))
    print("Blood installation and rollback passed")
