#!/usr/bin/env bash
# Fail when a gate left the checkout changed: what ships must be what was tagged.
set -euo pipefail

changes=$(git -c core.fsmonitor=false status --porcelain=v1 --untracked-files=all --ignore-submodules=all)
[[ -z "$changes" ]] || {
  printf 'ERROR: the gates changed the checkout\n%s\n' "$changes" >&2
  exit 1
}
