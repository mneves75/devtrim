#!/usr/bin/env bash
# This probe uses the OS Trash API. Never run it on a developer's account.
set -euo pipefail
if [[ ${GITHUB_ACTIONS:-} != true || ${DEVTRIM_RUNNER_ENVIRONMENT:-} != github-hosted ||
      ${RUNNER_OS:-} != macOS || ${RUNNER_ARCH:-} != ARM64 || $EUID == 0 ||
      ! -x /usr/bin/sandbox-exec || $(uname -sm) != 'Darwin arm64' ]]; then
  echo 'Foundation control requires a disposable GitHub-hosted Apple Silicon VM' >&2
  exit 1
fi
umask 077
base="$(mktemp -d /private/tmp/devtrim-foundation.XXXXXXXX)"
volume="$base/volume"
mkdir "$volume" "$base/profile"
: > "$base/guard"
export HOME="$base/profile" TMPDIR="$base/profile"
# No recursive removal. A failed detach leaves the image to VM teardown.
attached=false
cleanup() {
  export HOME="$base/profile" TMPDIR="$base/profile"
  if [[ $attached == true ]]; then
    /usr/bin/hdiutil detach -quiet "$volume" || exit 1
  fi
  /bin/rm -f "$base/probe" "$base/test.dmg" "$base/guard"
}
trap cleanup EXIT
/usr/bin/clang -Wall -Wextra -Werror scripts/tests/blood-foundation.c blood/volume.c \
  -framework Foundation -lobjc -o "$base/probe"
/usr/bin/hdiutil create -quiet -size 128m -fs APFS -uid "$EUID" -gid "$(id -g)" \
  -mode 0700 -volname devtrim-fixture "$base/test.dmg"
/usr/bin/hdiutil attach -quiet -nobrowse -noautoopen -owners on -mountpoint "$volume" "$base/test.dmg"
attached=true
# A redirected HOME alone cannot redirect NSFileManager. Isolate file writes
# in the kernel and refuse access to any account's .Trash, including reads.
export HOME="$volume/profile" TMPDIR="$volume/tmp"
/usr/bin/sandbox-exec -D "VOLUME=$volume" -p '
(version 1)
(allow default)
(deny file-write* (require-not (subpath (param "VOLUME"))))
(deny file-read* (regex #"/[.]Trash(/|$)"))
' "$base/probe" "$volume"
