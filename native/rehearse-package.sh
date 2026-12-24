#!/bin/bash
# Replaces made-up builds the way packaging does, in a temporary folder.
set -euo pipefail
source ./packaging.sh
step="prepare builds"
rehearsal=$(mktemp -d "$CARGO_TARGET_DIR/rehearsal.XXXXXX")
finish() {
  local result=$?
  if (( result )); then echo "Package rehearsal failed during $step" >&2; fi
  rm -rf "$rehearsal"
  exit "$result"
}
trap finish EXIT
if [[ $(uname -s) == Darwin ]]; then
  name=Canopy.app renamed="Canopy Pilot.app"
else
  name=canopy renamed=canopy-pilot
fi

# A build at $1 that says $3, with the bundle ID or the program name $2.
build() {
  if [[ $name == *.app ]]; then
    mkdir -p "$1/Contents"
    cp Info.plist "$1/Contents/"
    plutil -replace CFBundleIdentifier -string "$2" "$1/Contents/Info.plist"
  else
    mkdir -p "$1/bin" "$1/Resources"
    touch "$1/bin/$2" "$1/Resources/account-reader"
    chmod +x "$1/bin/$2" "$1/Resources/account-reader"
  fi
  echo "$3" >"$1/says"
}
if [[ $name == *.app ]]; then
  now=app.canopy.native before=dev.local.canopy-pilot foreign=dev.local.canopy-sample
else
  now=canopy before=canopy-pilot foreign=canopy-electron
fi

# Packages in a new folder $target. $1 prepares it. Moving the rest of the arguments out of $stage fails.
attempt() (
  target=$(mktemp -d "$rehearsal/target.XXXXXX")
  destination="$target/$name"
  stage="$target/stage"
  backup=
  mkdir "$stage"
  build "$stage/$name" "$now" new
  "$1"
  shift
  broken="$*"
  command() {
    if [[ $1 == mv && $2 == "$stage"/* && " $broken " == *" ${2##*/} "* ]]; then return 1; fi
    builtin command "$@"
  }
  result=0
  replace_build "$stage/$name" "$target/$renamed" 2>"$target/said" || result=$?
  clean_up 2>>"$target/said"
  echo "$result"
  (cd "$target" && grep -r . --include=says . | LC_ALL=C sort)
  sed "s|$target/||g" "$target/said"
)
expect() {
  if [[ $1 != "$2" ]]; then
    printf 'Expected:\n%s\nGot:\n%s\n' "$2" "$1" >&2
    return 1
  fi
}

step="install the first build"
nothing() { :; }
expect "$(attempt nothing)" "0
./$name/says:new"

step="replace a build"
earlier() { build "$destination" "$now" old; }
expect "$(attempt earlier)" "0
./$name/says:new"

step="replace a build with the old name"
renamed_build() { build "$target/$renamed" "$before" old; }
expect "$(attempt renamed_build)" "0
./$name/says:new
Removed the earlier build $renamed"
newer_renamed_build() { build "$target/$renamed" "$now" old; }
expect "$(attempt newer_renamed_build)" "0
./$name/says:new
Removed the earlier build $renamed"

step="leave a stranger alone"
refusal="$name wasn't made by this command, so it was left alone. Move it to another folder, then run this command again."
stranger() {
  build "$destination" "$foreign" stranger
  build "$target/$renamed" "$foreign" stranger
}
expect "$(attempt stranger)" "1
./$renamed/says:stranger
./$name/says:stranger
$refusal"
renamed_stranger() { build "$target/$renamed" "$foreign" stranger; }
expect "$(attempt renamed_stranger)" "0
./$renamed/says:stranger
./$name/says:new"
link() {
  build "$target/elsewhere" "$now" linked
  ln -s elsewhere "$destination"
}
expect "$(attempt link)" "1
./elsewhere/says:linked
$refusal"
file() { echo precious >"$destination"; }
expect "$(attempt file)" "1
$refusal"

step="bring back the build when its replacement can't be moved"
expect "$(attempt earlier "$name")" "1
./$name/says:old"

step="keep the build that can't be brought back"
expect "$(attempt earlier "$name" previous.app)" "1
./stage/$name/says:new
./stage/previous.app/says:old
The previous build is in stage/previous.app"

if [[ $name != *.app ]]; then
  step="write the launcher"
  expect "$(launcher '/a b/$c`d"e\f%g&h/canopy' | grep '^Exec=')" \
    'Exec="/a b/\\$c\\`d\\"e\\\\f%%g&h/canopy"'
fi
