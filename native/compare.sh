#!/bin/bash
set -euo pipefail
runfiles=$PWD
runner="$0.runfiles/_main/$1"
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
step="build Rust model"
trap 'echo "Comparison failed during $step" >&2' ERR
cargo build --locked --release --bin compare
step="identify revision"
head=$(git rev-parse HEAD)
rust=$(rustc --version)
step="compare models"
cd "$runfiles"
"$runner" "$CARGO_TARGET_DIR/release/compare" "$head" "$rust"
