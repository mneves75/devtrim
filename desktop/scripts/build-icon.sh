#!/usr/bin/env bash
# Compile the layered app icon (assets/AppIcon.icon, an Icon Composer document)
# into the two files the bundle carries: Assets.car, which macOS 26 and later
# render as Liquid Glass in every appearance, and AppIcon.icns, the flat image
# earlier systems read. Needs Xcode 26 or later for actool; the outputs are
# committed under assets/compiled so that bundling the app does not.
set -euo pipefail

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
assets_dir=$(cd "$script_dir/../assets" && pwd)
out_dir="$assets_dir/compiled"

work=$(mktemp -d)
cleanup() { rm -rf "$work"; }
trap cleanup EXIT

xcrun actool "$assets_dir/AppIcon.icon" \
  --compile "$work" \
  --platform macosx \
  --minimum-deployment-target 14.0 \
  --app-icon AppIcon \
  --output-partial-info-plist "$work/partial.plist" \
  --output-format human-readable-text \
  --errors --warnings

for name in Assets.car AppIcon.icns; do
  [[ -s "$work/$name" ]] || { echo "actool did not produce $name" >&2; exit 1; }
done
mkdir -p "$out_dir"
cp "$work/Assets.car" "$work/AppIcon.icns" "$out_dir/"
echo "Compiled $out_dir/Assets.car and $out_dir/AppIcon.icns"
