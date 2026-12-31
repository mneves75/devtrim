#!/usr/bin/env bash
# Reproduce the Blood build with the pinned compiler already on PATH.
set -euo pipefail
cd "$(dirname "$0")"
export BLOOD_TOOLCHAIN=local
case "$(blood --version)" in
  "blood 0.0.27 "*) ;;
  *) echo "Install Blood 0.0.27 before running this build." >&2; exit 1 ;;
esac

mode=--dev
case "${1:-dev}" in
  dev) ;;
  release) mode=--release ;;
  *) echo "usage: ./init.sh [dev|release]" >&2; exit 2 ;;
esac

output="$PWD/target/blood/${1:-dev}"
python3 -B scripts/blood-skill.py --check
python3 -B scripts/blood-dashboard.py --check
mkdir -p "$output"
blood pkg fetch
export BLOOD_OFFLINE=1
blood check --frozen
blood lint --frozen
blood build devtrim_cli.main "$mode" --frozen -o "$output/devtrim"
python3 -B scripts/tests/blood.py "$output/devtrim"
python3 -B scripts/tests/blood-interaction.py "$output/devtrim"
python3 -B scripts/tests/blood-apply.py "$output/devtrim"
python3 -B scripts/tests/blood-status.py "$output/devtrim"
python3 -B scripts/tests/blood-install.py "$output/devtrim"
if [[ "$(uname -s)" == Darwin ]]; then
  clang -Wall -Wextra -Werror scripts/tests/blood-trash.c blood/volume.c \
    -framework Foundation -lobjc -o "$output/blood-trash-test"
  "$output/blood-trash-test"
  clang -Wall -Wextra -Werror -fobjc-arc scripts/tests/blood-menu.m -framework AppKit -o "$output/blood-menu-test"
  "$output/blood-menu-test" --headless-daemon
  python3 -B scripts/tests/blood-guarded.py
  python3 -B scripts/tests/blood-history-guard.py
  python3 -B scripts/tests/blood-codex-guard.py
  python3 -B scripts/tests/blood-simulator.py
  python3 -B scripts/tests/blood-docker.py
  python3 -B scripts/tests/blood-buildx.py
  blood build devtrim_desktop.main "$mode" --frozen -o "$output/devtrim-desktop"
  python3 -B scripts/tests/blood-desktop.py
  if [[ -n "${BLOOD_TEST_INSTALL_PARENT:-}" ]]; then
    python3 -B scripts/tests/blood-desktop-worker.py --install-parent "$BLOOD_TEST_INSTALL_PARENT"
  fi
fi
printf 'Built and checked %s\n' "$output"
