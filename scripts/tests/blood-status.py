"""Check the Blood status CLI on macOS or Linux, optionally with isolated probe fixtures."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def exercise(binary, home, expect):
    def run(*args):
        result = subprocess.run(
            [binary, "status", *args], cwd=home, stdin=subprocess.DEVNULL,
            env={"HOME": str(home), "LANG": "C", "PATH": "/usr/bin:/bin"},
            capture_output=True, timeout=75, check=False,
        )
        assert result.returncode in (0, 1), (result.returncode, result.stderr[:512])
        assert not result.stderr, result.stderr[:512]
        return result.returncode, result.stdout.decode("utf-8")

    code, raw = run("--json")
    assert raw.endswith("\n") and raw.count("\n") == 1
    report = json.loads(raw)
    assert code == int(bool(report["unavailable"]))
    assert len(report["top_processes"]) <= 8
    inputs = {
        "disk": report["disk"],
        "memory": report["memory"],
        "load": report["load_average"] if report["cpu_count"] else None,
    }
    if sys.platform == "linux":
        assert report["thermal"] is None and report["battery"] is None
    else:
        inputs["thermal"] = report["thermal"]
    missing = [key for key, value in inputs.items() if value is None]
    health = report["health"]
    assert health["missing_inputs"] == missing
    if missing:
        assert code == 1
    if len(missing) == len(inputs) and sys.platform == "linux":
        assert health["score"] is None
    else:
        assert type(health["score"]) is int and 0 <= health["score"] <= 100

    # Separate live snapshots may differ. Only compare across runs for stable fixtures.
    text_code, text = run()
    assert text.startswith("machine\n") and "\nhealth " in text
    assert text_code == int("\n  unavailable: " in text)
    assert all(c == "\n" or (ord(c) >= 32 and not 127 <= ord(c) <= 159) for c in text)
    if expect:
        assert text_code == code
        if expect == "complete":
            assert not missing and code == 0
        elif expect == "partial":
            assert 0 < len(missing) < len(inputs)
            assert ", without " + ", ".join(missing) + ")" in text
        else:
            assert missing == list(inputs)
            assert "\nhealth unknown (no signal could be read)\n" in text
        if len(missing) < len(inputs):
            assert f"\nhealth {health['score']}/100 " in text


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--expect", choices=("complete", "partial", "missing"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="devtrim-status-") as folder:
        exercise(args.binary.resolve(strict=True), Path(folder).resolve(), args.expect)
    print("Blood status contracts passed")
