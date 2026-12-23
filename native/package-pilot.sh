#!/bin/bash
set -euo pipefail
runfiles="$0.runfiles"
node="$runfiles/$1"
if [[ ! -f $node ]]; then node="$runfiles/_main/$1"; fi
esbuild="$runfiles/_main/node_modules/esbuild/bin/esbuild"
step=preflight
stage=
backup=
finish() {
  result=$?
  trap '' HUP INT TERM
  if (( result )) && [[ -n $backup && -d $backup ]]; then
    if [[ -e $destination || -L $destination ]] || ! command mv "$backup" "$destination"; then
      echo "Recovery bundle retained at $backup" >&2
      stage=
    fi
  fi
  if [[ -n $stage ]]; then command rm -rf "$stage"; fi
  if (( result )); then echo "Pilot package failed during $step" >&2; fi
  exit "$result"
}
trap finish EXIT
trap 'exit 1' HUP INT TERM
cd "${BUILD_WORKSPACE_DIRECTORY:?}/native"
case "$(uname -sm)" in
  "Darwin arm64") name="Canopy Pilot.app"; entry= ;;
  "Linux x86_64") name=canopy-pilot; entry=/bin/canopy-pilot ;;
  *) echo "Canopy Pilot requires macOS arm64 or Linux x86_64" >&2; exit 1 ;;
esac
export CARGO_TARGET_DIR="$PWD/target"
step=build
cargo build --locked --release --features pilot --bin canopy >&2
mkdir -p "$CARGO_TARGET_DIR"
stage=$(mktemp -d "$CARGO_TARGET_DIR/package-pilot.XXXXXX")
bundle="$stage/$name"
step=assembly
if [[ -n $entry ]]; then
  mkdir -p "$bundle/bin"
  command cp "$CARGO_TARGET_DIR/release/canopy" "$bundle$entry"
  resources="$bundle/Resources"
else
  source ./bundle.sh
  assemble_study "$bundle" "${CANOPY_PILOT_BUILD_VERSION:-1}" pilot >&2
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
(cd "$stage/home" && exec env -i HOME="$stage/home" CANOPY_USER_DATA=trial \
  /usr/bin/perl -e 'alarm shift; exec { $ARGV[0] } @ARGV or die "$!\n"' 20 "$bundle${entry:-/Contents/MacOS/Canopy}") >"$stage/refusal" 2>&1 || refusal=$?
if [[ $refusal != 2 || $(<"$stage/refusal") != 'Canopy Pilot did not start. CANOPY_USER_DATA needs a full path that starts with /. It is set to "trial".' || -n $(ls -A "$stage/home") ]]; then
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
backup="$stage/previous.app"
if [[ -e $destination || -L $destination ]]; then
  recognized=
  if [[ ! -L $destination && -d $destination ]]; then
    if [[ -n $entry ]]; then
      if [[ -x "$destination$entry" && -x "$destination/Resources/account-reader" ]]; then recognized=1; fi
    elif is_pilot "$destination" 2>/dev/null; then
      recognized=1
    fi
  fi
  if [[ -z $recognized ]]; then
    echo "$destination isn't a Canopy Pilot build, so it was left alone. Move it to another folder, then run this command again." >&2
    exit 1
  fi
  command mv "$destination" "$backup"
fi
command mv "$bundle" "$destination"
printf '%s\n' "$destination$entry"
