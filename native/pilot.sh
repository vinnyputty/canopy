#!/bin/bash
set -euo pipefail
runfiles=$PWD
jira="$0.runfiles/_main/$1"
export CANOPY_ACCOUNT_READER="$0.runfiles/_main/$2"
shift 2
launch="provider read or window startup"
step=build
stage=
finish() {
  local result=$?
  if [[ -n $stage ]]; then
    rm -rf "$stage" || { echo 'Live pilot failed during cleanup' >&2; exit 1; }
  fi
  if ((result == 2)) && [[ $step == "$launch" ]]; then echo 'Nothing was opened. The reason is above.' >&2
  elif ((result == 1)) && [[ $step == "$launch" ]]; then echo 'Live pilot failed. The reason is above.' >&2
  # A second Ctrl-C or SIGTERM ends the app at once.
  elif ((result == 130 || result == 143)) && [[ $step == "$launch" ]]; then :
  elif ((result)); then echo "Live pilot failed during $step" >&2; fi
  exit "$result"
}
trap finish EXIT
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --release --features pilot --bin canopy
step=packaging
if [[ $(uname -s) == Linux ]]; then
  step=$launch
  cd "$runfiles"
  "$CARGO_TARGET_DIR/release/canopy" "$jira" "$@"
  exit
fi
stage=$(mktemp -d "$CARGO_TARGET_DIR/pilot.XXXXXX")
bundle="$stage/Canopy Pilot.app"
source ./bundle.sh
assemble_study "$bundle" "" pilot
step=$launch
cd "$runfiles"
"$bundle/Contents/MacOS/Canopy" "$jira" "$@"
