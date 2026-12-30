#!/usr/bin/env bash
# Reproduce the Blood build with the pinned compiler already on PATH.
set -euo pipefail
cd "$(dirname "$0")"
export BLOOD_TOOLCHAIN=local
case "$(blood --version)" in
  "blood 0.0.26 "*) ;;
  *) echo "Install Blood 0.0.26 before running this build." >&2; exit 1 ;;
esac

mode=--dev
case "${1:-dev}" in
  dev) ;;
  release) mode=--release ;;
  *) echo "usage: ./init.sh [dev|release]" >&2; exit 2 ;;
esac

output="$PWD/target/blood/${1:-dev}"
mkdir -p "$output"
blood pkg fetch
export BLOOD_OFFLINE=1
blood check --frozen
blood lint --frozen
blood build devtrim_cli.main "$mode" --frozen -o "$output/devtrim"
python3 -B scripts/tests/blood.py "$output/devtrim"
python3 -B scripts/tests/blood-status.py "$output/devtrim"
blood build devtrim_desktop.main "$mode" --frozen -o "$output/devtrim-desktop"
printf 'Built CLI and Desktop in %s\n' "$output"
