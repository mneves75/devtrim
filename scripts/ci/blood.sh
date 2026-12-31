#!/usr/bin/env bash
# Run on an ephemeral Apple Silicon runner without installing a global toolchain.
set -euo pipefail
[[ "$(uname -sm)" == "Darwin arm64" ]]
case "${1:-build}" in
  build|--package-only|--verify-minimum) ;;
  *) echo "usage: bash scripts/ci/blood.sh [--package-only|--verify-minimum]" >&2; exit 2 ;;
esac
work="$(mktemp -d "${RUNNER_TEMP:?}/devtrim-blood.XXXXXXXX")"
mkdir "$work/home"
if [[ "${1:-build}" == build ]]; then
  BLOOD_TEST_INSTALL_PARENT="$(mktemp -d "$HOME/devtrim-pair.XXXXXXXX")"
  export BLOOD_TEST_INSTALL_PARENT
  trap 'rmdir "$BLOOD_TEST_INSTALL_PARENT"' EXIT
fi
export HOME="$work/home"
preview=0.29.0-alpha.20
name="devtrim-blood-$preview-macos-arm64"

verify_preview() {
  local desktop locale png code
  local out="$1"
  local archive="$out/$name.zip"
  [[ -f "$archive" && -f "$out/SHA256SUMS.txt" ]]
  [[ "$(cd "$out" && shasum -a 256 "$name.zip")" == "$(cat "$out/SHA256SUMS.txt")" ]]
  ditto -x -k "$archive" "$work/extracted"
  codesign --verify --strict "$work/extracted/$name/devtrim Blood.app"
  [[ "$("$work/extracted/$name/devtrim-blood" --version)" == "devtrim $preview" ]]
  desktop="$work/extracted/$name/devtrim Blood.app/Contents/MacOS/devtrim-desktop"
  cmp "$work/extracted/$name/devtrim-blood" "${desktop%/*}/devtrim"
  [[ "$("${desktop%/*}/devtrim" --version)" == "devtrim $preview" ]]
  if xcrun swift -e 'import Metal; import Darwin; exit(MTLCreateSystemDefaultDevice() == nil ? 77 : 0)'; then
    for locale in en_US pt_BR; do
      png="$out/$locale.png"
      LC_ALL="$locale.UTF-8" python3 -B - "$desktop" "$png" <<'PY'
import os
import subprocess
import sys
from pathlib import Path
tools = Path.home() / "empty-bin"
tools.mkdir(mode=0o700, exist_ok=True)
subprocess.run([sys.argv[1], "--headless-render", sys.argv[2], "--frames", "4"],
               env=dict(HOME=str(Path.home()), PATH=str(tools), LC_ALL=os.environ["LC_ALL"], TMPDIR=os.environ["HOME"]),
               stdin=subprocess.DEVNULL, timeout=40, check=True)
PY
      sips -g pixelWidth -g pixelHeight "$png"
      test -s "$png"
    done
    if cmp -s "$out/en_US.png" "$out/pt_BR.png"; then
      echo "The two Desktop locales produced identical screenshots." >&2
      exit 1
    fi
  else
    code=$?
    [[ "$code" == 77 ]] || exit "$code"
    echo "::warning::No Metal device on this runner. Desktop rendering remains unverified."
  fi
}

if [[ "${1:-build}" == --verify-minimum ]]; then
  sw_vers
  [[ "$(sw_vers -productVersion)" == 15.* ]]
  verify_preview "$RUNNER_TEMP/blood-preview"
  cli="$work/extracted/$name/devtrim-blood"
  python3 -B scripts/tests/blood-install.py "$cli"
  python3 -B scripts/tests/blood-apply.py "$cli"
  python3 -B scripts/tests/blood-status.py "$cli"
  exit 0
fi

if [[ "${1:-build}" == build ]]; then
  # Project approval invokes the system Git with a clean environment.
  # The version on the runner's PATH can be a different installation.
  if ! /usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/bin/git --no-lazy-fetch --version; then
    /usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/bin/git --version
    echo 'Blood project reviews require /usr/bin/git with --no-lazy-fetch.' >&2
    exit 1
  fi
  version=0.0.27
  archive="blood-$version-macos-arm64.tar.gz"
  digest=cc95dee3f8a31e936fe7514a99278d6b0498cbb72079a117b37cb08515e1ce2a
  mkdir "$work/toolchain"
  (
    cd "$work"
    curl --proto '=https' --proto-redir '=https' --fail --silent --show-error --location \
      --retry 3 --output "$archive" \
      "https://github.com/anomalyco/blood/releases/download/v$version/$archive"
    printf '%s  %s\n' "$digest" "$archive" | shasum -a 256 -c -
    tar -xzf "$archive" -C toolchain
  )
  export PATH="$work/toolchain:$PATH"
  ./init.sh release
  python3 -B scripts/tests/blood-surface.py \
    target/aarch64-apple-darwin/release/devtrim target/blood/release/devtrim
  bash scripts/tests/blood-foundation.sh
fi
minimum_os=15.0
for binary in target/blood/release/{devtrim,devtrim-desktop}; do
  file "$binary"
  lipo "$binary" -verify_arch arm64
  actual="$(otool -l "$binary" | awk '$1 == "minos" {print $2}')"
  if [[ "$actual" != "$minimum_os" ]]; then
    echo "$binary requires macOS ${actual:-unknown}, expected $minimum_os" >&2
    exit 1
  fi
  echo "$binary minimum macOS $actual"
done

# A separate name keeps the development build out of the stable CLI's path.
bundle="$work/$name"
app="$bundle/devtrim Blood.app"
mkdir -p "$app/Contents/MacOS" target/blood/preview
install -m 755 target/blood/release/devtrim "$bundle/devtrim-blood"
install -m 755 target/blood/release/devtrim "$app/Contents/MacOS/devtrim"
install -m 755 target/blood/release/devtrim-desktop "$app/Contents/MacOS/devtrim-desktop"
cp LICENSE docs/blood.md "$bundle/"
plist="$app/Contents/Info.plist"
plutil -create xml1 "$plist"
plutil -insert CFBundleName -string "devtrim Blood" "$plist"
plutil -insert CFBundleIdentifier -string "com.mneves75.devtrim.blood.preview" "$plist"
plutil -insert CFBundlePackageType -string APPL "$plist"
plutil -insert CFBundleExecutable -string devtrim-desktop "$plist"
plutil -insert CFBundleShortVersionString -string "${preview%%-*}" "$plist"
plutil -insert CFBundleVersion -string "1" "$plist"
plutil -insert LSMinimumSystemVersion -string "$minimum_os" "$plist"
plutil -lint "$plist"
codesign --force --sign - "$app"
out="$PWD/target/blood/preview"
ditto -c -k --keepParent "$bundle" "$out/$name.zip"
(
  cd "$out"
  shasum -a 256 "$name.zip" > SHA256SUMS.txt
  shasum -a 256 -c SHA256SUMS.txt
)
verify_preview "$out"
