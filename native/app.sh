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
    rm -rf "$stage" || { echo 'Canopy failed during cleanup' >&2; exit 1; }
  fi
  if ((result == 2)) && [[ $step == "$launch" ]]; then echo 'Nothing was opened. The reason is above.' >&2
  elif ((result == 1)) && [[ $step == "$launch" ]]; then echo 'Canopy failed. The reason is above.' >&2
  # A second Ctrl-C or SIGTERM ends the app at once.
  elif ((result == 130 || result == 143)) && [[ $step == "$launch" ]]; then :
  elif ((result)); then echo "Canopy failed during $step" >&2; fi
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
stage=$(mktemp -d "$CARGO_TARGET_DIR/app.XXXXXX")
bundle="$stage/Canopy.app"
source ./bundle.sh
assemble "$bundle" "" app
step=$launch
cd "$runfiles"
"$bundle/Contents/MacOS/Canopy" "$jira" "$@"
