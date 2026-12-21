#!/bin/bash
set -euo pipefail
mode=$2
if [[ $(uname -sm) != "Darwin arm64" ]]; then
  echo "$mode requires macOS arm64" >&2
  exit 1
fi
runner="$0.runfiles/_main/$1"
runfiles=$PWD
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target" CARGO_NET_OFFLINE=true
source ./bundle.sh
trap 'echo "$mode failed during $step" >&2' ERR
step="prepare local bundles"
mkdir -p "$CARGO_TARGET_DIR"
output=$(mktemp -d "$CARGO_TARGET_DIR/$mode.XXXXXX")
finish() {
  local result=$?
  trap - ERR
  if [[ -d "$output/work" ]]; then
    # Copies of Bazel output directories retain their read-only modes.
    find "$output/work" -type d -exec chmod u+w {} + && rm -rf "$output/work" || {
      echo "$mode cleanup failed in $output" >&2
      exit 1
    }
  fi
  if (( result != 0 )); then
    rm -rf "$output"
  else
    cat "$output/summary"
  fi
  exit "$result"
}
trap finish EXIT
if [[ $mode == review ]]; then
  unset CANOPY_LARGE_TREE
  if [[ $# == 5 && $5 == --large-tree ]]; then
    step="generate large review fixture"
    export CANOPY_LARGE_TREE="$output/large-tree.json"
    (cd "$runfiles" && "$0.runfiles/_main/$4" "$CANOPY_LARGE_TREE")
  elif [[ $# == 4 ]]; then
    step="verify shared review fixture"
    (cd "$runfiles" && "$0.runfiles/_main/$3" "$BUILD_WORKSPACE_DIRECTORY/native/fixtures/github.json")
  else
    echo "Expected prepare-review [--large-tree]" >&2
    exit 1
  fi
  step="test native review startup"
  cargo test --locked --release --features capture,review --bin replay review_startup
  step="build native review"
  cargo build --locked --release --features review --bin canopy
  step="assemble native review"
  assemble_study "$output/Canopy Native Review.app" "" review
else
  step="build native study"
  build_study
  assemble_study "$output/work/native/Canopy.app"
fi
step="package and measure"
cd "$runfiles"
/usr/bin/sandbox-exec -p '(version 1)(allow default)(deny network-outbound (remote ip "*:*"))' "$runner" "$mode" "$output"
