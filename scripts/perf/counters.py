#!/usr/bin/env python3
"""Load-independent cost of devtrim commands over an isolated corpus home.

Wall time on a shared, overloaded Mac measures the neighbours, not devtrim, so
this harness reports what the neighbours cannot move much:

- instructions retired by devtrim's own process (`/usr/bin/time -l`; Apple
  Silicon counts the process alone, never its children),
- CPU seconds, user plus system, of devtrim and every child it reaped,
- peak memory footprint,
- the subprocesses each command starts, counted through logging shims in a
  separate pass so the shims never enter the CPU figures.

Wall time is printed too, labelled indicative, beside the load average. Every
run's stdout must be byte-identical to the first, and a baseline and candidate
compared with `--compare` must print the same bytes, or the harness refuses.

usage: counters.py <corpus-home> <binary> [--compare <binary>] [--runs N]
                   [--command "scan --json"]... [--json OUT]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

DEFAULT_COMMANDS = [
    "--version",
    "scan --json",
    "purge --json",
    "largest --json",
    "worktrees --json",
    "clean caches --json",
]
FIELDS = {
    "instructions": re.compile(r"^\s*(\d+)\s+instructions retired$"),
    "cycles": re.compile(r"^\s*(\d+)\s+cycles elapsed$"),
    "peak_bytes": re.compile(r"^\s*(\d+)\s+peak memory footprint$"),
}
TIMES = re.compile(r"^\s*([\d.]+) real\s+([\d.]+) user\s+([\d.]+) sys$")


def environment(corpus: Path, path: Path) -> dict[str, str]:
    return {"HOME": str(corpus), "PATH": str(path), "NO_COLOR": "1", "LANG": "C"}


def run_once(binary: Path, argv: list[str], corpus: Path) -> tuple[bytes, dict]:
    with tempfile.NamedTemporaryFile(prefix="devtrim-counters-") as report:
        result = subprocess.run(
            ["/usr/bin/time", "-l", "-o", report.name, str(binary), *argv],
            env=environment(corpus, corpus / "bin"),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
        )
        text = Path(report.name).read_text(encoding="utf-8")
    sample: dict = {"exit": result.returncode}
    for line in text.splitlines():
        if match := TIMES.match(line):
            sample["wall_s"] = float(match.group(1))
            sample["cpu_s"] = float(match.group(2)) + float(match.group(3))
        for key, pattern in FIELDS.items():
            if match := pattern.match(line):
                sample[key] = int(match.group(1))
    missing = {"wall_s", "cpu_s", *FIELDS} - sample.keys()
    if missing:
        raise SystemExit(f"/usr/bin/time -l reported no {sorted(missing)} for {argv}")
    return result.stdout, sample


def count_spawns(binary: Path, argv: list[str], corpus: Path) -> dict[str, int]:
    """One run with every program in the corpus PATH behind a logging shim."""
    with tempfile.TemporaryDirectory(prefix="devtrim-shims-") as scratch:
        shims = Path(scratch) / "bin"
        shims.mkdir()
        log = Path(scratch) / "spawns.log"
        log.touch()
        for program in sorted((corpus / "bin").iterdir()):
            real = program.resolve()
            shim = shims / program.name
            shim.write_text(
                "#!/bin/sh\n"
                f"printf '%s\\n' {shlex.quote(program.name)} >> {shlex.quote(str(log))}\n"
                f"exec {shlex.quote(str(real))} \"$@\"\n",
                encoding="utf-8",
            )
            shim.chmod(0o755)
        subprocess.run(
            [str(binary), *argv],
            env=environment(corpus, shims),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        counts: dict[str, int] = {}
        for name in log.read_text(encoding="utf-8").split():
            counts[name] = counts.get(name, 0) + 1
    return counts


def measure(binary: Path, command: str, corpus: Path, runs: int) -> tuple[str, dict]:
    argv = shlex.split(command)
    first, _ = run_once(binary, argv, corpus)  # warm the page cache
    samples = []
    for _ in range(runs):
        output, sample = run_once(binary, argv, corpus)
        if output != first:
            raise SystemExit(f"refusing: {binary} {command} printed different bytes between runs")
        samples.append(sample)
    exits = {sample["exit"] for sample in samples}
    if len(exits) != 1:
        raise SystemExit(f"refusing: {binary} {command} exited {sorted(exits)}")
    if "--json" in argv:
        # A byte-stable error envelope would pass every other check, so a timed
        # command must have succeeded and judged something.
        document = json.loads(first)
        if exits != {0} or document.get("errors") or not document.get("operation"):
            raise SystemExit(f"refusing: {binary} {command} is not a clean report: exit {exits}, errors {document.get('errors')}")
    spawns = count_spawns(binary, argv, corpus)
    summary = {
        "exit": exits.pop(),
        "runs": runs,
        "stdout_sha256": hashlib.sha256(first).hexdigest(),
        "stdout_bytes": len(first),
        "spawns_total": sum(spawns.values()),
        "spawns": spawns,
    }
    for key in ("instructions", "cycles", "peak_bytes", "cpu_s", "wall_s"):
        values = [sample[key] for sample in samples]
        summary[key] = statistics.median(values)
        summary[f"{key}_min"] = min(values)
        summary[f"{key}_max"] = max(values)
    return summary["stdout_sha256"], summary


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("corpus", type=Path)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--compare", type=Path)
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--command", action="append")
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    corpus = args.corpus.resolve()
    if corpus == Path.home().resolve() or not (corpus / "dev").is_dir() or not (corpus / "bin").is_dir():
        raise SystemExit("corpus must be a home built by scripts/perf/corpus.sh, never the real home")
    if not 1 <= args.runs <= 999:
        raise SystemExit("--runs must be 1..999")
    if shutil.which("/usr/bin/time") is None:
        raise SystemExit("/usr/bin/time is required")
    binaries = [args.binary.resolve()] + ([args.compare.resolve()] if args.compare else [])
    commands = args.command or DEFAULT_COMMANDS
    report: dict = {
        "corpus": str(corpus),
        "loadavg_before": os.getloadavg(),
        "ncpu": os.cpu_count(),
        "binaries": [str(binary) for binary in binaries],
        "results": {},
    }
    for command in commands:
        digests = set()
        for binary in binaries:
            digest, summary = measure(binary, command, corpus, args.runs)
            digests.add(digest)
            report["results"].setdefault(command, {})[str(binary)] = summary
        if len(digests) != 1:
            raise SystemExit(f"refusing comparison: `{command}` output differs between binaries")
    report["loadavg_after"] = os.getloadavg()
    text = json.dumps(report, indent=2, sort_keys=True)
    if args.json:
        if args.json.exists():
            raise SystemExit(f"refusing to overwrite {args.json}")
        args.json.write_text(text + "\n", encoding="utf-8")
    header = f"{'command':<22} {'binary':<14} {'instr(self)':>14} {'cpu_s(+kids)':>12} {'peak_MiB':>9} {'spawns':>7} {'wall_s*':>8}"
    print(header)
    for command, by_binary in report["results"].items():
        for binary, summary in by_binary.items():
            print(
                f"{command:<22} {Path(binary).name:<14} {summary['instructions']:>14,.0f} "
                f"{summary['cpu_s']:>12.3f} {summary['peak_bytes'] / 2**20:>9.1f} "
                f"{summary['spawns_total']:>7} {summary['wall_s']:>8.2f}"
            )
    print(f"* wall time is indicative only; load {report['loadavg_before']} -> {report['loadavg_after']} on {report['ncpu']} CPUs")
    return 0


if __name__ == "__main__":
    sys.exit(main())
