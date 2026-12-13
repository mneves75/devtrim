#!/usr/bin/env python3
"""Run every TLA+ model in formal/ with everystate's WebAssembly build.

Usage: python3 -B scripts/formal/check.py <everystate package directory>
       (or set EVERYSTATE_PKG)

Each formal/<Model>*.cfg starts with a line `\\* expect: <result>`:
`ok` for the configuration of the code as written, or the name of the invariant a
mutated control (`_Mutant*`), a documented limit (`_Limit*`) or a positive
control (`_Reach*`: the code's configuration reaches the action the safety
invariants restrict) must violate. The run fails when a pinned engine or loader
hash differs, when a model fails, when a control passes or fails for another
reason, or when a model lacks a mutated or a positive control. Only `node <package>/wasm/cli.mjs` is run: never the native
binary, never npx. This is a local tool, not a CI or release gate.
"""

import hashlib
import json
import os
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# everystate@0.4.11
SHA256 = {
    "cli.mjs": "6e8983156ec4d711004c13edaf4a6ffe5d9196d294b5b1e9aa0991e28423d40e",
    "everystate.mjs": "53b108e317472bb41b92085420ce725075b367921331713122ca2529c0c40361",
    "everystate.wasm": "706a6b85da98c4929f287e36ddd2d1342fe45d70ef3d98365b1d23da2b9bf856",
}
LIMIT_SECONDS = 120
FORMAL = Path(__file__).resolve().parents[2] / "formal"
EXPECT = re.compile(r"^\\\* expect: (\S+)\s*$")
# cli.mjs maps everystate's statuses onto the native exit codes.
INVARIANT_EXIT = 12


def fail(message: str) -> None:
    print(f"check.py: {message}", file=sys.stderr)
    sys.exit(1)


def main() -> int:
    package = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("EVERYSTATE_PKG")
    if not package or len(sys.argv) > 2:
        fail("usage: check.py <everystate package directory> (or EVERYSTATE_PKG)")
    wasm = Path(package).resolve() / "wasm"
    for filename, expected_hash in SHA256.items():
        path = wasm / filename
        if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != expected_hash:
            fail(f"{path} must match everystate@0.4.11, expected sha256 {expected_hash}")
    cli = wasm / "cli.mjs"
    print("everystate@0.4.11 (pinned engine and loaders)")

    configs = sorted(FORMAL.glob("*.cfg"))
    models = sorted(path.stem for path in FORMAL.glob("*.tla"))
    if not models:
        fail(f"no models in {FORMAL}")
    problems = []
    for model in models:
        if not (FORMAL / f"{model}.cfg").exists():
            problems.append(f"{model}: no {model}.cfg for the code as written")
        if not any(config.stem.startswith(f"{model}_Mutant") for config in configs):
            problems.append(f"{model}: no mutated control")
        if not any(config.stem.startswith(f"{model}_Reach") for config in configs):
            problems.append(f"{model}: no positive control (_Reach) against a vacuous pass")

    print(f"{'configuration':58} {'expect':24} {'result':24} {'distinct':>9} {'generated':>10} {'depth':>5} {'secs':>6}")
    jobs = []
    for config in configs:
        model = config.stem.split("_")[0]
        if model not in models:
            problems.append(f"{config.name}: missing {model}.tla")
            continue
        first = config.read_text(encoding="utf-8").partition("\n")[0]
        match = EXPECT.match(first)
        if not match:
            problems.append(f"{config.name}: first line must be `\\* expect: <result>`")
            continue
        expected = match.group(1)
        if (config.stem == model) != (expected == "ok"):
            problems.append(f"{config.name}: only the base configuration must expect ok")
            continue
        jobs.append((config, model, expected))

    def check(job):
        config, model, expected = job
        started = time.monotonic()
        try:
            run = subprocess.run(
                ["node", str(cli), "-config", config.name, f"{model}.tla"],
                cwd=FORMAL,
                capture_output=True,
                text=True,
                timeout=LIMIT_SECONDS,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return None, f"{config.name}: no verdict within {LIMIT_SECONDS} s"
        seconds = time.monotonic() - started
        try:
            result = json.loads(run.stdout)
        except json.JSONDecodeError:
            result = {}
        if not isinstance(result, dict):
            result = {}
        status = result.get("status", "?")
        name = result.get("name")
        shown = f"{status}:{name}" if name else status
        row = (
            f"{config.name:58} {expected:24} {shown:24} {result.get('distinct', '-'):>9} "
            f"{result.get('generated', '-'):>10} {result.get('depth', '-'):>5} {seconds:6.1f}"
        )
        if expected == "ok":
            passed = run.returncode == 0 and status == "ok"
        else:
            passed = run.returncode == INVARIANT_EXIT and status in ("invariant", "invariant-init") and name == expected
        if passed:
            return row, None
        detail = result.get("message") or run.stderr.strip()
        return row, f"{config.name}: expected {expected}, got {shown} (exit {run.returncode}) {detail}"

    # Each Node process owns a WebAssembly instance. Bound concurrency and print in file order.
    with ThreadPoolExecutor(max_workers=4) as pool:
        for row, problem in pool.map(check, jobs):
            if row:
                print(row)
            if problem:
                problems.append(problem)
    if problems:
        for problem in problems:
            print(f"FAIL {problem}", file=sys.stderr)
        return 1
    print(f"all {len(configs)} configurations of {len(models)} models gave their expected result")
    return 0


if __name__ == "__main__":
    sys.exit(main())
