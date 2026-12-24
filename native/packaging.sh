# Whether $1 is a build that packaging made, now or when the app was called Canopy Pilot.
is_canopy() {
  [[ ! -L $1 && -d $1 ]] || return 1
  if [[ $1 == *.app ]]; then
    case "$(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist" 2>/dev/null)" in
      app.canopy.native | dev.local.canopy-pilot) ;;
      *) return 1 ;;
    esac
  else
    [[ -x $1/Resources/account-reader ]] && [[ -x $1/bin/canopy || -x $1/bin/canopy-pilot ]]
  fi
}

# Puts the build $1 at $destination. The build it replaces, and one with the old name at $2, end up
# in $stage. Sets $backup while only that has the build that was there before.
replace_build() {
  if [[ -e $destination || -L $destination ]]; then
    if ! is_canopy "$destination"; then
      echo "$destination wasn't made by this command, so it was left alone. Move it to another folder, then run this command again." >&2
      return 1
    fi
    backup="$stage/previous.app"
    command mv "$destination" "$backup" || return 1
  fi
  command mv "$1" "$destination" || return 1
  backup=
  if is_canopy "$2"; then
    if command mv "$2" "$stage/renamed.app"; then
      echo "Removed the earlier build $2" >&2
    else
      echo "$2 is an earlier build. You can delete it." >&2
    fi
  fi
}

# Brings back a build that was moved away and not replaced, then removes $stage.
clean_up() {
  if [[ -n $backup && -d $backup ]]; then
    if [[ -e $destination || -L $destination ]] || ! command mv "$backup" "$destination"; then
      echo "The previous build is in $backup" >&2
      return
    fi
  fi
  if [[ -n $stage ]]; then command rm -rf "$stage"; fi
}

# The launcher file for the program at $1. An Exec line has two levels of escapes.
launcher() {
  local program
  program=$(sed -e 's/\\/\\\\\\\\/g' -e 's/["$`]/\\\\&/g' -e 's/%/%%/g' <<<"$1")
  while IFS= read -r line; do printf '%s\n' "${line/@EXEC@/"\"$program\""}"; done <launcher.desktop
}
