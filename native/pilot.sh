#!/bin/bash
set -euo pipefail
runfiles=$PWD
jira="$0.runfiles/_main/$1"
export CANOPY_ACCOUNT_READER="$0.runfiles/_main/$2"
shift 2
step=build
stage=
finish() {
  local result=$?
  if [[ -n $stage ]]; then
    rm -rf "$stage" || { echo 'Live pilot failed during cleanup' >&2; exit 1; }
  fi
  if ((result)); then echo "Live pilot failed during $step" >&2
  else echo 'Live pilot closed'; fi
  exit "$result"
}
trap finish EXIT
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --offline --release --features pilot --bin canopy
step=packaging
if [[ $(uname -s) == Linux ]]; then
  step="provider read or window startup"
  cd "$runfiles"
  "$CARGO_TARGET_DIR/release/canopy" "$jira" "$@"
  exit
fi
stage=$(mktemp -d "$CARGO_TARGET_DIR/pilot.XXXXXX")
bundle="$stage/Canopy Pilot.app"
source ./bundle.sh
assemble_study "$bundle" "" pilot
step="provider read or window startup"
cd "$runfiles"
"$bundle/Contents/MacOS/Canopy" "$jira" "$@"
