#!/bin/bash
set -euo pipefail
source ./bundle.sh
step="create temporary directory"
stage=
finish() {
  local result=$?
  if (( result != 0 )); then
    printf 'Bundle rehearsal failed during %s\n' "$step" >&2
  fi
  if [[ -n $stage ]]; then
    rm -rf "$stage" || { echo 'Bundle rehearsal failed during cleanup' >&2; exit 1; }
  fi
  exit "$result"
}
trap finish EXIT
stage=$(mktemp -d "$CARGO_TARGET_DIR/rehearsal.XXXXXX")
installed="$stage/Applications/Canopy.app"
previous="$stage/previous.app"
candidate="$stage/candidate.app"
original="$stage/original.app"

verify_study() {
  local bundle=$1 plist="$1/Contents/Info.plist"
  [[ -x $bundle/Contents/MacOS/Canopy ]] &&
    [[ $(plutil -extract CFBundleIdentifier raw "$plist") == dev.local.canopy-study ]] &&
    [[ $(plutil -extract CFBundleName raw "$plist") == 'Canopy Study' ]] &&
    [[ $(plutil -extract CFBundleExecutable raw "$plist") == Canopy ]] &&
    [[ $(plutil -extract CFBundleVersion raw "$plist") == "$2" ]] &&
    codesign --verify --strict "$bundle"
}

replace_study() {
  verify_study "$1" 2 || return 1
  mv "$installed" "$previous" || return 2
  if ! mv "$1" "$installed"; then
    mv "$previous" "$installed" || return 3
    return 2
  fi
}

step="build"
build_study
step="clean install"
mkdir "$stage/Applications"
printf 'untouched\n' > "$stage/Applications/neighbour"
assemble_study "$original"
cp -R "$original" "$installed"
verify_study "$installed" 1

step="recognize pilot builds"
pilot="$stage/pilot.app"
assemble_study "$pilot" 1 pilot
[[ $(plutil -extract CFBundleIdentifier raw "$pilot/Contents/Info.plist") == app.canopy.native ]]
is_pilot "$pilot"
plutil -replace CFBundleIdentifier -string dev.local.canopy-pilot "$pilot/Contents/Info.plist"
is_pilot "$pilot"
if is_pilot "$original"; then echo 'Accepted a foreign app as the pilot' >&2; exit 1; fi

step="reject damaged replacement"
assemble_study "$candidate" 2
cp -R "$candidate" "$stage/damaged.app"
printf 'damage' >> "$stage/damaged.app/Contents/MacOS/Canopy"
if replace_study "$stage/damaged.app" 2>/dev/null; then
  echo 'Accepted an invalid bundle' >&2
  exit 1
else
  [[ $? == 1 ]]
fi
[[ ! -e $previous ]]
diff -qr "$original" "$installed"
step="recover from interrupted replacement"
(
  mv() {
    if [[ $1 == "$candidate" && $2 == "$installed" ]]; then return 1; fi
    command mv "$@"
  }
  if replace_study "$candidate"; then exit 1; else [[ $? == 2 ]]; fi
)
[[ ! -e $previous ]]
verify_study "$installed" 1
diff -qr "$original" "$installed"

step="replace"
replace_study "$candidate"
verify_study "$installed" 2
step="rollback"
mv "$installed" "$candidate"
mv "$previous" "$installed"
verify_study "$installed" 1
diff -qr "$original" "$installed"
step="remove"
rm -r "$installed"
[[ ! -e $installed && $(cat "$stage/Applications/neighbour") == untouched ]]
