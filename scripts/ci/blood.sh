#!/usr/bin/env bash
# Run on an ephemeral Apple Silicon runner without installing a global toolchain.
set -euo pipefail
[[ "$(uname -sm)" == "Darwin arm64" ]]
work="$(mktemp -d "${RUNNER_TEMP:?}/devtrim-blood.XXXXXXXX")"
version=0.0.26
archive="blood-$version-macos-arm64.tar.gz"
digest=d057a989731a975d68da322a5cee546b72dff5a0553ae9a7df0bf3cdbe2bf028
mkdir "$work/toolchain" "$work/home"
(
  cd "$work"
  curl --proto '=https' --proto-redir '=https' --fail --silent --show-error --location \
    --retry 3 --output "$archive" \
    "https://github.com/anomalyco/blood/releases/download/v$version/$archive"
  printf '%s  %s\n' "$digest" "$archive" | shasum -a 256 -c -
  tar -xzf "$archive" -C toolchain
)
export HOME="$work/home" PATH="$work/toolchain:$PATH"
./init.sh release
for binary in target/blood/release/{devtrim,devtrim-desktop}; do
  file "$binary"
  lipo -verify_arch arm64 "$binary"
  otool -l "$binary" | grep -A 5 LC_BUILD_VERSION
done
