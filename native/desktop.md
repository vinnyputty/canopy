# The offline sample on the desktop

Use [Canopy](README.md#open-canopy-from-a-terminal) or Canopy Electron for your workspace and terminal commands. Canopy Sample opens Relay and Storage from bundled data. Its bundle ID is `dev.local.canopy-sample`. Keep the sample name and separate identity so a sample install cannot claim the production app’s routes.

## What happens at launch and close

| Action                                                 | Electron                                                                                                                | Canopy Sample                                                                                                                                                                                                                                                                                               |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Start again                                            | The existing instance handles the second launch for its profile. Demo data stays separate from the normal profile.      | Each new process starts a fresh sample. There is no shared lock, profile or message channel. The OS may activate a running app when you select its icon again.                                                                                                                                              |
| [Open an issue or saved view](../docs/work-handoff.md) | Electron validates the destination against the local workspace, activates its window and uses the matching tab or view. | Both `--canopy-open PAYLOAD` and `--canopy-open=PAYLOAD` print `The sample can't use --canopy-open. Run bazel run //:dev to open Canopy.` to standard error and exit 2 before opening a window. No payload appears in the error. Forwarding would require access to the user’s account and routing context. |
| Place a window                                         | Electron saves window state for the next session.                                                                       | Center a 1000 × 650 window on the current display. Limit the initial size and the 640 × 380 minimum to the visible area. Starting fresh avoids restoring stale coordinates.                                                                                                                                 |
| Close a window                                         | Electron owns its pending saves and shutdown handling.                                                                  | A changed title or summary prompts **Discard changes and close?** Escape or **Keep editing** restores focus and the draft. **Discard** closes the window. Closing the last window ends the session.                                                                                                         |
| Quit, log out or lose power                            | Keep using Electron for durable workspace data.                                                                         | Assume everything in the sample will be lost. The ordinary window close prompt provides no guarantee for Quit or OS shutdown. A future persistent client needs recovery tests for interrupted writes and canceled shutdown before it owns user data.                                                        |

Offscreen tests cover separate instances of the workspace, refusal before startup, simulated display removal, logical window size at 100%, 125% and 200%, focus after canceling a close, repeated close requests and fresh startup. They cannot establish OS process routing, live activation or monitor placement.

## Help and support

Choose **Help** (**?** in a narrow window), or press H or F1 with the outline focused. Escape returns to the workspace. Try either provider without an account. If setup fails, the sample stays open. Choose the sample again and select **Connect**.

The preview shows only the package version, OS family, CPU architecture, session (Local sample, GitHub sample or Jira sample) and update availability (Unavailable). Keeping this list short avoids collecting workspace text, account details, paths or logs. There is no copy or send action.

**Updates unavailable in this offline sample.** Electron’s [release checks and notices](../docs/updates.md) depend on a published release channel and compatible artifacts. Until a native channel exists, a network check could point people to the wrong build.

## Bundle rehearsal

`bazel run //native:check` creates a temporary Applications directory inside the build tree. It checks an ad hoc signed copy, rejects a damaged candidate, replaces bundle revision 1 with revision 2, restores the original byte for byte and removes the copy. A neighboring file must survive. Both revisions use the same executable. The version change exercises replacement without claiming compatibility across releases.

The check prints `Bundle rehearsal passed` after cleanup. A failure names the step and exits nonzero. This exercise never launches the bundle or writes to the system Applications directory.

## Release support

No native build is qualified for distribution. The [platform checklist](https://github.com/vinnyputty/canopy/issues/76) applies separately to each OS and CPU. Electron installers and CI runs cannot establish support for the native app.

| Platform              | Native evidence                                                                                                      | Before claiming support                                                                                                                                                                                                                                        |
| --------------------- | -------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| macOS arm64           | Local ad hoc build, offscreen replay, disposable rollback and [live review](acceptance.md) on macOS 27.0.1 (26A434). | Establish a minimum OS. Verify a clean install, offline first launch, upgrade, rollback and removal on real machines. Test [Developer ID signing, notarization, stapling and quarantine](https://github.com/vinnyputty/canopy/issues/77).                      |
| macOS x64             | No native build or launch verified.                                                                                  | Decide whether to support Intel, then repeat the macOS checks on Intel hardware.                                                                                                                                                                               |
| Windows x64 and arm64 | No native package or desktop verification on either CPU.                                                             | Choose the installer, sign app and installer, check SmartScreen, shortcuts and [installation lifecycle](https://github.com/vinnyputty/canopy/issues/78). Electron uses NSIS. The native app has no installer choice yet.                                       |
| Linux x64 and arm64   | Local x64 build verified on VBD with native Wayland (Sway) and X11 (software OpenGL). Linux arm64 remains untested.  | Test physical displays and other Wayland compositors first. Check X11 second. Start with [Ubuntu 24.04](https://github.com/vinnyputty/canopy/issues/153). Electron’s Ubuntu 22.04 DEB inspection and private-display AppImage smoke cover different artifacts. |

For every claimed combination, record the source revision, artifact SHA-256, OS build, architecture and launch method. Start without a profile, launch offline, upgrade, restore the previous version, uninstall and check for leftovers. Record what happened to the other app and its profile at each step. Repeat for each installer format and each supported minimum OS.

[Versioned releases](https://github.com/vinnyputty/canopy/issues/75) need separate approval, named artifacts and checksums. Wait for stable upgrades before adding [Homebrew, WinGet or downloadable DEBs](https://github.com/vinnyputty/canopy/issues/81). A [signed APT repository](https://github.com/vinnyputty/canopy/issues/128) adds ongoing key and metadata maintenance.

## Desktop acceptance still needed

Use a fresh exclusive desktop session for the exact builds under test, separate disposable profiles and a record of what opened and closed. Clipboard checks require separate permission. Test launch from Finder or the platform launcher, focus restoration, a second launch, close with an edit in progress, relaunch, a disconnected display, mixed DPI, logout, restart and shutdown. Record normal and canceled shutdown separately. Stop on an unconfirmed close and preserve evidence.

- On macOS, check Dock activation, window close and Quit separately. On Linux, repeat compositor focus and shutdown checks in each supported session. Track OS shutdown and save evidence with [#154](https://github.com/vinnyputty/canopy/issues/154).
- On Windows, repeat launches at 125% and compare logical bounds for [#150](https://github.com/vinnyputty/canopy/issues/150). Retain launch identity before a duplicate can exit [#155](https://github.com/vinnyputty/canopy/issues/155). The [Windows follow-up](https://github.com/vinnyputty/canopy/issues/156) records Electron failures that still need their own verification.
