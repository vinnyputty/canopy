#!/bin/bash
set -euo pipefail
runfiles="$PWD"
jira="$0.runfiles/_main/$1"
shift
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
cargo build --offline --release --locked --bin check-live
if [[ ${1:-} == jira ]]; then
  cd "$runfiles"
  exec "$jira" "$@"
else
  exec "$CARGO_TARGET_DIR/release/check-live" "$@"
fi
