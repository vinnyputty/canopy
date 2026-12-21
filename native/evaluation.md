# Evaluate Canopy Pilot on macOS and Linux

Keep Electron installed for regular work. Build the same commit on each machine and connect accounts separately. Credentials, saved views and positions stay local. Changes to real issues are visible everywhere.

## Build on each machine

Use a clean checkout, [Bazelisk](https://github.com/bazelbuild/bazelisk) available as `bazel` and [Rust with Cargo](https://rustup.rs/). We used Rust 1.100.1. The first build downloads dependencies. The tests use synthetic data.

- **Apple Silicon Mac** (`arm64`). Use Apple’s Command Line Tools and a Metal-capable display.
- **Linux** (`x86_64`). We tested Ubuntu 22.04 with X11. Use a C/C++ toolchain, pkg-config, X11 and xkbcommon development libraries and a working graphics driver. To save accounts, run a Secret Service provider such as GNOME Keyring on the session bus and unlock its default collection. You can also connect for one session.

From the repository root, compare the first command’s output across machines and record the platform and tool versions.

```sh
git rev-parse HEAD
uname -sm
rustc --version
cargo --version
bazel run //native:check
bazel run //native:package-pilot
```

The check ends with `Offline workflow passed`. Packaging uses the local Cargo cache and prints an absolute path. Both commands exit 0 on success. On failure, record the step and error, fix the missing tool or download and rerun the check before packaging.

- **macOS**. Open `native/target/Canopy Pilot.app` in Finder. The app is signed locally. macOS may ask for Keychain access again after a rebuild or relaunch.
- **Linux**. Run `native/target/canopy-pilot/bin/canopy-pilot` from the repository root. Keep the whole `canopy-pilot` directory together. The executable needs the provider reader and Node in the adjacent `Resources` directory.

### Linux troubleshooting

If the linker reports a missing `-lxkbcommon-x11`, use the development package for your distribution. On VBD the versioned library was already present. This local link works on that layout without a system install. Run it before the two Bazel commands in the same shell.

```sh
mkdir -p native/target/link-lib
ln -s /usr/lib/x86_64-linux-gnu/libxkbcommon-x11.so.0 native/target/link-lib/libxkbcommon-x11.so
export LIBRARY_PATH="$PWD/native/target/link-lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
```

On VBD’s private X11 display the window opened black with software Vulkan. If you see the same symptom, try software OpenGL for that launch.

```sh
VK_ICD_FILENAMES=/dev/null LIBGL_ALWAYS_SOFTWARE=1 native/target/canopy-pilot/bin/canopy-pilot
```

## Try the same work on each machine

1. **Connect locally.** Use [Accounts](README.md#manage-pilot-accounts) to connect a GitHub repository or Jira Cloud site on each machine. Start with read access. Choose **Connect** to test persistence. **Use for this session** discards the connection when you quit. Keep tokens out of notes, shell commands and screenshots.
2. **Find an issue.** Open the same accessible root on both machines. For GitHub, try `vinnyputty/canopy#159` if you have access. For Jira, use a tree you can read. Fold a branch, search for a child, read its details and follow a link if one is available. Go Back and check the search, selection, folds and scroll position. Try a narrow window too.
3. **Resume.** Save a named view, quit, reopen the pilot and choose **Resume workspace**. Check the selected issue and its details. Refresh and reopen your saved view. Record any extra sign-in or keyring prompts. Tabs, queries and views stay on that machine. Connect separately on the other machine and leave the workspace file and credentials in place.
4. **Triage.** On Accounts, open **Next tasks**. It reads roots across all saved accounts. Use End to reach the last task, Page Up and Page Down to scroll, and the arrows to choose an issue. Enter should reveal it in its tree. Check the account and path. Note any missing-root warning.
5. **Compare with Electron.** Repeat the tasks that felt slow or confusing in Electron. Over a few days, record when you had to switch back and what you needed to finish.

On macOS, for a comparison without accounts, run `bazel run //native:package` and follow the [offline sample walkthrough](README.md#replay-the-fixture). That command produces `Canopy.app` with disposable sample data.

Linux stays read-only. On macOS, keep [live edits](README.md#edit-a-live-title-or-summary) off for ordinary evaluation. If you have permission to test a write, use a designated issue. Verify the saved value, restore the original only if nobody else has edited it, and refresh to confirm. History and notifications can remain after restoration.

## Record a result

Keep one copy per machine. Use a short machine label and omit private issue text, account details and tokens.

```text
Machine / OS / architecture / Rust / commit
Build and first launch
Provider and approximate tree size
Task and expected result
What happened, including delays or repeat prompts
Did the other machine behave differently?
What sent you back to Electron?
```

Quit the pilot before rebuilding. To return to an earlier version, build the earlier commit in a clean checkout and open one copy at a time. Both builds use the same local pilot data. For removal, **Disconnect** deletes that account’s local pilot workspace and saved connection. Revoke its token separately if needed. Quit and remove the generated app or Linux package directory. Electron’s profile stays in place.
