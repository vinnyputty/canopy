#!/bin/bash
set -euo pipefail
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
source ./bundle.sh
build_sample
bundle=$(mktemp -d "$CARGO_TARGET_DIR/package.XXXXXX")/Canopy\ Sample.app
assemble "$bundle"
printf '%s\n' "$bundle"
