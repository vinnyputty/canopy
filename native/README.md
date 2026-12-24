# Canopy GPUI study

[Build and evaluate the local pilot on macOS and Linux](evaluation.md) to compare the same revision on each machine.

The sample runs on Apple Silicon Macs. It starts with Relay 2.4 and Storage in memory. The GitHub and Jira trials read bundled responses. The offline sample never contacts either service or opens your saved Canopy workspace. Quit to discard the session.

For real issues, [connect a pilot account](#manage-pilot-accounts) or [open a live tree from the command line](#open-a-live-tree). See the [acceptance review](acceptance.md) for the shared workflow, platform gaps and how to return to Electron. The default remains Electron.

Use the [desktop review sheet](review.md) to prepare and verify two offline builds that start at the same GitHub issue. Both commands stop before launch.

For an approved exclusive session, the [live desktop comparison](../docs/gpui-baseline.md#reproduce-the-desktop-comparison) measures startup and memory. It opens each app six times and clicks a row. The [large-tree pair](review.md#large-tree-startup-and-search) also measures search, collapse, expansion, local refresh and scrolling.

## Run from the repository root

Use Bazelisk and the macOS Command Line Tools including the SDK, linker, `plutil` and `codesign`. The build scripts need `realpath` on your `PATH`. Run `command -v realpath` to check. The offscreen check needs a Metal-capable Mac, or the [Linux setup](evaluation.md#build-on-each-machine) with a graphics driver. Software rendering is enough. Bazel downloads Rust 1.100.1 and Cargo. Cargo downloads locked dependencies on first use and writes builds under `native/target/`. Run the commands in sequence.

```sh
bazel run //native:check
bazel run //native:package
```

The check rehearses profile recovery and disposable macOS bundle replacement, runs the model, provider, connection and accessibility tests in release mode, prints a new screenshot directory and replays clicks and keystrokes offscreen. Look for `Profile recovery passed`, `Bundle rehearsal passed`, `Native interactions passed` and `Offline workflow passed`. The package command builds the release sample without capture support, creates and verifies an ad hoc signature and prints the path to a fresh `Canopy.app`. Open that path in Finder to explore the fixture. The app runs offline. It is for local use only.

Both commands exit zero on success. A missing tool or failed step prints a diagnostic and exits nonzero. If a download fails, restore network access and retry. After both builds have populated the caches, set `CARGO_NET_OFFLINE=true` to prevent Cargo network access. Bazel has its own cache. Delete `native/target/` to discard the local builds and generated captures.

Choose **Help** or press H in Outline for offline setup and a diagnostics preview. The sample refuses `--canopy-open`. Use the [pilot](#open-the-pilot-from-a-terminal) or Electron. See [desktop behavior and release support](desktop.md) for the close prompt, bundle rehearsal and platform limits.

### What CI covers

Every pull request runs `//native:check` and then `//native:package-pilot` on an Apple Silicon Mac and on x86-64 Linux. Windows runs no native work. These runs sit in the `native` jobs beside the Electron ones. The three required `check` jobs pass only when every Electron and native job passes, so a native failure blocks the merge and shows red on all three. Open the red `native` job to see what failed. The native jobs run again after each merge to `main`, which gives the next pull request a build cache to start from.

The offscreen replay runs on both systems. Linux draws with software rendering. The replay fails if it cannot find a renderer or if the first window comes out blank. CI does not open the pilot on a real desktop, connect an account or save a token.

Look for two kinds of download on the run’s summary page. The pilot appears once packaging succeeds. Screenshots appear once the replay has saved some, even if it fails later.

- `Canopy-Pilot-macOS` and `Canopy-Pilot-Linux` hold the packaged pilot. Unzip the download, then run `tar -xzf` on the archive inside. The Linux copy needs Ubuntu 26.04 or a system at least as new. On an older one, [build it there](evaluation.md#build-on-each-machine). macOS may block the downloaded app because it is signed only for local use.
- `native-replay-macOS` and `native-replay-Linux` hold the replay screenshots for 14 days.

Run `bazel run //native:compare` separately for the [offline model comparison](../docs/gpui-baseline.md#paired-offline-comparison). It checks ordered results before timing either model and prints a JSON report path. Neither desktop app opens.

On Apple Silicon, `bazel run //native:footprint` compares the [local macOS bundle and ZIP sizes](../docs/gpui-baseline.md#local-macos-arm64-package-sizes) without launching either app. It needs a cached Electron runtime as well as the Bazel and Cargo caches.

## Replay the fixture

1. In [Outline](screenshots/outline.png), press Down from #419. Focus moves to #423 while the body stays open. Click the #419 title to close or reopen the body. The triangle folds descendants separately. Click a status to filter and click it again to clear.
2. Follow the #514 blocker from #419 into [Storage](screenshots/storage.png). Back returns to #419. Toggle Linked issues to hide or show the linked leaves.
3. Search for [checksum](screenshots/checksum.png). The two results sit under Sync engine and Client updates. Switch to [Graph](screenshots/graph.png), move down twice to #428 and return to Outline. Enter toggles details and Escape closes them.
4. Compare the [narrow outline](screenshots/compact.png) and [narrow graph](screenshots/compact-graph.png). The replay checks graph pan restoration after following a link and going Back.

The [reference images](screenshots/) show the December 13 study. The current build adds Forward and a tab close button. Use the screenshot directory printed by the check to inspect the current layout.

## Choose the next issue

Choose **Next tasks** or press N from Outline or Graph. The list includes unfinished parents and descendants in tree order, even inside folded branches or outside the current search. Linked issues supply blocker evidence. To see a linked issue as a task, open its own root.

Use Up and Down to select a task. Enter or a click opens its details in Outline, clears the current root’s search and expands the path to that issue. The issue shows even if a filter or **Hide done** would hide it. Escape returns to your previous view with its search, folds, selection and scroll position intact. **Reset filters** or R clears just the current root’s search, filters and **Hide done**. It keeps the sort and the folds, except folds that hide the selected issue.

“No unfinished issues” means the loaded root has no remaining tasks. An incomplete read shows a warning and omits issues with unknown completion. “Blockers unknown” means the available data can’t establish whether a blocker is active. A failed refresh keeps the previous list and shows a warning. If a refresh removes the selected task, use the arrow keys to choose another.

See the [workspace and triage decisions](workspace.md) for what carries over from Electron and what stays there for now.

## Run the local pilot

On Apple Silicon or x86-64 Linux, follow the [platform setup](evaluation.md) before building. Bazel supplies Rust and Cargo. The first build needs network access. Quit any running pilot, then run this command from the repository root.

```sh
bazel run //native:package-pilot
```

The command exits 0 and prints the full path. On macOS, open `native/target/Canopy Pilot.app` from Finder. On Linux, run `native/target/canopy-pilot/bin/canopy-pilot`. Keep the adjacent `Resources` directory with it. Both packages include the provider reader and Node runtime. The pilot starts at Accounts and leaves Electron in charge of external links.

Run the command again to replace the local build. If packaging fails, it names the step and exits nonzero. If replacement fails, it tries to restore the previous app. If that also fails, it prints the path to the recovery copy. The macOS app is ad hoc signed. macOS may ask for Keychain access after a rebuild or when reopening a previously approved build.

The app shares saved accounts and workspaces with `bazel run //native:pilot`. Use one copy at a time. Cleaning `native/target` removes the generated app. Your saved accounts and workspace are stored separately.

## Manage pilot accounts

On either [supported pilot platform](evaluation.md), run this command to open **Accounts**.

```sh
bazel run //native:pilot
```

- **+ GitHub** accepts a [fine-grained token](../docs/github.md) and up to 100 comma-separated repositories under one owner, such as `team/relay, team/storage`. Grant read access to issues in each repository. The pilot checks your identity and requests one issue list per repository.
- **+ Jira Cloud** accepts your site (such as `example.atlassian.net`), Atlassian email and [API token](../docs/connections.md). Choose **Scoped** or **Classic** to match the token. The pilot checks your identity, looks up a visible project and runs an issue search in it. A successful check doesn't guarantee access to every issue.

Choose **Connect** to verify and save, **Use for this session** to verify without saving, or **Cancel** to return. If Keychain or Secret Service is unavailable, retry or use a session connection. If another pilot has changed the saved accounts, choose **Reload accounts** before trying again.

Select an account, enter an issue and choose **Open**. Use `team/relay#419` (or just `419` with one selected repository), `TEAM-123`, or the corresponding HTTPS issue URL. Follow links across the repositories you selected for this GitHub account or across projects on this Jira site. Choose **‹ Accounts** to save your place and switch accounts.

Back in the account list, press ↑ or ↓ to move between accounts, then Enter to go to the issue field. Type an issue and press Enter to open it. Changing accounts or pressing Enter on one clears the issue you typed.

**Reconnect** checks that the new token belongs to the same provider identity and owner or site before replacing the old token. Use it when access expires. **Disconnect** asks for confirmation and removes that pilot connection, its tabs, its saved views, its pinned and recent roots, and the [issue trees saved on this computer](#issue-trees-saved-on-this-computer). Revoke tokens separately at the provider. Closing the window ends session connections. The [trees saved on this computer](#issue-trees-saved-on-this-computer) stay. A Bazel launch then exits 0. If the pilot can’t start, it prints the reason and exits nonzero.

On macOS the pilot keeps saved identities, repository selections, Jira connection details and tokens together in one macOS Keychain item under `canopy-pilot-account-store-v1.invalid`. An empty lock file in `~/Library/Application Support/Canopy Native/` coordinates changes. If an earlier pilot left a `Canopy Pilot` folder, the app also uses the lock file there, because both versions share that Keychain item. The pilot excludes credentials from diagnostics, portable backups and [saved issue trees](#issue-trees-saved-on-this-computer). It leaves Electron credentials alone. Browser OAuth stays in Electron. Linux uses one item in the default Secret Service collection under `dev.local.canopy-pilot`. If the collection is locked, unlock it and reload accounts.

The [live account check](acceptance.md#live-account-persistence) verified sign-in, Keychain persistence across an ad hoc upgrade, switching and removal on macOS. Release-signed upgrades still need testing. Run `bazel test //:account_reader_test //:jira_read_test` for the simulated provider checks.

## Resume a workspace

Run `bazel run //native:pilot`. Accounts waits for you to choose what to load.

- Select a saved account and choose **Resume workspace**. The pilot shows the [trees saved on this computer](#issue-trees-saved-on-this-computer) at once, restores the active tab, search, [filters and sort](#narrow-and-sort-a-tree), folds, selection, details and scroll position, then updates each tree. A root with no saved tree appears when its first read finishes. If a root can't be read, a message names it and the pilot keeps trying while you use the others.
- Enter another issue and choose **Open** to add its tree. Use **Save view** to name the current root with its search, filters, **Hide done** and sort. Choose the name under Accounts to apply them again. **Remove view** deletes the shortcut.
- Choose **Next tasks** on Accounts to read unfinished issues from open roots and named views across all saved accounts. Each row includes its account and path. Choosing a task reveals it in its tree, which keeps its search, filters and folds. A warning means some results may be missing. If a root can't be read, the list uses its saved tree and says so. Use ↑ and ↓ to select a row, Home and End to reach the first or last task, and Page Up and Page Down to move by the visible rows. Enter opens the selected task. Escape returns to Accounts. Refresh keeps the same selection when that task is still available. Inside a tree, N still lists tasks for just that root.

The pilot saves your tabs half a second after you change them, and again when you return to Accounts or quit. A change is a search, filter, sort, **Hide done**, fold, a switch between Outline and Graph, or opening, closing or switching a tab. If the app crashes, you lose at most the last moment. Your place in the tree, such as the selected issue and the scroll position, is saved along with the next change.

The pilot keeps issue references, positions, searches, filters, sorts, view names, and your pinned, recent and closed roots in `~/Library/Application Support/Canopy Native/workspaces-v1.json` on macOS or `$XDG_STATE_HOME/canopy-native/workspaces-v1.json` on Linux (default `~/.local/state/canopy-native/workspaces-v1.json`). Pins, views and imports are saved at once. The file is plain text. It includes what you searched for, and the people, statuses, priorities and labels you filtered by, so keep secrets out of searches and view names. It excludes provider titles, descriptions, comments and credentials. [Drafts](#drafts-saved-on-this-computer) have their own files. If the pilot can't save in the background, for example because another program changed the file, it leaves the file alone and tells you when you leave the tree. Then retry, or choose **Leave without saving**. Command-line launches and **Use for this session** keep no workspace.

This version opens workspace files from earlier versions. An earlier version can't open a file that this one saved. It says that the file is damaged or that a newer version wrote it, leaves it unchanged, and saves no new tabs or views. You can still open issues there, but you can't disconnect an account. Your tabs and views come back when you open this version again.

### Narrow and sort a tree

Each tab has its own search, filters, **Hide done** and sort. They stay when the tree updates, when you close and reopen the tab, and when you restart the pilot.

- **Filters** lists the assignees, statuses, priorities and labels in the tree. Type in **Find a filter** to shorten the list. Two choices of the same kind show issues that match either one. Choices of different kinds, and the search, must all match. Choose `Blocked`, `To Do` and `Me` to see your issues that are either blocked or to do.
- **Me** means the account you're signed in with, not anyone with the same name. If the tree doesn't identify some assignees, a note above it says how many issues can't be checked and asks you to refresh.
- **Hide done** hides finished issues. A finished parent stays if it has unfinished issues under it. GitHub trees call it **Hide closed**.
- **Sort** orders the issues under each parent by issue key, title, priority, assignee or status. Issues that tie keep the provider's order, and issues without a value go last. Your sort changes nothing on GitHub or Jira. GitHub trees have no priority filter or sort. The pilot asks Jira for its order of priorities about once an hour. If Jira doesn't give one, the button reads **Sort: Priority (off)** and issues stay in Jira's order until it does.

Matches appear with their parents, so you can see where they belong. The line above the tree says how many issues match and lists each filter. An issue counts once, whether it matches itself or one of its linked issues matches your search. With only **Hide done** on, the line says how many issues are left. Folded issues count too. Choose a filter there to remove it, or **Reset filters** to clear the search, the filters and **Hide done** together.

If nothing matches, the pilot says whether the search, the filters or **Hide done** is the reason and offers **Reset filters and show the tree**. A filter stays in the list as `(not in this tree)` when no issue has that value any more, so you can still remove it.

If a filter or **Hide done** hides the issue you selected, the pilot says so and turns editing off until you select another one. Take the filter away and the issue is selected again.

### Return to a root

Choose **Roots** above a tree, or press B.

- **Pin** keeps a root in the list for that account until you choose **Unpin**.
- **Recent** lists up to 20 roots you had on screen, newest first.
- **Reopen** brings back the tab you closed last, with its place, filters and sort. Press ⇧⌘T (Ctrl+Shift+T on Linux). Press it again for the one before. If the root was deleted or moved to another repository, or your account can't see it any more, the next press tries the one before. If you're offline, signed out or asked to wait, the same tab stays next. The pilot remembers up to 20 closed tabs for each account.

Pinned and recent roots also appear under the account in Accounts. If a root can't be opened, the pilot says why and keeps it in the list.

### Find an action, issue or root

Choose **Commands** on Accounts, during an import or above a tree (the three lines in a narrow window), or press ⌘K (Ctrl+K on Linux). It opens over what you were doing. Escape takes you back to exactly where you were, even in the middle of typing a new title.

The list shows what you can do on the screen you're on, with the same names as the buttons and with each shortcut. It also has your open tabs, pinned and recent roots, saved views, and every choice in Settings. Type to find issues in your open tabs by key or title, and to find single filters and sorts. The pilot asks GitHub or Jira for nothing until you choose something.

- Capitals and accents don't matter, and words can come in any order. `cafe review` finds `Review the café menu`.
- An exact key comes first, then keys that start with what you typed, then names that do. A number alone finds `TEAM-12` or `#12`.
- The list shows up to 50 results and says when there are more.
- Something you can't do right now is dimmed and says why. For example, **Close tab** is dimmed when only one tab is open.
- Press Down or Tab to go to the results and Enter to choose one. Keep typing at any time to change the search.

If a search or filter hides the issue you choose, the pilot shows it anyway and keeps the search and filters.

### Change the theme and text size

Choose **Settings** on Accounts or above a tree (the gear in a narrow window), or press ⌘, (Ctrl+, on Linux). Settings opens over what you were doing, and Escape or **Done** takes you back to it.

| Setting     | Choices                  | What it changes                                                                  |
| ----------- | ------------------------ | -------------------------------------------------------------------------------- |
| Theme       | System, Light or Dark    | System follows your computer, and switches when it does.                         |
| Palette     | Default, Ocean or Forest | The colors. Each palette has a light and a dark version.                         |
| Text size   | Small, Medium or Large   | The size of everything in the window. Issue titles are 11, 13 or 15 pixels.      |
| Row spacing | Compact or Comfortable   | The space between rows in trees, Next tasks and Accounts. The graph is the same. |

A change shows at once, in every tree, saved view and list, and is saved at once. **Reset appearance** goes back to System and Default. **Reset reading** goes back to Medium and Comfortable. Your tabs, selection, scroll position, open menu and unfinished edit stay as they are.

Press Tab to go to the next setting, the arrow keys to choose, and Escape to close.

The settings apply to the whole app, whichever account you use. Each [profile](#use-a-separate-profile) has its own. The pilot keeps them in `settings-v1.json` beside the workspace file:

- If the file is damaged, the pilot starts with the usual look and leaves your tabs, views and accounts alone. The next change you make replaces the file. If only one value makes no sense, only that setting goes back to its usual value.
- If a change can't be saved, Settings says so and the change lasts until you quit. Choose something again to retry.
- An earlier version of the pilot ignores the file, so your settings are still there when you come back to this one.
- A tree you [open from the command line](#open-a-live-tree) uses your settings. What you change in that window lasts until you close it.

On Linux, System asks the desktop whether it's light or dark. If the desktop doesn't answer, the pilot starts in light colors. Choose Light or Dark if that's wrong.

### How trees stay current

The pilot updates open trees for you. The line at the bottom of the tree shows when it last updated.

- The tree you're looking at updates every 30 seconds while the pilot is in front. It also updates when you come back to the pilot and when the network returns.
- Other open tabs update after a minute, then less and less often, down to once an hour. The same applies to every tab while another app is in front.
- Choose **Refresh** at any time. If the tree is already updating, Refresh uses that update and doesn't start another.
- An update keeps your selection, folds, search, scroll position, focus, open details and history. If the selected issue is gone from the tree, or your search, filters, **Hide done** or a folded parent now hides it, a message says so. Editing is off until you choose another issue. If the first one comes back before that, the pilot selects it again.
- Updates wait while you edit an issue, while a list of choices is open and while a save is running.

| What you see                                                                                                 | What it means                                                                                                         | What to do                                                                                                                                     |
| ------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `Updated just now` or `Updated 5 minutes ago`                                                                | The tree matches what the provider sent at that time.                                                                 | Nothing.                                                                                                                                       |
| `Updated 5 minutes ago · Updating…`                                                                          | An update is running. Until it ends you see the tree from the time shown.                                             | Keep working.                                                                                                                                  |
| `Showing the tree saved on this computer until it updates.`                                                  | You just resumed. The tree may be out of date.                                                                        | Wait for the update.                                                                                                                           |
| `Showing the tree from before you closed its tab until it updates.`                                          | You brought back a closed tab. Closed tabs don't update.                                                              | Wait for the update.                                                                                                                           |
| `You're offline. This tree may be out of date.`                                                              | This computer has no network connection.                                                                              | Go back online. The pilot then updates the tree.                                                                                               |
| `Canopy can't reach GitHub. This tree may be out of date.`                                                   | The network is up but the provider didn't answer.                                                                     | Choose **Retry**, or wait for the next try.                                                                                                    |
| `This tree couldn't be updated.` and a reason                                                                | The provider answered, but the pilot couldn't use the answer. The tree is from the time shown.                        | Choose **Retry**, or wait for the next try. If it keeps failing, open the issue on the provider's website to check that you still have access. |
| `The issue was deleted or moved, or this account can't see it.`                                              | GitHub no longer has the issue at that address, or doesn't show it to this account. It doesn't say which.             | Look for the issue on GitHub. If it moved, open it from its new repository. Otherwise check the account's access.                              |
| `TEAM-10 couldn't be opened.` and a reason                                                                   | A tab from your workspace has no saved tree and couldn't be read.                                                     | Use the other tabs. The tab appears when a later try works. If your sign-in expired, choose **Reconnect**.                                     |
| `TEAM-12 is no longer in this tree. Choose another issue.` or `TEAM-12 is now hidden. Choose another issue.` | The issue you selected left the tree, or your search, filters, **Hide done** or a folded parent hides it.             | Select another issue. If this one is only hidden, press R or choose **Reset filters** to get it back.                                          |
| `GitHub asked Canopy to slow down.` `Next update in 4 minutes.`                                              | This account reached the provider's request limit. Other accounts aren't affected.                                    | Wait. Refresh tells you when to try again.                                                                                                     |
| `Your GitHub sign-in expired or was revoked. Choose Reconnect to update this tree.`                          | The pilot stopped updating this account.                                                                              | Choose **Reconnect** above the tree.                                                                                                           |
| `Not saved for offline use.` or `Too large to save for offline use.`                                         | The tree on screen is current, but this computer couldn't keep a copy of it. Offline you'd see an older copy or none. | For the first message, check disk space and the folder's permissions.                                                                          |

Jira trees show `Jira` in place of `GitHub`. You can't edit a tree while it's out of date, while you're offline or signed out, or while the provider asks Canopy to slow down. The bottom of the tree then says `Editing is off until this tree updates`. If you were already editing, your text or choice stays. Saving shows `Change was not sent.` with the reason, and **Retry** sends it once you're back online or the wait is over. If an earlier save is unconfirmed, **Check** can't look for it until then either, and says so. If your sign-in expired, copy your text before you choose **Reconnect**. Every save still checks the current value with the provider first.

Trees that you open with a command, such as `bazel run //native:pilot -- github OWNER/REPOSITORY ISSUE`, update only when you choose **Refresh**.

### Issue trees saved on this computer

After each successful read the pilot saves the tree, so that it's there the next time you open it, even offline. Whatever you change in an issue is in the saved tree right away. **Next tasks** saves the trees it reads too, except one whose links it couldn't read in full.

**What is saved.** Each issue's key, provider ID, title, status, priority, assignee, labels, parent and linked issues, plus the provider's IDs for the status, priority and assignee, the account the tree belongs to and when the tree was read. Descriptions, comments, tokens and unfinished edits are never saved with a tree. Comments and descriptions that you were writing are saved as [drafts](#drafts-saved-on-this-computer). Until a saved tree updates, the details say that its descriptions and comments aren't saved.

**Where.** In a `trees-v1` folder beside the workspace file: `~/Library/Application Support/Canopy Native/trees-v1` on macOS and `$XDG_STATE_HOME/canopy-native/trees-v1` on Linux (default `~/.local/state/canopy-native/trees-v1`). A [separate profile](#use-a-separate-profile) keeps its own. The files are plain text that only your user account can read. They aren't encrypted.

**How much.** Up to 32 trees and 16 MB in all, with no tree over 2 MB. The tree you used longest ago goes first.

**How to remove it.** **Disconnect** deletes that account's trees. If it can't, Accounts names the folder to delete. If the trees are gone but the account couldn't be removed, Accounts says that too. The account still works and its trees are saved again when you open them. You can also quit the pilot and delete `trees-v1` yourself. The pilot reads the trees again and saves them the next time you open them.

**Use for this session** and trees that you open with a command save nothing.

### Drafts saved on this computer

The pilot saves a comment or description half a second after you pause, and when you close it or quit. That way it's still there after a restart or a crash. An empty comment or an unchanged description leaves no draft.

**What is saved.** What you typed, the description you started from, the issue's key and provider ID, and the account. Once you add a comment, its draft also has the time and the IDs of your newest comments there, until it's certain that the comment arrived. That lets **Check** find it without adding it twice.

**Where.** In a `drafts-v1` folder beside the workspace file: `~/Library/Application Support/Canopy Native/drafts-v1` on macOS and `$XDG_STATE_HOME/canopy-native/drafts-v1` on Linux (default `~/.local/state/canopy-native/drafts-v1`). A [separate profile](#use-a-separate-profile) keeps its own. The files are plain text that only your user account can read. They aren't encrypted.

**How to remove one.** Continue the comment or description and choose **Discard draft**. Sending it removes the draft too. **Disconnect** deletes all drafts of that account, and says so first if there are any.

If a draft can't be saved, the card says so at once, and closing it or quitting asks first. If the file is damaged, the card names it and leaves it alone until you choose **Discard draft**. A draft from a newer version of Canopy stays until you open it in that version.

### Open the pilot from a terminal

Each profile has one open window. Opening the pilot again brings that window to the front, or restores it if it's minimized. The second launch changes nothing in the profile. [Separate profiles](#use-a-separate-profile) run side by side.

```text
$ bazel run //native:pilot
Canopy Pilot is already open. Switched to its window.
```

On Wayland the system decides whether an app may come to the front. It may mark the window as wanting attention instead.

Add `--canopy-open` to go straight to an issue or saved view, whether or not the pilot is open.

```sh
bazel run //native:pilot -- --canopy-open 'canopy://handoff/view?view=triage'
```

See [opening an issue or saved view in the pilot](../docs/work-handoff.md#use-canopy-pilot) for the full format. If you're editing an issue, or start to while the issue is loading, the pilot waits for you to finish. It gives up 60 seconds after you ran the command and says it couldn't open it.

| What you see                                                                                                                              | What happened                                                                                                                                                                       | Exit code |
| ----------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- |
| `Canopy Pilot is already open. Switched to its window.`                                                                                   | The open window took the request. If the issue or view can't be found, the window says so.                                                                                          | 0         |
| `Canopy could not open the command. Use an existing connection, confirmed issue root or saved view and try again.`                        | The command isn't one the pilot accepts, or 16 others are waiting. The open window shows the same message. With no window open, the pilot opens normally and exits 0 when you quit. | 2         |
| `Canopy Pilot is already open for this profile but didn't answer, so nothing was opened. Switch to its window, or quit it and try again.` | The open window didn't respond within a few seconds.                                                                                                                                | 1         |
| `Canopy Pilot is still closing for this profile. Wait a moment and try again.`                                                            | The window was on its way out, or was finishing a save before quitting. The command keeps trying for a few seconds and opens the pilot itself if the window goes in time.           | 1         |

After an exit code of 2, Bazel launches add `Nothing was opened. The reason is above.`

If the pilot can't set up the folder that later launches use to find it, it still opens and says so in the terminal:

```text
Canopy Pilot can't use the folder /Users/you/Library/Application Support/Canopy Native/instance, so opening it again won't switch to this window. Everything else works. To fix this, quit, move that folder somewhere else, then open Canopy Pilot again.
```

[Opening one tree from the command line](#open-a-live-tree) always gets its own window. It doesn't use your saved workspace, so it works while the pilot is open.

### Quit the pilot

Closing the window, choosing **Quit Canopy Pilot** and pressing ⌘Q (Ctrl+Q on Linux) all save your tabs first. The pilot asks before it quits in these cases:

| The window says                 | Your choices                                                                      |
| ------------------------------- | --------------------------------------------------------------------------------- |
| `Save changes before quitting?` | **Keep editing**, **Discard and quit**, **Save and quit**                         |
| `Quit without this change?`     | **Keep editing**, **Discard and quit**                                            |
| `Quit without your draft?`      | **Keep editing**, **Discard and quit**                                            |
| `Finishing a save`              | **Keep open**, or wait and the pilot quits on its own                             |
| `Your tabs aren't saved`        | **Keep open**, **Quit without saving**, and **Try again** if that could help      |
| `Quitting`                      | None. The pilot is saving issue trees on this computer and quits within 3 seconds |

`Quit without this change?` appears when a change can't be saved right now, or when an earlier save couldn't be confirmed. Choose **Keep editing**, then **Check**, to see what the provider has.

A comment or description is saved as a [draft](#drafts-saved-on-this-computer), so quitting doesn't ask about it. `Quit without your draft?` appears only when this computer couldn't save it.

`Your tabs aren't saved` gives the reason, which stays on screen if you keep the pilot open. **Try again** is missing when the workspace file changed after the pilot read it, because the pilot won't overwrite those changes. You can quit without saving, or keep the pilot open and note which issues you had open.

Stopping the pilot with Ctrl-C or `kill` leaves no time to ask. The pilot saves your tabs and the draft of a comment or description. It drops any other unfinished change to an issue without sending it. If a save is already on its way, the pilot waits up to 10 seconds for it and never sends it twice. It then takes up to 3 seconds to finish saving issue trees on this computer. An account that you were still connecting is not saved, however you quit. When something is lost or unconfirmed, it says so in the terminal:

```text
Canopy Pilot was told to quit. Your unsaved change to an issue was lost.
Canopy Pilot was told to quit. Your draft couldn't be saved on this computer and was lost.
Canopy Pilot was told to quit before a save could be confirmed. Check the issue before you change it again.
Canopy Pilot was told to quit before an account change could be confirmed. The next time you open it, check Accounts for the change.
Canopy Pilot was told to quit before it could check your account. Nothing about that account was saved. Connect it again the next time you open the app.
```

If you were choosing **Reconnect** for a saved account, the message says that the account stays connected as it was:

```text
Canopy Pilot was told to quit before it could check your account again. The account stays connected as it was. To change that, choose Reconnect the next time you open the app.
```

If you don't want to wait, press Ctrl-C again or send another `kill`. The pilot then stops at once and prints nothing. Your saved files stay whole, because the pilot replaces each one in a single step, but you lose any changes it hadn't saved yet. A save on its way to GitHub or Jira may or may not arrive, so check the issue.

How logging out and the Dock behave:

- **Quit from the Dock, or log out, on macOS:** macOS asks the pilot first, so you get the same prompts. A prompt cancels the logout, so answer it and log out again. If the pilot only has to finish a save, macOS waits and then goes on by itself. That's usually a moment, but a provider that doesn't answer can hold up the logout for a minute, or two at worst. **Keep open** cancels the logout and lets the save go on. Automated tests cover the question macOS asks and the wait. Nobody has tried a real Dock quit or logout yet.
- **Log out on Linux:** untested. The pilot treats the signals a session normally sends as a request to stop, like Ctrl-C. Save your edits before you log out.

### Window size and position

The pilot reopens at the size and position you left it, maximized if it was. A maximized window that you quit in full screen reopens maximized. If the saved position is no longer on a connected display, the window opens fully visible on one that is. Wayland doesn't tell apps where their windows are, so there the pilot restores only the size and whether it was maximized.

The pilot keeps this in `window-v1.json` beside the workspace file. Delete the file while the pilot is closed to go back to the default window. The same folder holds an `instance` folder and `instance.lock`, which let a second launch find the open window. You don't need to remove them, even after a crash, unless the pilot says it [can't use the `instance` folder](#open-the-pilot-from-a-terminal).

### Coming from an earlier pilot

Earlier pilots kept workspaces in a folder named `Canopy Pilot` on macOS or `canopy-pilot` on Linux, next to the new one. The first time you open this version it copies that workspace file and leaves the original alone. Saved accounts need no copying. Both versions use the same Keychain or Secret Service item, though macOS may ask you to allow access again.

After the copy, the two versions keep separate workspaces. Changes in one don't appear in the other.

If the copy fails, Accounts says why and names the file or folder to check. You can still open issues, but new tabs and views aren't saved until the copy works. The app tries again each time it opens. If the old file is damaged and you don't need it, move it to another folder and reopen the app to start with an empty workspace. **Disconnect** also waits for the copy, so that an account's saved tabs can't come back later.

### Import from Canopy Electron

Bring your tabs, views and pinned issues from Canopy Electron. The import only reads Electron's file, so you can keep using both apps.

1. Connect the accounts you use in Electron under [Accounts](#manage-pilot-accounts). Sign-ins don't come along. On GitHub, choose the same repositories.
2. Go back to Accounts and choose **Import from Canopy Electron…**. The pilot reads Electron's `workspace.json` from its usual place. If the file isn't there, or you want another one, choose **Choose a file…** or **Choose another file…** and pick a `workspace.json` or a [backup you exported from Electron](../docs/workspace-backup.md).
3. Read the preview. It lists what comes along, what stays behind and why, and any account to connect first. Nothing changes until you choose **Import**, and **Cancel** or Escape leaves everything as it was.
4. Select an account and choose **Resume workspace** to open its tabs.

| What                                                                   | Comes along?                                                                                            |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Open tabs with their order, selection, folds, scroll, filters and sort | Yes. A backup has no selection, folds or scroll.                                                        |
| Pinned, recent and recently closed roots                               | Yes. The pilot remembers 20 recent and 20 closed roots for each account, and those you have come first. |
| Saved views of one root                                                | Yes. A view gets another name if its own is taken or can't be shown here.                               |
| Views of several roots, or of whole accounts                           | No. A view in the pilot shows one root.                                                                 |
| Theme, palette, text size and row spacing                              | Yes, except the ones you have already chosen in the pilot's Settings.                                   |
| Anything that belongs to a browser sign-in                             | No. Its ID in Electron doesn't say which Jira account it is.                                            |
| Columns, changed shortcuts, inbox, seen history and copy template      | No. The pilot doesn't have them yet.                                                                    |
| Issues of Electron's demo                                              | No. They're samples and belong to none of your accounts.                                                |

An import adds to what you have. It never closes a tab or removes a view, and importing the same file again adds nothing twice. If you connect another account later, import again to bring its tabs.

The pilot opens nothing in Electron's folder except `workspace.json`, and never the file with your sign-ins. A [separate profile](#use-a-separate-profile) follows the same rule. It doesn't look for `workspace.json` by itself, but you can choose it.

#### Undo an import

Choose **Undo import…** on Accounts. It works after a restart too. Undo puts back the accounts that the import changed, and your settings if it changed those. Work in other accounts stays. If you opened tabs, saved views or changed settings since the import, Undo lists what would go before you confirm.

You can undo only the latest import. Disconnecting an account removes it from Undo, unless a newer version of Canopy made the import. The pilot leaves that version's `import-v1.json` alone, so what it holds about the account stays in the file. If the pilot can't read your accounts, it offers Import and Undo again once it can.

If the app or the computer stops during an import or an undo, the next start gives you either everything from before it or everything from after it. The pilot keeps what Undo needs in `import-v1.json` beside the workspace file. It's plain text, like the workspace file, and goes away when you undo.

If Accounts says that `import-v1.json` is damaged, you can't undo that import. Your workspace is fine. Move the file to another folder and the message goes away. If a newer version of Canopy made the last import, update Canopy to undo it or to import again.

### Use a separate profile

Set `CANOPY_USER_DATA` to the full path of a folder to try something without touching your everyday accounts or workspaces.

```sh
CANOPY_USER_DATA="$HOME/canopy-trial" bazel run //native:pilot
```

The app creates the folder if the one above it exists. The profile starts with no accounts and never reads your everyday workspace, or the one from an earlier pilot. Its accounts go in their own Keychain or Secret Service item, named after the folder's path. Use the same path to come back to it. **Disconnect** each account before you delete the folder, because deleting the folder leaves its saved accounts behind.

The app refuses to start (exit 2) and says why in these cases:

- The path is relative.
- The folder above it is missing.
- The path is a file.
- The app can't write there.
- The path contains characters that aren't plain text (UTF-8).
- The path is one of the folders that hold your everyday Canopy, pilot or Electron data, or is inside one.
- The path is longer than about 90 characters, and the app can't read the folder you ran the command from.
- Your home folder is unknown, because `HOME` isn't set. The app then can't tell which folder holds your everyday data.

For example:

```text
Canopy Pilot did not start. CANOPY_USER_DATA needs a full path that starts with /. It is set to "trial".
```

## Edit a live issue

Live editing requires a saved account. It works the same on macOS and Linux.

**Your changes go to the issue on GitHub or Jira.** Use a saved account with permission to edit that issue. Choose **Enable edits** on a tree issue, check the account and scope, then choose **Enable** or **Cancel**. Press E or choose **Edit**. Compare the original with the new title or summary before choosing **Save**. Spaces at the start and end are removed when you save. Enter submits the form. Escape cancels. Returning to Accounts or quitting turns off editing.

The details of an issue you can edit show its status, assignee and labels, and in Jira its priority. Each has a **Change** button. The same changes are in [Commands](#keyboard-and-history):

| Command             | Where           | What it does                                                                 |
| ------------------- | --------------- | ---------------------------------------------------------------------------- |
| **Change status**   | GitHub and Jira | Lists the statuses the issue can have now and saves the one you choose.      |
| **Change priority** | Jira            | Lists the priorities the issue can have and saves the one you choose.        |
| **Change assignee** | GitHub and Jira | Finds people who can have the issue and saves the one you choose, or nobody. |
| **Assign to me**    | GitHub and Jira | Saves the connected account as the assignee. Not there if only you have it.  |
| **Change labels**   | GitHub and Jira | Marks labels. **Save** sends them all together.                              |
| **Close issue**     | GitHub          | Closes the issue with GitHub's default reason, completed.                    |
| **Reopen issue**    | GitHub          | Opens the issue again.                                                       |

Type to search the list. Down moves from the search field into it, and Enter chooses a row. In labels, Space marks a row too. Escape closes the list without saving and puts the focus back where it was. People and labels are searched at the provider once you pause typing. **Show more** reads the next ones.

The list first reads what the issue has now, and your change starts from that. If the tree shows something older, the list says `Changed since this tree was read.` If Jira offers the same status in two ways, each row also has the name Jira gives that way. Some Jira statuses need more information, such as a resolution. You can see them in the list but have to choose them in Jira. A GitHub issue with several assignees can only be reassigned on GitHub.

**Assign to me**, **Close issue** and **Reopen issue** save at once. If editing is still off, the question says what happens next, such as `Then vinnyputty/canopy#12 is closed.` or `Then TEAM-11 is assigned to Ada instead of Sam.`, and the button reads **Enable and assign**, **Enable and close** or **Enable and reopen**.

GitHub adds the new assignee first and then removes the old one. If only the first part works, the pilot says `NEW was added, but OLD is still assigned. Remove OLD on GitHub.` with both names.

### Write a comment or change a description

The details of an issue also have **Add comment** and **Edit description**. Both are in Commands too. If editing is still off, the pilot asks first.

- Enter starts a new line. ⌘Enter (Ctrl+Enter on Linux) adds the comment or saves the description. Tab moves to the buttons.
- GitHub shows your text as Markdown. For Jira, write plain text. A blank line starts a new paragraph. Everyone who can see the issue in Jira will see the comment.
- Escape or **Close** closes the card and keeps your [draft](#drafts-saved-on-this-computer). The details then say **Continue comment** or **Continue description**. **Discard draft** deletes it after a question.
- You can write while you're offline or signed out. Sending waits until you're back, and you choose when. A description has to be read first, so you can start one only with a connection.
- The number of characters left appears when you're close to the most that GitHub or Jira takes.

If a Jira description has formatting that Canopy can't keep, such as a list or bold text, the pilot says so and links to the issue. Edit it in Jira.

If someone else changed the description while you were writing, nothing is sent. You see their text beside yours, or above it in a narrow window. **Use my draft anyway** replaces the text you see. If it changes once more before that, you see the new one first.

If the pilot can't tell whether a comment arrived, your text is locked and **Check** looks for it. That still works after a restart. The pilot never adds the comment again by itself. A check can take two minutes to be sure that a comment wasn't added. Until then it stays unconfirmed. After that you can change the text and add it. If you added another comment to the issue since, the pilot can't tell the two apart when the words differ. Look at the issue on the provider's website, copy your text if you still need it, and use **Discard draft**.

A new Jira comment shows its time after the next update.

### If a change doesn't go through

If access is denied, use **Reconnect** with a token that can edit the issue. If the provider value changed, the pilot shows the current value. It keeps a title, summary or labels you were working on, and loads the other lists again. **Check** reads the issue again after an uncertain save. If it can't, it says why. **Retry** submits again after checking the original value. See [editing and recovery](editing.md) for the limits of conflict detection.

## Open a live tree

Run one command at a time on an unlocked Mac. The command builds and verifies a temporary Canopy Pilot app and opens one root with its descendants. It uses the GitHub CLI login or a temporary Jira token and keeps the tree in memory.

For GitHub, use the repository and root issue number.

```sh
bazel run //native:pilot -- github vinnyputty/canopy 159
```

For Jira, replace the example site and issue key. Run this in Bash. The subshell prompts for the email and token, keeps the token out of command arguments and discards both variables on exit. Omit `--scoped` for a classic token.

```bash
(
  read -r -p 'Atlassian email: ' email
  read -r -s -p 'API token: ' token
  printf '\n'
  printf '%s\n%s\n' "$email" "$token" |
    bazel run //native:pilot -- jira example.atlassian.net TEAM-123 --scoped
)
```

### Follow a linked issue

These controls also work when you open a tree from Accounts. The pilot shows one level of GitHub **Blocked by** and **Blocks** links or Jira relationships. Jira uses the site’s labels and marks incoming links with ← and outgoing links with →.

- Use Left and Right to fold and expand a branch. Press Enter to open or close the selected issue’s details.
- Select a linked row and press O, or open its details and choose **Follow**. The pilot reveals the issue in an open tree when possible. Otherwise it opens a new tab. If the issue is unavailable or outside the account’s scope, the pilot explains why and leaves your place intact.
- Press / to search. Escape returns focus to the tree. On an ordinary result, press O or choose **Reveal in tree**. On a linked result, O follows the link.
- Use ⌘[ and ⌘] (Ctrl+[ and Ctrl+] on Linux) to go Back and Forward. Each restores the search, folds, selection, details and scroll position. ⌘W (Ctrl+W on Linux) closes the active tab when another is open. Back can reopen a closed tab.
- Choose **Refresh** or press ⌘R (Ctrl+R on Linux) with focus in the tree to update just the active tab. A failed read leaves the previous tree visible with a warning. Choose **Retry** to try again.
- Close the window to end the session. Trees you opened from a saved account stay [on this computer](#issue-trees-saved-on-this-computer). The launcher removes the temporary app and exits 0. If the pilot can’t start, it prints the reason and exits nonzero.

The readers use GET requests and the [limits of large trees](#large-trees-and-parts-that-cant-be-read). GitHub includes available comments. Jira uses Electron’s tree reader and loads up to ten pages of comments per issue. Descriptions and comments show headings, lists, quotes, code and link text. If a comment page fails, earlier comments stay visible with a warning. Direct launches stay within the original GitHub repository or Jira site. They skip edits, account storage and importing a workspace. Run `bazel test //:jira_read_test` for synthetic Jira responses.

### Large trees and parts that can't be read

If part of a tree can't be read, the pilot opens the rest and marks what is missing. This is the same for trees you open from Accounts.

| What                                        | GitHub                                                                                                 | Jira                                                                                                                                             |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Issues in one tree                          | The first 1,000, level by level.                                                                       | The first 1,000, level by level. A tree that needs more than 64 requests to list its issues also stops early.                                    |
| Sub-issues you aren't allowed to read       | The issue above them is marked. All other issues open.                                                 | The pilot stops there. It marks the issues whose children it hadn't read yet.                                                                    |
| Sub-issue in a repository you didn't select | Its row shows what GitHub lists under the issue above it. The pilot asks GitHub nothing more about it. | Doesn't apply.                                                                                                                                   |
| Comments                                    | Up to 1,000 for each issue.                                                                            | Up to 1,000 for each issue. One update makes at most 128 requests, so in a tree of more than about 120 issues some comments are filled in later. |
| Linked issues in each direction             | Up to 1,000 for each issue. The rest are marked as unavailable.                                        | All that Jira lists on the issue.                                                                                                                |

| What you see                                                          | What it means                                                                                                                                                                                                   |
| --------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `This tree has more than 1,000 issues. Canopy shows the first 1,000.` | Open a smaller part of the tree to see the rest.                                                                                                                                                                |
| `Some issues or links are unavailable`                                | At least one row has a mark, or a linked issue couldn't be read.                                                                                                                                                |
| `Children unavailable` or `Some children unavailable` before a title  | This account can't read the issue's sub-issues, the list changed while it was read, an issue in it is already shown elsewhere, or the tree reached 1,000 issues. The issue may have more children than you see. |
| `Comments unavailable` or `Some comments unavailable` before a title  | GitHub refused the comments, or there are more than 1,000. The rest of the tree isn't affected.                                                                                                                 |
| `Repository not selected` before a title                              | To read more about the issue, choose **Reconnect** and add its repository.                                                                                                                                      |

You can [edit](#edit-a-live-issue) the issues in such a tree, marked or not. The marks stay after a save. The one exception is an issue marked `Repository not selected`. It has no buttons to edit it, and Commands says `This issue’s repository isn’t selected for this account.` A draft you had for it stays on this computer until you add the repository.

While part of the tree is missing, **Next tasks** says that its list is incomplete. Missing comments alone don't cause that. The copy for offline use keeps the marks.

Trouble that may pass never removes issues. If the connection drops, the provider has an error or asks Canopy to slow down, or your sign-in expires, the pilot keeps the last good tree and tries again later. If you lose access to a part for good, the next update removes that part and marks the issue above it.

With a saved account, the pilot reads six GitHub lists at a time. It reads at most 850 lists a minute for all trees and links of the account together, because GitHub makes an account wait after 900. A tree you open directly with `bazel run //native:pilot -- github` is read one list at a time. A first read of 1,000 issues can take a minute or more if most of them have comments. Later updates are lighter on the hourly limit, because GitHub doesn't count unchanged answers.

## Check live GitHub access

This separate command uses the existing GitHub CLI login for github.com. Use it only for a repository and issue tree you can read. The command makes GET requests. The account may have broader permissions. The desktop sample and `bazel run //native:check` stay offline.

```sh
bazel run //native:check-live -- github vinnyputty/canopy 159
```

Replace the repository and issue number to test another root. The command reads the root, same-repository sub-issues and available comments twice. It searches by issue key and checks that the native model refreshes the selected issue, its contents and the ordered hierarchy. It keeps responses in memory and skips dependency links, edits and the Electron profile. It requires the locked Rust dependencies to be available locally.

Success prints a count such as `Live read passed: 18 issues, 0 comments, 2 reads` and exits 0. A failed read or inconsistent result prints `Live read failed` with a reason and exits nonzero. Check the login, repository and issue number. If someone changed the hierarchy during the check, rerun it. The check fails if any part of the tree is missing. That includes trees over 1,000 issues, sub-issues in another repository, an issue that appears twice, and sub-issues or comments that GitHub refuses. It also fails if an issue has more than 1,000 comments, or if GitHub lists fewer or more sub-issues or comments than it counts.

## Check live Jira access

Use the Jira Cloud site name and root issue key. Supply the Atlassian email and API token as two lines on standard input from a private credential source. This example prompts in a Bash subshell. The token stays out of shell history and command arguments.

```bash
(
  read -r -p 'Atlassian email: ' email
  read -r -s -p 'API token: ' token
  printf '\n'
  printf '%s\n%s\n' "$email" "$token" |
    bazel run //native:check-live -- jira example.atlassian.net TEAM-123 --scoped
)
```

Replace `example.atlassian.net` and `TEAM-123`. Keep `--scoped` for a scoped token. The command discovers the site’s cloud ID before authenticating with Atlassian. Omit the flag for a classic token. A login failure on the wrong route can look like an unavailable issue.

The command reuses Electron’s Jira provider for the hierarchy and sends only GET requests. It skips ranking permissions and passes two snapshots to the native model in memory. It searches for a deepest issue and checks its ancestors, selection, refreshed fields and parent order. It reads up to 1,000 issues and allows 64 provider calls per snapshot. The two reads share a 60-second network deadline. The command leaves the Electron profile alone.

A successful leaf check prints `Live read passed: 1 issue, 2 reads` and exits 0. That count covers issues visible to this account. On failure, expect `Live read failed` with a reason and a nonzero exit. Check the site, token type, access and issue key. Use `bazel test //:jira_read_test` to exercise the provider with synthetic responses and no credentials.

## Try GitHub offline

1. Choose **GitHub trial** at the bottom of the window. **Cancel** leaves the sample open. **Connect** starts a separate session as the simulated account `trial-user`. No token is needed.
2. In `team/relay#419`, read the labels and comment. Follow **Blocked by** to `team/storage#514`, then go Back. Search for `checksum` to see both paths, including the child from another repository.
3. **Refresh** replays the [bundled responses](fixtures/github.json). If a refresh fails, the previous tree stays visible and a message appears at the bottom. The tests simulate unavailable issues, rate limits and expired access.
4. **Disconnect** restores the sample’s tabs, history, search, open details and scroll position. Quit the sample and open Electron as usual to return to your saved workspace.

The trial keeps a simulated authorization in memory. It has no token entry, credential files, keychain calls or workspace exports. Tests simulate denied keychain access and a missing Linux Secret Service. They do not verify OS storage or live permissions.

Electron supports [GitHub.com fine-grained tokens](../docs/github.md) for one account and owner with selected repositories. The trial checks a simulated account and issue reads for both repositories. Any trial edits stay in memory. Electron also supports [Jira Cloud classic and scoped API tokens](../docs/connections.md) and [optional Atlassian OAuth](../docs/oauth.md). The [pilot account window](#manage-pilot-accounts) supports tokens for both providers. The trial cannot import or replace Electron credentials.

## Try Jira offline

1. Choose **Jira trial**. **Cancel** leaves the sample in place. **Connect** opens Relay with `REL-419` selected. Its details show Mira Chen, High priority, a description and Sam Lee’s comment.
2. Press O to follow the blocker to `STORE-514`. Storage uses its own priority field. Check that the titles and statuses beside `STORE-999` and `STORE-1000` line up. Go Back to Relay.
3. Search for `checksum`. Switch to Graph, move down twice and return to Outline. The selection moves from `REL-423` to `REL-428`.
4. **Refresh** reads the fixture again. A failed or incomplete refresh keeps the previous tree. **Disconnect** returns to the local sample with its tabs, query, history, selection, folds, open details and scroll position intact.

Like [Electron’s Jira reader](../docs/jira.md), the trial follows parent relationships across pages in the order Jira returns and shows links one level deep. “Children unavailable” marks a branch whose child list could not be read. A successful empty result has no warning. The trial reads both directions of blocker links and displays supported document text without opening links or loading media. It ignores late responses after cancellation or a newer refresh. The fixture covers two projects and assumes ranked results. Electron’s fallback sort when Rank is missing and reconciliation after writes remain outside this trial.

## Try a change

1. Connect to **GitHub trial** or **Jira trial**. Both start read-only. Select a regular issue in Outline or Graph. If you’re on a linked row, follow it to its owning tree first.
2. Choose **Enable trial edits** or press E. **Cancel** leaves the trial read-only. **Enable** allows edits until you disconnect.
3. Choose **Edit** or press E again. Change the GitHub **Title** or Jira **Summary**. Enter or **Save** confirms the change and removes spaces at the start and end. Look for “Saved in this trial”. Refresh and revisit the issue to check the new value. Open the details and choose **Change** to try [the other fields](#edit-a-live-issue).
4. Escape or **Cancel** closes the field if saving would change nothing, such as when you only added spaces at the start or end. Otherwise, **Keep editing** or Escape returns to your draft. **Discard** or Enter drops it.
5. Choose **Add comment** or **Edit description** in the details, or in Commands. [Writing](#write-a-comment-or-change-a-description) works as in a live issue, but drafts stay in memory and go when you disconnect or quit.
6. **Disconnect** clears the trial permission and changes, then restores the original sample. Quitting also discards edits. The app never writes to GitHub or Jira.

The local sample, linked rows and stale trees have no edit control. Refresh a stale trial or reconnect after access expires. The [editing and authoring decisions](editing.md) cover simulated errors, safe retries and work that stays on the provider website.

## Rehearse profile recovery

Run `bazel run //native:check`. The check copies a synthetic workspace into a temporary directory. It prints the transfer preview before applying the copy. A successful run includes these lines.

```text
Recovery preview: transfer two roots, tabs, settings and saved views. Keep selection, folds and scroll local. Skip credentials and issue caches.
Profile recovery passed
```

A failure names the step and exits nonzero. The check removes its temporary files. You can run it again without copying or resetting a profile.

The rehearsal uses [Electron’s version 1 backup format](../docs/workspace-backup.md) and import planner. It maps the sample Jira and GitHub connections to distinct test destinations and back. The portable file carries root keys, tab order, active tab, settings and saved views. A separate local version 1 file holds selection, expanded rows and scroll position for each tab. Recovery matches the tab ID, connection and root before restoring that position. Credentials, cached issues and seen history stay out of both files.

The check migrates older version 1 settings, rejects damaged files, unknown fields and unsupported versions, and verifies the previous file survives interrupted staging and failed replacement. Rollback restores the previous bytes, refuses to erase later edits and can run twice.

The packaged app starts with the same two sample roots on every launch. Returning users start fresh, even after running the rehearsal. Opening Electron again uses its existing workspace. The sample has no import. To bring a workspace into the pilot, see [Import from Canopy Electron](#import-from-canopy-electron).

### Rehearse an import

See what an import of a real file would do without opening the app or connecting an account.

```sh
CANOPY_IMPORT_FILE=/full/path/to/workspace.json bazel run //native:rehearse-import
```

It treats every token and GitHub account in the file as connected, prints the preview, then imports and undoes the import in two temporary profiles: an empty one and one with work in it. It exits nonzero if anything doesn't come back exactly, or if the file can't be used. It only reads your file, and deletes the temporary profiles.

## Keyboard and history

Press `/` to search by key, title, status or person. Search shows the paths to matches, including folded branches. Clear the field to restore the folds. In the Filters, Sort and Roots menus, use Up, Down and Tab to move, Space to choose and Escape to close. Escape returns focus to the tree. While you type in any field, single letters are only text.

On Linux, shortcuts use Ctrl where macOS uses ⌘. **Help** (H) lists the ones for your computer.

| Action                                                      | macOS                | Linux                         |
| ----------------------------------------------------------- | -------------------- | ----------------------------- |
| Switch between Outline and Graph                            | G                    | G                             |
| Open or close Next tasks                                    | N                    | N                             |
| Go back                                                     | ⌥←, ⌘[ or Backspace  | Alt+Left, Ctrl+[ or Backspace |
| Go forward                                                  | ⌥→ or ⌘]             | Alt+Right or Ctrl+]           |
| Refresh the current tree                                    | ⌘R                   | Ctrl+R                        |
| Find issues or people                                       | /                    | /                             |
| Open the filters                                            | F                    | F                             |
| Show or hide done issues                                    | D                    | D                             |
| Open the sort choices                                       | T                    | T                             |
| Clear the search, filters and Hide done                     | R                    | R                             |
| Select the issue above or below                             | ↑ or ↓               | ↑ or ↓                        |
| Select the first or last issue                              | Home or End          | Home or End                   |
| Open or close details                                       | Enter                | Enter                         |
| Close details                                               | Esc                  | Esc                           |
| Scroll a long description                                   | Page Up or Page Down | Page Up or Page Down          |
| Fold children, or go to the parent                          | ←                    | Left                          |
| Unfold children, or go to the first child                   | →                    | Right                         |
| Follow the selected issue’s link                            | O                    | O                             |
| Filter by the selected issue’s status, or clear that filter | S                    | S                             |
| Edit a title or summary, or ask to turn editing on          | E                    | E                             |
| Show the selected task in Outline                           | Enter                | Enter                         |
| Switch to a tab by its number                               | ⌘1 to ⌘9             | Ctrl+1 to Ctrl+9              |
| Close the current tab                                       | ⌘W                   | Ctrl+W                        |
| Reopen the last closed tab                                  | ⇧⌘T                  | Ctrl+Shift+T                  |
| Pin or unpin the current root                               | P                    | P                             |
| Open the list of roots                                      | B                    | B                             |
| Show or hide linked issues in the sample                    | L                    | L                             |
| Open the GitHub trial of the sample, or disconnect          | ⇧⌘G                  | Ctrl+Shift+G                  |
| Open the Jira trial of the sample, or disconnect            | ⇧⌘J                  | Ctrl+Shift+J                  |
| Start the trial                                             | Enter                | Enter                         |
| Don’t start the trial                                       | Esc                  | Esc                           |
| Leave Next tasks or Help                                    | Esc                  | Esc                           |
| Save a new title or summary                                 | Enter                | Enter                         |
| Stop editing                                                | Esc                  | Esc                           |
| Add the comment or save the description                     | ⌘Enter               | Ctrl+Enter                    |
| Open the issue typed on Accounts                            | Enter                | Enter                         |
| Cancel, or go back to Accounts                              | Esc                  | Esc                           |
| Open or close Commands                                      | ⌘K                   | Ctrl+K                        |
| Open Settings                                               | ⌘,                   | Ctrl+,                        |
| Open or close Help                                          | H or F1              | H or F1                       |
| Quit Canopy Pilot                                           | ⌘Q                   | Ctrl+Q                        |

Following #514 opens its details in Storage and reuses that tab if it’s open. Back and Forward restore the query, folds, selection, open description, view and scroll position. They can reopen a closed tab. Canopy keeps the last tab open. If a destination is missing or fails to load, the message appears at the bottom and the current view stays put.

Descriptions use plain text, including the readable text from formatted content. Empty, pending and failed descriptions show “No description”, “Loading description…” and “Description unavailable”. These cases and partial provider results use test data only.

## What the checks cover

The model tests cover a 20,000-level hierarchy, overlapping pages, missing parents, duplicate keys across connections, repeated occurrences and cyclic links. The replay checks both window sizes, keyboard focus, tab history and scroll restoration. At 1000 × 650, toggling #419 moves #423 by 36 logical pixels. Moving down one row leaves #423 in place.

Like the [Electron GitHub smoke test](../tools/smoke-github.mjs), the native replay checks repository boundaries, sub-issues, directed dependencies and related issues. The native trial uses two fixed issue roots. Repository-wide browsing, live pagination, provider writes and older-comment controls remain outside the trial. In the fixture, each outer array entry represents one response page. An omitted collection represents an empty result.

The accessibility test inspects GPUI’s rendered tree, including the active row, level, selection, expansion, search field, tabs, relationship labels and description states. Live screen-reader checks with VoiceOver, NVDA and Orca, OS zoom and contrast settings, and reduced motion remain open. See the [paired desktop measurements](../docs/gpui-baseline.md#large-tree-interactions) and [cutover recommendation](acceptance.md#cutover-recommendation).

## Toolkit scope

GPUI Kit 1.1.0 supplies the application, theme, assets and search input. Its tree delegates to `gpui-base`’s `uniform_list`. Opening a body changes one row’s height, so the outline uses GPUI’s variable-height list. The graph and fixture actions are local to the sample.

The lockfile pins the official GPUI release (`gpui` 0.3.0). The Kit, component, assets and backend crate manifests declare Apache-2.0. Before distributing anything, review platform support, transitive dependencies, bundled asset licenses and required notices.
