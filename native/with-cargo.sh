#!/bin/bash
set -euo pipefail
# Cargo tracks compiler paths across launchers sharing native/target.
cargo=$(realpath "$0.runfiles/_main/$1")
script="$0.runfiles/_main/$2"
shift 2
export PATH="${cargo%/*}:$PATH"
export RUSTC="${cargo%/*}/rustc"
source "$script"
