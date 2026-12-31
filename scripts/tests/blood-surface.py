"""Compare the current Rust and Blood builds in CI, separately from release parity."""

import argparse
import hashlib
import json
from pathlib import Path
import runpy
import tempfile


FEATURES = runpy.run_path(str(Path(__file__).with_name("blood-features.py")))
COMMON = FEATURES["COMMON"]


def compare(binaries, home, command, data=b""):
    before = COMMON["snapshot"](home)
    streams = []
    for role, binary in zip(("Rust", "Blood"), binaries, strict=True):
        code, out, err = COMMON["run"](binary, command, home, data=data)
        if COMMON["snapshot"](home) != before:
            raise SystemExit(f"{role} changed the fixture during {command}")
        if code or not out or err:
            raise SystemExit(f"{role} failed {command} (exit {code}, stdout {len(out)}, stderr {len(err)} bytes)")
        streams.append(out)
    rust, blood = streams
    if rust != blood:
        offset = next((i for i, (a, b) in enumerate(zip(rust, blood)) if a != b), min(len(rust), len(blood)))
        line = rust.count(b"\n", 0, offset) + 1
        raise SystemExit(f"Rust and Blood differ for {command} at stdout line {line}, byte {offset}")
    return rust


def check_cli(binaries, home):
    root = compare(binaries, home, "--help").decode()
    commands = root.split("Commands:\n", 1)[1].split("\n\n", 1)[0]
    names = [row.split()[0] for row in commands.splitlines()]
    if sorted(names) != sorted([*COMMON["COMMANDS"], "help"]):
        raise SystemExit("Update the command coverage in blood-parity.py to match Rust --help")
    for command in COMMON["COMMANDS"]:
        out = compare(binaries, home, f"{command} --help")
        compare(binaries, home, f"help {command}")
        if command == "clean":
            targets = ", ".join(["all", *COMMON["CATEGORIES"]])
            if f"[possible values: {targets}]" not in out.decode():
                raise SystemExit("Update the clean categories in blood-parity.py to match Rust")
    for command in ("-h", "help", "skill", "completions bash", "completions zsh", "completions fish",
                    "history --limit 1", "--json history --limit 1", "history --limit 1 --json"):
        out = compare(binaries, home, command)
        if "--json" in command and not COMMON["witnessed"]("history", json.loads(out), home):
            raise SystemExit(f"{command} did not return the journal fixture")


def check_mcp(binaries, home):
    # Never submit a live apply, even when checking opt-in capability reporting.
    data = FEATURES["tool_frames"]([("apply", dict(operation="artifacts", dry_run=True)), ("apply", {})])
    expected = sorted({name for name, _ in FEATURES["calls"]()})
    for mode in ("mcp", "mcp --structured-only", "mcp --allow-apply", "mcp --allow-apply --structured-only"):
        replies = [json.loads(line) for line in compare(binaries, home, mode, data).splitlines()]
        if [reply["id"] for reply in replies] != [0, 1, 2]:
            raise SystemExit(f"{mode} returned incomplete or reordered replies")
        listing, preview, failure = (reply["result"] for reply in replies)
        if sorted(tool["name"] for tool in listing["tools"]) != expected:
            raise SystemExit("Update the tool coverage in blood-features.py to match Rust tools/list")
        payload = preview["structuredContent"]
        enabled = "--allow-apply" in mode
        if (preview["isError"] or payload["dry_run"] is not True or payload["applied"] is not False
                or payload["allow_apply_enabled"] is not enabled or payload["eligible_for_mcp_apply"] is not enabled
                or bool(preview["content"]) != ("--structured-only" not in mode)
                or not failure["isError"] or not failure["content"][0]["text"]):
            raise SystemExit(f"Unexpected dry run, authorization or content in {mode}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rust", type=Path)
    parser.add_argument("blood", type=Path)
    args = parser.parse_args()
    binaries = [path.resolve(strict=True) for path in (args.rust, args.blood)]
    if len({hashlib.sha256(path.read_bytes()).digest() for path in binaries}) != 2:
        parser.error("Rust and Blood must be distinct executables")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-surface-") as folder:
        home = Path(folder)
        COMMON["seed"](home, "history")
        check_cli(binaries, home)
        check_mcp(binaries, home)
    print("Rust and Blood CLI help, completions, history and four MCP modes matched")


if __name__ == "__main__":
    main()
