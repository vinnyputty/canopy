#!/bin/bash
set -euo pipefail
"$0.runfiles/_main/$1"
"$0.runfiles/_main/$2" "$BUILD_WORKSPACE_DIRECTORY/native/fixtures/github.json"
"$0.runfiles/_main/$3"
runfiles="$0.runfiles"
[[ $runfiles == /* ]] || runfiles="$PWD/$runfiles"
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
mkdir -p "$CARGO_TARGET_DIR"
bash ./rehearse-package.sh
echo "Package rehearsal passed"
cargo test --locked --release --features capture,pilot --bin replay
went=$(env BAZEL_BINDIR=. TEST_SRCDIR="$runfiles" \
  CANOPY_ELECTRON_PROFILE="$runfiles/_main/$4" CANOPY_IMPORT_READER="$runfiles/_main/$5" \
  cargo test --locked --release --features capture,pilot --bin replay -- \
  --ignored --exact account_window::going_back_tests::electron_opens_its_workspace_as_it_left_it) || {
  printf '%s\n' "$went"
  exit 1
}
# Cargo also succeeds when no test has that name.
[[ $went == *'test result: ok. 1 passed'* ]] || { echo 'The check of going back to Canopy Electron is missing' >&2; exit 1; }
echo "Going back to Canopy Electron passed"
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
