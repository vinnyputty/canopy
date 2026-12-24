#!/bin/bash
# Checks the app at $1, the last line that `bazel run //:package` printed.
set -euo pipefail
cd "$(dirname "$0")"
fail() {
  echo "$1" >&2
  exit 1
}
if [[ $(uname -s) == Darwin ]]; then
  app="$PWD/target/Canopy.app"
  [[ ${1:-} == "$app" ]] || fail "Expected $app, got: ${1:-}"
  value() { plutil -extract "$1" raw "$app/Contents/Info.plist"; }
  [[ $(value CFBundleName) == Canopy ]] || fail "The app is called $(value CFBundleName)"
  [[ $(value CFBundleIdentifier) == app.canopy.native ]] || fail "The bundle ID is $(value CFBundleIdentifier)"
  cmp "$app/Contents/Resources/$(value CFBundleIconFile).icns" ../assets/branding/icon.icns
  codesign --verify --deep --strict "$app"
else
  app="$PWD/target/canopy"
  [[ ${1:-} == "$app/bin/canopy" ]] || fail "Expected $app/bin/canopy, got: ${1:-}"
  [[ -x $1 ]] || fail "$1 can't be started"
  launcher="$app/share/applications/app.canopy.native.desktop"
  grep -qx 'Name=Canopy' "$launcher" || fail "The launcher has another name"
  grep -qxF "Exec=\"$1\"" "$launcher" || fail "The launcher opens something else"
  cmp "$app/share/icons/hicolor/512x512/apps/$(sed -n 's/^Icon=//p' "$launcher").png" ../assets/branding/icons/512x512.png
fi
[[ ! -e "target/Canopy Pilot.app" && ! -e target/canopy-pilot ]] || fail "An earlier build is still there"
echo "Package check passed"
