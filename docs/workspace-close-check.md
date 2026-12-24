# Native workspace close verification

Run these checks on a disposable desktop session with the issue #93 build. Windows logout, restart, and shutdown use native session events that an automated event simulation cannot verify. Repeat logout and restart on macOS and Linux. Record the OS/version, commit, termination action, observed shutdown behavior, and reopened workspace for each result. No provider credentials are needed.

## Isolated fixture setup

Build with `bazel build //:build`. Run `bazel run //:smoke` once to download the matching Electron runtime. Its runtime directory is `<system temporary directory>/canopy-electron-<Electron version>-<platform>-<architecture>`. Get the version from `package.json`, and the platform and architecture with `node -p "process.platform + '-' + process.arch"`. The executable is `electron.exe` on Windows, `electron` on Linux, or `Electron.app/Contents/MacOS/Electron` on macOS.

Create a new temporary profile and keep its path for reopening. Do not use an existing Canopy Electron profile.

On macOS/Linux:

```sh
profileDir=$(mktemp -d -t canopy-close-check.XXXXXX)
printf '%s\n' "$profileDir"
```

On Windows PowerShell:

```powershell
$profileDir = Join-Path ([IO.Path]::GetTempPath()) ('canopy-close-check-' + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $profileDir
```

Save this JSON as `workspace.json` in that directory before launching. It opens local fixture issues and gives the first root a changed unread summary:

```json
{
  "tabs": [
    {
      "id": "CAN-100",
      "connectionId": "demo",
      "rootKey": "CAN-100",
      "expanded": [],
      "hideDone": false,
      "scrollTop": 0
    },
    {
      "id": "CAN-200",
      "connectionId": "demo",
      "rootKey": "CAN-200",
      "expanded": [],
      "hideDone": false,
      "scrollTop": 0
    }
  ],
  "activeTabId": "CAN-100",
  "theme": "dark",
  "sidebarCollapsed": false,
  "shortcuts": {},
  "seenRoots": {
    "demo:CAN-100": {
      "touchedAt": 1,
      "issues": {
        "CAN-100": { "seenAt": 1, "fields": { "Summary": "Old summary" } }
      }
    }
  }
}
```

Set `electronPath` to the executable path above, then launch the fixture entry point from the repository:

```sh
CANOPY_USER_DATA="$profileDir" "$electronPath" bazel-bin/dist/smoke-main.cjs
```

```powershell
$env:CANOPY_USER_DATA = $profileDir
& $electronPath 'bazel-bin/dist/smoke-main.cjs'
```

The fixture stores local sample issue edits in this profile. Reopen with the same command and directory after every native termination. A temporary directory may be cleared on reboot; if your OS does so, create a new disposable directory that survives reboot and use it as `profileDir` instead.

## Successful termination

For each native logout, restart, and shutdown case:

1. Start from the seeded profile. Close the `CAN-200` tab, enable **Hide done**, select a priority filter, hide the **Assignee** column in **View**, set **Text size** to **Small** under **Settings → Reading**, and choose **Mark root seen**.
2. Trigger the native OS action promptly after the last change. Record whether the OS proceeds, delays, cancels, or asks to terminate Canopy Electron. Do not force termination for the successful-save case.
3. Sign back in or restart, then launch the fixture with the same profile. Verify the closed tab stays closed, **Hide done** is enabled, the priority filter, hidden Assignee column, and app-wide small text remain, and the root is marked seen. Compare `workspace.json` before and after if any state differs.
4. Re-seed the profile between cases while Canopy Electron is closed.

Automated smoke holds the debounce deterministically and verifies close/quit persistence. It also checks that repeated normal Windows session requests share one close deadline and that a critical request does not start a blocking close. Simulated events do not establish native termination behavior; manual timing alone does not prove that a debounce was pending.

On Windows, Canopy Electron vetoes a normal session request while saving, which can cancel the current OS attempt. After Canopy Electron exits, record whether Windows continues or requires another logout, restart, or shutdown attempt. Repeat the request while saving is pending and after a failed save or **Keep open**; verify requests during the active attempt share one deadline, while a later retry can start a new attempt. A critical forced-session request is allowed without waiting for persistence. In the disposable session, record the OS blocking screen and forced-termination behavior and inspect the saved file after relaunch; pending changes may be lost.

## Controlled write failure

With the fixture open and idle, move the saved `workspace.json` to a backup, then create an empty directory at `workspace.json`. This blocks replacement of the destination regardless of temporary-file naming. Keep the saved-file backup for recovery; window-bounds writes use a separate destination:

```sh
mv "$profileDir/workspace.json" "$profileDir/workspace.close-check-backup.json"
mkdir "$profileDir/workspace.json"
```

```powershell
Move-Item -LiteralPath (Join-Path $profileDir 'workspace.json') -Destination (Join-Path $profileDir 'workspace.close-check-backup.json')
New-Item -ItemType Directory -Path (Join-Path $profileDir 'workspace.json')
```

Toggle **Hide done** and trigger the native logout or shutdown action. Record whether Canopy Electron can retain its window, whether **Couldn’t save workspace** remains visible, and whether the OS cancels the current termination attempt or requires a retry. Verify `workspace.close-check-backup.json` retains the previous saved state. If the OS forces termination, record that limitation explicitly; a forced process exit cannot await persistence.

If the renderer crashes or fails to load while a received workspace write fails, verify a native warning shows the failure with **Keep open** as its default. Keep the window open, repair the destination as below, then retry closing: only the last state received by the main process can be saved. Separately verify **Close anyway** requires an explicit choice and can discard those unsaved changes. An unavailable renderer cannot supply changes it never sent.

Before restarting Canopy Electron, remove only the empty blocker directory and restore the backup. If the desktop remains available, do this while Canopy Electron is still open, then retry the native action:

```sh
rmdir "$profileDir/workspace.json"
mv "$profileDir/workspace.close-check-backup.json" "$profileDir/workspace.json"
```

```powershell
Remove-Item -LiteralPath (Join-Path $profileDir 'workspace.json')
Move-Item -LiteralPath (Join-Path $profileDir 'workspace.close-check-backup.json') -Destination (Join-Path $profileDir 'workspace.json')
```

With the blocker removed and the saved file restored, verify the destination is writable by making a change and saving successfully. Use this writable destination for the following two independent cases so a write failure cannot cause the warning.

If the renderer disappears during an active close before confirming its final workspace save, verify the **Keep open / Close anyway** warning appears even after older received writes finish. Keep open must preserve the window and permit recovery and another close attempt. Separately, hold bounds persistence, allow the renderer to confirm its final workspace save, then lose the renderer. Verify close finishes after releasing bounds persistence without a missing-confirmation warning.

Reopen and verify the latest change persisted. Close the fixture before deleting its disposable profile, and clear `CANOPY_USER_DATA` from a PowerShell session when finished.

## Editing pause and failed-load recovery

With the disposable fixture, hold a workspace or bounds write and request close or quit. Verify keyboard shortcuts, tab actions, settings, context menus, and direct mutation calls cannot change the paused workspace. Edits accepted before the pause, including a settings save already in progress, must survive reopening. If the save fails or reaches the existing 15-second warning, choose **Keep open** and verify editing, scroll interaction, keyboard handling, and prior focus resume. Repair the failure and retry. Release an abandoned held write after the retry starts; it must not pause input again, replace the retry's snapshot, or approve the old close.

Hold backup Apply and Undo separately, make the renderer unavailable, and keep bounds persistence idle. Close must wait for the transfer or warn at the existing deadline. Check **Keep open**, successful settlement and retry, transfer failure, and explicit **Close anyway** independently.

For initialization failure, with Canopy Electron stopped, run the backup and directory-blocker commands above on the disposable profile before launch. A missing `workspace.json` is a fresh workspace, so moving the file alone does not reproduce a read failure. Compare the backup’s bytes throughout the failure cases. Verify **Workspace could not load** offers **Reload workspace** and **Keep open**, and that the dialog discloses discarding changes made since loading failed. Keep open and Escape must preserve the document and avoid reload. Make temporary settings changes; closing must show the load-failure warning with **Keep open** as the default and cancellation choice and **Close anyway** as the explicit abandonment action. Its detail must explain that the saved file stays unchanged and post-failure changes will be lost, without claiming that the healthy renderer is unavailable. Keep open or cancel, confirm editing and focus resume, and retry the still-failing read. Separately choose Close anyway on close and quit, confirming the owned window exits and saved bytes stay unchanged. A storage write failure after a successful load must still refuse close without this prompt. Choosing Reload workspace in the disclosed dialog is the explicit reload discard action. A failed retry must keep the error and original file; remove the empty `workspace.json` directory (`rmdir "$profileDir/workspace.json"` on macOS/Linux or `Remove-Item -LiteralPath (Join-Path $profileDir 'workspace.json')` in PowerShell), restore `workspace.close-check-backup.json` to `workspace.json` with the restore commands above, explicitly reload again, and verify normal loaded-state saving. Compare saved bytes through the failure cases. Restore the disposable profile after verification.
