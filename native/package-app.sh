#!/bin/bash
set -euo pipefail
runfiles="$0.runfiles"
node="$runfiles/$1"
if [[ ! -f $node ]]; then node="$runfiles/_main/$1"; fi
esbuild="$runfiles/_main/node_modules/esbuild/bin/esbuild"
cd "${BUILD_WORKSPACE_DIRECTORY:?}/native"
source ./packaging.sh
step=preflight
stage=
backup=
destination=
finish() {
  result=$?
  trap '' HUP INT TERM
  clean_up
  if (( result )); then echo "Packaging Canopy failed during $step" >&2; fi
  exit "$result"
}
trap finish EXIT
trap 'exit 1' HUP INT TERM
case "$(uname -sm)" in
  "Darwin arm64") name=Canopy.app; renamed="Canopy Pilot.app"; entry= ;;
  "Linux x86_64") name=canopy; renamed=canopy-pilot; entry=/bin/canopy ;;
  *) echo "Canopy needs an Apple Silicon Mac or x86-64 Linux. Run bazel run //:electron_package to build Canopy Electron." >&2; exit 1 ;;
esac
export CARGO_TARGET_DIR="$PWD/target"
step=build
cargo build --locked --release --features pilot --bin canopy >&2
stage=$(mktemp -d "$CARGO_TARGET_DIR/package-app.XXXXXX")
bundle="$stage/$name"
step=assembly
if [[ -n $entry ]]; then
  mkdir -p "$bundle/bin"
  command cp "$CARGO_TARGET_DIR/release/canopy" "$bundle$entry"
  resources="$bundle/Resources"
  icons="$bundle/share/icons/hicolor/512x512/apps"
  mkdir -p "$icons" "$bundle/share/applications"
  command cp ../assets/branding/icons/512x512.png "$icons/app.canopy.native.png"
  launcher "$CARGO_TARGET_DIR/$name$entry" >"$bundle/share/applications/app.canopy.native.desktop"
else
  source ./bundle.sh
  assemble "$bundle" "${CANOPY_BUILD_VERSION:-1}" app >&2
  resources="$bundle/Contents/Resources"
fi
mkdir -p "$resources"
command cp "$node" "$resources/node"
"$node" "$esbuild" ../tools/account-reader.mjs --define:import.meta.bundled=true --bundle --platform=node --format=esm --outfile="$resources/account-reader.mjs" >&2
cat > "$resources/account-reader" <<'HELPER'
#!/bin/bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
exec "$here/node" "$here/account-reader.mjs" "$@"
HELPER
chmod +x "$resources/account-reader"
step=verification
if [[ -z $entry ]]; then
  lipo "$resources/node" -verify_arch arm64
  codesign --force --sign - "$resources/node" >&2
  codesign --force --sign - "$bundle" >&2
  codesign --verify --deep --strict "$bundle" >&2
fi
step=smoke
mkdir "$stage/home"
# The app checks the profile first. With no home and no display it has nothing else to reach.
refusal=0
(cd "$stage/home" && exec env -i HOME="$stage/home" CANOPY_USER_DATA=sample \
  /usr/bin/perl -e 'alarm shift; exec { $ARGV[0] } @ARGV or die "$!\n"' 20 "$bundle${entry:-/Contents/MacOS/Canopy}") >"$stage/refusal" 2>&1 || refusal=$?
if [[ $refusal != 2 || $(<"$stage/refusal") != 'Canopy did not start. CANOPY_USER_DATA needs a full path that starts with /. It is set to "sample".' || -n $(ls -A "$stage/home") ]]; then
  echo "The packaged app should have refused a relative CANOPY_USER_DATA and stopped. It exited $refusal and said:" >&2
  command cat "$stage/refusal" >&2
  exit 1
fi
command cp ../tools/account-reader.test.mjs "$stage/"
ln -s "$resources/account-reader.mjs" "$stage/account-reader.mjs"
"$resources/node" "$stage/account-reader.test.mjs" >"$stage/tests.log" || { cat "$stage/tests.log" >&2; exit 1; }
response=$(printf '%s\n' '{}' | "$resources/account-reader")
[[ $response == '{"ok":false,"error":"invalid"}' ]]
step=replacement
destination="$CARGO_TARGET_DIR/$name"
replace_build "$bundle" "$CARGO_TARGET_DIR/$renamed"
printf '%s\n' "$destination$entry"
