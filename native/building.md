# Set up your computer to build Canopy

Do this once, before you [open or package Canopy](README.md#open-and-package-canopy). Bazel downloads Rust 1.100.1 and Cargo itself, and Cargo downloads the locked dependencies on the first build.

On both systems you need [Bazelisk](https://github.com/bazelbuild/bazelisk) available as `bazel`, and `realpath` on your `PATH`. Run `command -v realpath` to check.

- **Apple Silicon Mac**. Install Apple's Command Line Tools with `xcode-select --install`. You need a display that supports Metal, as every built-in one does.
- **x86-64 Linux**. Install a C and C++ toolchain, pkg-config, a working graphics driver, and the development packages for fontconfig, Wayland, X11 and xkbcommon. On Ubuntu:

  ```sh
  sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev libxkbcommon-x11-dev
  ```

  To save accounts, Canopy needs a password store such as GNOME Keyring, running and unlocked. Without one you can still connect for one session.

## Wayland and X11

The Linux build supports both, and prefers Wayland when both are available. We tested it with Sway and Openbox on Ubuntu 22.04.

To see which one Canopy uses on Sway, run this in a second terminal while it's open. It prints `xdg_shell` for Wayland.

```sh
swaymsg -r -t get_tree | jq -r '.. | objects | select(.app_id == "app.canopy.native") | .shell'
```

If the command prints nothing, check that Canopy is open in the same Sway session. To rule out X11 for one launch, quit Canopy and run this from the repository root.

```sh
env -u DISPLAY native/target/canopy/bin/canopy
```

## If something goes wrong on Linux

**The build can't find `-lxkbcommon-x11`.** Install the development package, `libxkbcommon-x11-dev` on Ubuntu. If you can't install packages but the library itself is there, this link works on Ubuntu without one. Then build in the same shell.

```sh
mkdir -p native/target/link-lib
ln -s /usr/lib/x86_64-linux-gnu/libxkbcommon-x11.so.0 native/target/link-lib/libxkbcommon-x11.so
export LIBRARY_PATH="$PWD/native/target/link-lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
```

**The window is black.** This happened with software Vulkan on a private X11 display. Try software OpenGL for that launch.

```sh
VK_ICD_FILENAMES=/dev/null LIBGL_ALWAYS_SOFTWARE=1 native/target/canopy/bin/canopy
```

## Remove Canopy

[Disconnect](README.md#manage-accounts) each account to delete its sign-in, tabs, drafts and trees from this computer. Revoke its token at GitHub or Jira if you no longer need it. Then quit Canopy and delete:

- the app: `Canopy.app` on macOS, or the `canopy` folder on Linux with its [menu entry and icon](README.md#open-and-package-canopy)
- the data: `~/Library/Application Support/Canopy Native` on macOS, or `$XDG_STATE_HOME/canopy-native` on Linux (default `~/.local/state/canopy-native`)
- the data of builds that were called Canopy Pilot, if there is any: `~/Library/Application Support/Canopy Pilot` on macOS, or `$XDG_STATE_HOME/canopy-pilot` on Linux (default `~/.local/state/canopy-pilot`)

Canopy Electron's data stays in place.
