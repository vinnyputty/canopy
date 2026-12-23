#!/bin/bash
set -euo pipefail
runfiles="$0.runfiles"
[[ $runfiles == /* ]] || runfiles="$PWD/$runfiles"
export CANOPY_IMPORT_READER="$runfiles/_main/$1"
# The reader's launcher needs both here. Its own runfiles can be older than this script's.
export BAZEL_BINDIR=. TEST_SRCDIR="$runfiles"
if [[ -z ${CANOPY_IMPORT_FILE:-} ]]; then
  echo 'Set CANOPY_IMPORT_FILE to a workspace.json or a backup from Canopy Electron.' >&2
  exit 2
fi
if [[ $CANOPY_IMPORT_FILE != /* ]]; then
  export CANOPY_IMPORT_FILE="$BUILD_WORKING_DIRECTORY/$CANOPY_IMPORT_FILE"
fi
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
cargo test --quiet --locked --release --features capture,pilot --bin replay --no-run
# The rehearsal and the reader put everything they write here.
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
export TMPDIR=$folder
cargo test --quiet --locked --release --features capture,pilot --bin replay -- \
  --ignored --nocapture a_file_of_your_own
