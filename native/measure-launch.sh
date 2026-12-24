#!/bin/bash
set -euo pipefail
if [[ $(uname -sm) != "Darwin arm64" ]]; then
  echo "measure-launch requires macOS arm64" >&2
  exit 1
fi
if (( $# == 0 )); then
  echo "Expected the full path of one or more apps" >&2
  exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sources="${BUILD_WORKSPACE_DIRECTORY:?}/native/measurement"
xcrun swiftc -O -parse-as-library "$sources/Memory.swift" "$sources/Launch.swift" -o "$work/launch"
"$work/launch" "$@"
for app in "$@"; do
  if [[ -f $app/Contents/Resources/account-reader.mjs ]]; then
    "$app/Contents/Resources/node" "$sources/reader.mjs" "$app"
  fi
done
