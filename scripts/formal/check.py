#!/usr/bin/env python3
"""Run every TLA+ model in formal/ with everystate's WebAssembly build.

Usage: python3 -B scripts/formal/check.py <everystate package directory>
       (or set EVERYSTATE_PKG)

Each formal/<Model>*.cfg starts with a line `\\* expect: <result>`:
`ok` for the configuration of the code as written, or the name of the invariant a
mutated control (`_Mutant*`), a documented limit (`_Limit*`) or a positive
control (`_Reach*`: the code's configuration reaches the action the safety
invariants restrict) must violate. The run fails when the pinned WebAssembly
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
from pathlib import Path

WASM_SHA256 = "5a284162f2581c4838a38ffd40826ae2a7a15acb0b4422be5887f9ad40c7304d"
LIMIT_SECONDS = 120
FORMAL = Path(__file__).resolve().parents[2] / "formal"
EXPECT = re.compile(r"^\\\* expect: (\S+)\s*$")
# cli.mjs maps everystate's statuses onto the native exit codes.
INVARIANT_EXIT = 12


def fail(message: str) -> None:
    print(f"check.py: {message}", file=sys.stderr)
    sys.exit(1)


def main() -> int:
    package = Path(sys.argv[1] if len(sys.argv) > 1 else os.environ.get("EVERYSTATE_PKG", ""))
    if not str(package) or not package.is_dir():
        fail("usage: check.py <everystate package directory> (or EVERYSTATE_PKG)")
    wasm = package / "wasm" / "everystate.wasm"
    cli = package / "wasm" / "cli.mjs"
    digest = hashlib.sha256(wasm.read_bytes()).hexdigest()
    if digest != WASM_SHA256:
        fail(f"{wasm} has sha256 {digest}, expected {WASM_SHA256}")
    print(f"everystate wasm sha256 {digest} (pinned)")

    configs = sorted(FORMAL.glob("*.cfg"))
    models = sorted({config.stem.split("_")[0] for config in configs})
    problems = []
    for model in models:
        if not (FORMAL / f"{model}.cfg").exists():
            problems.append(f"{model}: no {model}.cfg for the code as written")
        if not any(config.stem.startswith(f"{model}_Mutant") for config in configs):
            problems.append(f"{model}: no mutated control")
        if not any(config.stem.startswith(f"{model}_Reach") for config in configs):
            problems.append(f"{model}: no positive control (_Reach) against a vacuous pass")

    print(f"{'configuration':58} {'expect':24} {'result':24} {'distinct':>9} {'generated':>10} {'depth':>5} {'secs':>6}")
    for config in configs:
        model = config.stem.split("_")[0]
        first = config.read_text(encoding="utf-8").splitlines()[0]
        match = EXPECT.match(first)
        if not match:
            problems.append(f"{config.name}: first line must be `\\* expect: <result>`")
            continue
        expected = match.group(1)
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
            problems.append(f"{config.name}: no verdict within {LIMIT_SECONDS} s")
            continue
        seconds = time.monotonic() - started
        lines = run.stdout.strip().splitlines()
        try:
            result = json.loads(lines[-1]) if lines else {}
        except json.JSONDecodeError:
            result = {}
        status = result.get("status", "?")
        name = result.get("name")
        shown = f"{status}:{name}" if name else status
        print(
            f"{config.name:58} {expected:24} {shown:24} {result.get('distinct', '-'):>9} "
            f"{result.get('generated', '-'):>10} {result.get('depth', '-'):>5} {seconds:6.1f}"
        )
        if expected == "ok":
            if run.returncode != 0 or status != "ok":
                problems.append(f"{config.name}: expected ok, got {shown} (exit {run.returncode}) {run.stderr.strip()} {result.get('message') or ''}")
        elif run.returncode != INVARIANT_EXIT or status not in ("invariant", "invariant-init") or name != expected:
            problems.append(f"{config.name}: expected {expected} to be violated, got {shown} (exit {run.returncode}) {result.get('message') or ''}")
    if problems:
        for problem in problems:
            print(f"FAIL {problem}", file=sys.stderr)
        return 1
    print(f"all {len(configs)} configurations of {len(models)} models gave their expected result")
    return 0


if __name__ == "__main__":
    sys.exit(main())
