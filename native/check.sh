#!/bin/bash
set -euo pipefail
"$0.runfiles/_main/$1"
"$0.runfiles/_main/$2" "$BUILD_WORKSPACE_DIRECTORY/native/fixtures/github.json"
"$0.runfiles/_main/$3"
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
cargo test --locked --release --features capture,pilot --bin replay
cargo test --locked --release --bin check-live
cargo build --locked --release --features capture --bin replay
if [[ $(uname -s) == Darwin ]]; then
  cargo run --locked --release --features capture,pilot --example quit
  bash ./rehearse-bundle.sh
  echo "Bundle rehearsal passed"
fi
output=$(mktemp -d "$CARGO_TARGET_DIR/replay.XXXXXX")
printf 'Replay screenshots in %s\n' "$output"
cd "$output"
"$CARGO_TARGET_DIR/release/replay"
echo "Offline workflow passed"
