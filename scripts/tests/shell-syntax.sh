#!/usr/bin/env bash
# Parse every tracked shell script and Git hook with the shell its first line names.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

checked=0
while IFS= read -r -d '' script; do
  IFS= read -r shebang < "$script"
  case "$shebang" in
    '#!/usr/bin/env bash' | '#!/bin/bash') bash -n "$script" ;;
    '#!/bin/sh') sh -n "$script" ;;
    *)
      echo "ERROR: $script starts with no known shell: $shebang" >&2
      exit 1
      ;;
  esac
  checked=$((checked + 1))
done < <(git ls-files -z -- '*.sh' .githooks)
[[ "$checked" -gt 0 ]] || { echo "ERROR: no tracked shell script found" >&2; exit 1; }
echo "shell syntax: $checked scripts parse"
