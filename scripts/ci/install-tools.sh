#!/usr/bin/env bash
# Unpack the pinned gate tools for the ubuntu-24.04 x86_64 runner and print the directory
# holding each, one per line, for GITHUB_PATH. The one place that names a tool's version and
# SHA-256: each row is
#   tool | repository | release tag | asset | SHA-256 | folder in the archive | version output
set -euo pipefail

root=${1:?usage: scripts/ci/install-tools.sh <directory>}
[[ "$(uname -sm)" == "Linux x86_64" ]] || {
  echo "ERROR: the pinned tool assets are for Linux x86_64" >&2
  exit 1
}

tools='
actionlint|rhysd/actionlint|v1.7.12|actionlint_1.7.12_linux_amd64.tar.gz|8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8|.|1.7.12
ast-grep|ast-grep/ast-grep|0.51.4|app-x86_64-unknown-linux-gnu.zip|d45e3e09868fe7feda84a8d3ea507529c651b5a251e4a39b628a4030180b02e1|.|ast-grep 0.51.4
cargo-audit|rustsec/rustsec|cargo-audit/v0.23.0|cargo-audit-x86_64-unknown-linux-gnu-v0.23.0.tgz|b77993532b253fcbf550996d7716465ec3d734d4e74e7f87bfb65a19add0fb59|cargo-audit-x86_64-unknown-linux-gnu-v0.23.0|cargo-audit 0.23.0
gitleaks|gitleaks/gitleaks|v8.30.1|gitleaks_8.30.1_linux_x64.tar.gz|551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb|.|8.30.1
shellcheck|koalaman/shellcheck|v0.12.0|shellcheck-v0.12.0.linux.x86_64.tar.gz|11b3672390576d2dc9d7172d52d51a90f917100b07e0f840a1a96bcc6bc9294e|shellcheck-v0.12.0|version: 0.12.0
trufflehog|trufflesecurity/trufflehog|v3.100.2|trufflehog_3.100.2_linux_amd64.tar.gz|95768c11ecada399e88df145e9ea00fee3a83f473a63498892b492b168b06ee6|.|trufflehog 3.100.2
'

install_tool() {
  mkdir -p "$unpacked"
  gh release download "$tag" -R "$repository" --pattern "$asset" --dir "$unpacked"
  # Nothing is unpacked, let alone run, before its bytes match the pin.
  printf '%s  %s\n' "$sha256" "$unpacked/$asset" | sha256sum --check --quiet - >&2
  case "$asset" in
    *.zip) unzip -q "$unpacked/$asset" -d "$unpacked" ;;
    *) tar -xzf "$unpacked/$asset" -C "$unpacked" ;;
  esac
  # gitleaks and cargo-audit take their own subcommand; every other tool takes `--version`.
  argument=--version
  [[ "$tool" != gitleaks ]] || argument=version
  reported=$("$directory/$tool" "$argument" 2>&1)
  grep -Fxq -- "$version" <<<"$reported" || {
    echo "ERROR: $tool must report '$version', got: $reported" >&2
    exit 1
  }
}

# Each background job inherits its row and writes to its own directory.
directories=()
pids=()
while IFS='|' read -r tool repository tag asset sha256 folder version; do
  [[ -n "$tool" ]] || continue
  unpacked="$root/$tool"
  directory="$unpacked/$folder"
  install_tool >&2 &
  pids+=("$!")
  directories+=("$directory")
done <<<"$tools"

# Reap every download before publishing paths, even when one fails.
status=0
for pid in "${pids[@]}"; do
  wait "$pid" || status=$?
done
((status == 0)) || exit "$status"

# A clean secret scan means nothing until the scanner is shown to detect one.
"$(dirname "${BASH_SOURCE[0]}")/../tests/gitleaks-positive-control.sh" "$root/gitleaks/gitleaks" >&2
printf '%s\n' "${directories[@]}"
