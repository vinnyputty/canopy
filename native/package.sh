#!/bin/bash
set -euo pipefail
cd "$BUILD_WORKSPACE_DIRECTORY/native"
export CARGO_TARGET_DIR="$PWD/target"
source ./bundle.sh
build_study
bundle=$(mktemp -d "$CARGO_TARGET_DIR/package.XXXXXX")/Canopy.app
assemble_study "$bundle"
printf '%s\n' "$bundle"
