build_sample() {
  cargo build --locked --release --features kit --bin canopy
}

assemble() {
  local bundle=$1
  mkdir -p "$bundle/Contents/MacOS"
  cp "$CARGO_TARGET_DIR/release/canopy" "$bundle/Contents/MacOS/Canopy"
  cp Info.plist "$bundle/Contents/"
  if [[ -n ${2:-} ]]; then
    plutil -replace CFBundleVersion -string "$2" "$bundle/Contents/Info.plist"
  fi
  if [[ ${3:-} == app ]]; then
    plutil -replace CFBundleIdentifier -string app.canopy.native "$bundle/Contents/Info.plist"
    plutil -replace CFBundleName -string Canopy "$bundle/Contents/Info.plist"
    plutil -insert CFBundleIconFile -string Canopy "$bundle/Contents/Info.plist"
    mkdir -p "$bundle/Contents/Resources"
    cp ../assets/branding/icon.icns "$bundle/Contents/Resources/Canopy.icns"
  elif [[ ${3:-} == review ]]; then
    if [[ -n ${CANOPY_LARGE_TREE:-} ]]; then
      mkdir -p "$bundle/Contents/Resources"
      cp "$CANOPY_LARGE_TREE" "$bundle/Contents/Resources/large-tree.json"
    fi
    plutil -replace CFBundleIdentifier -string dev.local.canopy-native-review "$bundle/Contents/Info.plist"
    plutil -replace CFBundleName -string "Canopy Native Review" "$bundle/Contents/Info.plist"
  fi
  plutil -lint "$bundle/Contents/Info.plist"
  codesign --force --sign - "$bundle"
  codesign --verify --strict "$bundle"
}
