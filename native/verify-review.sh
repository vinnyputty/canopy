#!/bin/bash
set -euo pipefail
runner="$0.runfiles/_main/$1"
shift
exec "$runner" "$@"
