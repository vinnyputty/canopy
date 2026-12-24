# Canopy desktop acceptance review

**Canopy, the native app, is the default on Apple Silicon Macs and x86-64 Linux since December 24, 2026.** The reviews below are older. They compared an earlier build with Electron, which was still the default then. The native app can follow a blocker and return to the same place, and it finds both checksum issues in the shared sample. The [live app](#live-desktop-use) supports saved workspaces and opt-in edits of titles, summaries, status, priority, assignee and labels. Direct launches are read-only. The [local package comparison](../docs/gpui-baseline.md#local-macos-arm64-package-sizes) covers bundle and ZIP bytes. In the first [live review](#live-review-on-december-20-2026), the reviewer found the native blocker link without help. Electron needed a hint. In the [continuous desktop comparison](../docs/gpui-baseline.md#live-startup-and-memory), the probe saw #419 about half a second after launch in both apps. Electron reached #417 sooner in all five measured pairs. The probe spent longer waiting to click Native safely. With [10,101 issues](../docs/gpui-baseline.md#large-tree-startup-and-search), Native reached the selected issue and displayed filtered rows sooner in all five pairs. Native used less resident memory in both studies.

## What passed on December 20, 2026

I ran the native sample and the unchanged Electron model at `fc8bf086015d52626e42ea3b72f9357b8e0dc8ef` on an Apple M1 Mac running macOS 27.0.1. From the repository root, run these commands in order with the [build prerequisites](README.md#build-and-test).

```sh
bazel run //native:check
bazel run //native:compare
```

The first command reads the same [bundled GitHub responses](fixtures/github.json) through [Electron’s provider and renderer functions](../tools/offline-workflow.mjs) and the [native offscreen replay](src/desk/replay.rs). It prints `Offline workflow passed` after both succeed. A workflow mismatch names the app and step, shows the expected and actual values and exits nonzero. The second command checks ordered results before timing either model. Both commands exit zero on success.

| Task                                  | Evidence                                                                                                                                                                                                                                         | What remains open                                                                               |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- |
| Find both checksum issues             | Searching `checksum` keeps two paths under Relay #400. Sync engine #402 → Recover interrupted transfers #419 → **Storage #423** crosses repositories. Client updates #410 → **Relay #428** stays in Relay. Both models preserve that order.      | Can a reader tell the two results apart at a glance?                                            |
| Inspect a blocker                     | Both find #419 blocked by Storage #514 and reuse Storage #500 → Chunk storage #512 → Persist upload offsets #514.                                                                                                                                | Compare discovering the relationship in Electron’s preview and the native inline body.          |
| Return to Relay                       | Back restores #419, the folded Client updates branch and a nonzero scroll position. Electron returns the tab ID associated with the `team/relay` query. GPUI restores the actual query, body and list offset at 640 × 380.                       | Electron’s query lives outside its history model. Verify its input, focus and scroll on screen. |
| Handle a missing issue or failed load | Electron rejects an unknown target and a missing fixture read. GPUI reports an unavailable target and preserves position and history. Provider tests cover failed setup and a failed refresh with the previous tree retained.                    | Check whether the explanation and retry action are clear.                                       |
| Read and navigate                     | Native replay covers 1000 × 650 and 640 × 380, Graph round trips, keyboard navigation, accessibility tree state and column alignment across #999 and #1000. At 640 × 380 the open GitHub body shows the blocker and comment above the footer.    | Check legibility, zoom, contrast, reduced motion and screen readers on each desktop.            |
| Work with large roots                 | All eight [comparison fixtures](../docs/gpui-baseline.md#search-with-prepared-text) passed, including 2,001 levels, repeated targets and 1 MiB descriptions. Rust filtered the six large trees faster. Electron produced unfiltered rows faster. | The model timer excludes preparing the search index, drawing, input latency and provider work.  |

The check prints the capture directory. Review `github-compact.png`, `checksum.png`, `storage.png` and `compact-graph.png` there. Only the GitHub sample uses repository-qualified keys. The local sample uses short keys.

## Live review on December 20, 2026

One person drove Electron first, then Native, using the [offline review pair](review.md) with manifest SHA-256 `59b804f9a4bfc33f4095890b6333ed5ca4017e8ad195e40a9d3d52783291d17c`. The same person already knew the destination by the time they tried Native. This session tells us where they needed help. It cannot establish which app is faster.

- **Find the blocker.** The reviewer couldn't tell how to find what blocked #419 in Electron. With guidance to press Space, inspect relationships and show the blocker in the tree, they reached Storage #514. They found Native’s inline link clear without a hint. Both apps reused Storage and showed #500 → #512 → #514.
- **Return to Relay.** Back met the reviewer’s expectations in both apps. Electron returned to the top of #419’s preview after the reviewer had scrolled to Blockers. Native reopened the inline details. At 920 × 600, both kept the `team/relay` query and the reviewer found the controls clear. Electron clipped the end of the selected title with the preview open. The reviewer confirmed Client updates stayed folded after clearing the query.
- **Search.** Electron showed Storage #423 under #402 → #419 and Relay #428 under #410. The reviewer reported no difficulty with the matches.
- **Native at minimum size.** The reviewer reported no difficulty following the paths or telling the repositories apart. The final window showed Client updates folded and the query cleared. The filtered results and exact scroll offset on return were not independently observed. No browser switch was reported in either app.

### Limits of this pair

Both apps started with Relay and Storage open, #419 selected and closed issues visible. Electron opened at 1000 × 650. Native requested that size for its content, so the outer window measured 1000 × 682. We matched the outer windows at 1000 × 650 and 920 × 600. Native’s 640 × 380 minimum measured 640 × 412 with its title bar.

**The two trees differed.** Native showed nine issues under Relay, counting the root. Electron showed eight. The [fixture](fixtures/github.json) puts #421 on a second page after two children of #402. [Electron](../src/main/github.ts) requests 100 items and stops on a short page. [Native](src/github.rs) reads every recorded page. The blocker and both checksum paths were present. The first review missed this discrepancy because it checked only selected paths.

Electron exited on the initial launch. Starting the executable with `ELECTRON_RUN_AS_NODE` unset for that process opened the window. The demo footer kept saying “Loading the sample workspace…” while the tree was usable. After a normal quit, 20 KB of temporary session and network state remained. We removed that directory and confirmed both apps had closed.

Neither app showed a failed load during the session. The recovery checks remain automated. That session did not test keyboard-only navigation, assistive technology, performance or live accounts.

### Offline follow-up

The [review adapter](../tests/fixtures/review-data.ts) now serves the recorded issues in pages of the requested size. Preparation checks every repository key and depth in [tree order](fixtures/github-order.json) against both models. All nine Relay issues and six Storage issues matched. Removing #421 from a disposable copy made the check fail.

Electron’s guided tour runs only with the demo connection. The review build uses its own offline connection. Its [cleanup helper](../tools/review-profile.cjs) waits for the parent to exit before removing the temporary profile. Under Node, the packaged helper removed a file written during shutdown, tolerated an already removed directory and refused to delete a replacement.

### Live recheck on December 20, 2026

All three fixes passed. We verified manifest `16ecb6d2c01a03cb36368ddcbc50bea670695bb72f19ffd63534baf447f6aca4` before and after the session. We opened Electron first and quit it before opening Native.

Both apps opened Relay with #419 selected and Storage available in a second tab. Both showed the same nine tree issues in order, including #421, Preserve local edits on reconnect, under Sync engine. Native also showed two linked rows. Electron’s guided tour footer was absent.

We launched Electron with `ELECTRON_RUN_AS_NODE` unset and an empty temporary directory dedicated to this run. Its profile contained network state while the app was open. Electron exited with status 0 and its helper removed the profile without intervention. The directory was still empty after Native quit.

Electron logged `sandbox_extension_issue_file` with “Operation not permitted” for the helper’s missing `Contents/Resources` directory. The window rendered and the checks passed. The cause remains open. This session covered startup and cleanup only. We did not measure performance or repeat the human tasks.

## Native keyboard and accessibility on macOS

The verified small pair used manifest SHA-256 `5b4e3dfe9dd3c81e4b3ce3bb0cc8f9598ecaa07869ee328fbd411e9686e5b4c0`. We sent keys to its Native window and read that process’s macOS accessibility tree. The outline reported #419 selected and focused, the two tabs by name, a labeled search field and a “Blocked by” button for Storage #514. O moved selection and focus to #514. Option-Left brought both back to #419. G switched to Graph and back with #419 selected. N opened Next tasks with the blocker and ancestry in the selected item. H opened Help. Escape from each panel returned focus to #419. The process quit cleanly, left its temporary directory empty and passed bundle verification again.

The GPUI tests assert level and expansion. The macOS rows we queried did not return disclosure level, disclosing or expanded values. AccessKit maps list options to static text on macOS. The selected task returned `AXSelected=1` and `AXFocused=0`. Check those gaps with VoiceOver before relying on the announced hierarchy or list navigation. We left system settings alone.

### Recheck with GPUI 0.3.0 on December 23, 2026

We opened the offline sample built with GPUI 0.3.0, then the same sample built with the earlier `gpui-pre` 0.3.16, and read both accessibility trees on macOS arm64. Each window had the same 55 elements, with matching names, roles, selection and focus. #419 was selected and focused in both. Outline rows still omit disclosure level, disclosing and expanded values.

Two things differ, because GPUI 0.3.0 uses an older AccessKit (0.24.1 instead of 0.25.2):

- **Next tasks rows** carry their text in `AXTitle`. The earlier build used `AXValue`. They are still static text with the same wording and selection. Check with VoiceOver that each row is read aloud.
- **Elements without a subrole**, such as ordinary buttons, now report `AXUnknown`.

In both builds the tree stayed empty for at least 12 seconds while the sample was in the background. It filled in about half a second with the sample in front. We didn't resend the keyboard sequence above to the new window. The offscreen replay covers those keys.

The 18 replay screenshots matched the earlier build pixel for pixel on macOS arm64 and on Ubuntu 22.04 x86-64. Disposable Keychain and GNOME Keyring entries passed write, read, stale-change refusal and deletion. We didn't open a saved account or the Linux window with this version.

### Selected rows in Next tasks and Accounts

On December 23, 2026, we changed both panels to report their selected row as focused. The offscreen tests read GPUI’s accessibility tree and passed for these cases:

- **Next tasks inside a tree.** Focus starts on the selected task and follows Up and Down. With no unfinished issues, it stays on the panel, named “Next tasks”. The selected task keeps focus when you scroll it out of view.
- **Next tasks from Accounts.** Focus follows Down and End through 200 tasks.
- **Accounts.** The selected account has focus when you cancel back to the list. Up and Down move between accounts and scroll the selected one into view. Enter moves to that account’s issue field. While you type there, focus stays in the field and Enter opens the issue.

On the Mac desktop, a first live check failed. macOS reported the window as the focused element, never the selected row. GPUI 0.3.0 focuses a new window before screen readers can hear about it, and doesn't pass macOS's question about focus on to the view that knows the answer. Canopy now does both.

We repeated the check on macOS arm64 with the offline sample. The selected row was the focused element from launch. It followed Up and Down in the outline and in Next tasks, returned to the outline on Escape, and stayed correct after switching to another app and back. With VoiceOver on, the selected Next tasks row was the focused element too. In the Accounts list, with sample accounts, focus followed Up and Down between accounts. Still to do by ear: check that VoiceOver reads each row aloud.

In the list of commands, the offscreen tests found focus on the chosen row while Up, Down, Page Up, Page Down, Home and End moved through it. Typing moved focus back to the text field. In the real window on macOS arm64, we checked typing, Enter and Escape. We haven't checked moving through the results there, or this list with VoiceOver or Orca.

### Contrast

Using the solid sRGB fills, the outline connector has 4.94∶1 contrast on a selected row and 8.12∶1 on the ordinary background. The standard graph border measures 5.00∶1 against the panel and 3.43∶1 against its hover fill. These spot checks cover neither every state nor text rendered under system display overrides.

## Live GitHub read on December 20, 2026

The [command-line check](README.md#check-live-github-access) used the existing GitHub CLI login to read Canopy #159 and its 17 descendants twice. Both snapshots agreed on issue order and parentage. Search and refresh kept the selected issue. The tree had zero comments, so only synthetic tests covered comment pagination. The check exercised the native model. Desktop sign-in, credential storage and live dependency links remain unverified.

## Live Jira read on December 20, 2026

The [Jira command](README.md#check-live-jira-access) reused Electron’s provider with a scoped token. The first root had no visible children. A second root returned 33 visible issues on both reads. The ordered issue IDs and parent relationships matched. The native model found a deepest issue by key and kept its ancestors visible in order before and after refresh. It retained the selection and query and returned no rows for an unmatched query.

The live run did not record page counts. Synthetic tests cover multiple child pages, rejected credentials and malformed responses. These checks excluded descriptions, comments, desktop sign-in and writes.

## Live desktop use

On December 20, 2026, we ran the [desktop commands](README.md#open-a-live-tree) on macOS arm64, one verified app at a time. GitHub used the existing CLI login. Jira used Electron’s provider and a temporary scoped token. Both loaded descriptions.

In each window, targeted keystrokes folded the root to one visible row, expanded it, selected a child, searched by key and opened details. Reveal cleared the query. Back restored the query and selected child. Refresh completed with both intact. We checked the macOS accessibility tree and closed each app. Both commands exited 0 and removed their bundles. We removed the temporary Jira credential files.

These automated checks establish that the controls worked. They do not measure readability, verify every description against its source or cover screen readers. Offscreen tests cover failed refresh, recovery and disabled edits. The [Accounts window](README.md#manage-accounts) passed offscreen tests with simulated sign-in, cancellation, denied storage, expired access and confirmed removal. A separate disposable Keychain test verified update, stale-change refusal and deletion.

### Linked issues in Canopy

We tested navigation offline with simulated GitHub and Jira responses. Both tests followed a link across a repository or project boundary, refreshed the destination and returned to a folded, filtered source. They also checked a refused request, an interrupted request, reuse of an open tree and reopening a closed tab through history. The GitHub issues shared a number across repositories. The Jira tests checked incoming and outgoing labels.

On December 20, 2026, the macOS app opened a linked Jira issue in another project on the same site. Refresh kept the destination selected. Back restored the source search, selection and Follow button. Forward returned to the destination. After we closed its tab, Back reopened it. We repeated the link from the first tab.

GitHub reported no dependencies on Canopy #159 or its 17 children. All 97 visible issues in the repository had zero dependencies, so live GitHub Follow was skipped. We left the issues unchanged.

Revealing Canopy #174 cleared the search but left the selected row below the visible part of the tree. Following a Jira link back to an open tree reproduced the problem. Canopy now uses the destination row to position the list after a jump. On the rebuilt app with GitHub, #174 was visible and selected after Reveal, Forward and refresh. Back restored the query and selection.

On the rebuilt app with Jira, the reverse link revealed the selected issue in the original tree. It stayed visible after Forward and refresh. Back restored the linked row in the other project’s tab, including its Follow button. Closing and reopening that tab through history restored the same selection.

The rebuilt app needed macOS Keychain approval to read the saved Jira account. After approval, we quit and relaunched the same build. It reopened the account and repeated the round trip without another prompt. A different build may require approval again.

### Saved workspaces and triage

The offline check uses disposable files and fake accounts to verify named filters, resume, cross-account task selection and disconnect. It checks for damaged files, stale saves and unavailable roots. Fake providers exercise the GitHub title and Jira summary requests, including denied writes, changed values and lost acknowledgements. Intentional conflicts and timeouts use fake providers.

The direct GitHub launch opened Canopy #159 with editing disabled. Fold, expand, search, reveal, Back and refresh preserved the expected selection and query.

On macOS, the saved Jira account opened a tree and showed comment text in the details. After a normal quit, Canopy opened Accounts without another Keychain prompt. **Resume workspace** restored the search, selected row and open details. The workspace file had owner-only read and write permissions. A named view reapplied the search. We removed the test view and kept the account and its open root.

**Next tasks** listed 16 entries. Opening a visible child cleared the search and selected the matching issue in the tree. The macOS accessibility action on an offscreen entry reported success but left the list open. The automated scroll did not bring that row into view. Manual scrolling and activation of that entry remain unverified. The two-account check used synthetic accounts.

### Daily use

The [Finder package](README.md#open-and-package-canopy) passed the provider tests with its bundled Node runtime. In a disposable directory, replacing build 1 with build 2 and returning to build 1 preserved valid signatures. An injected install failure and an interruption after moving the original app both restored build 1. When we also forced restoration to fail, the packager retained the previous app and printed its path.

We opened the standalone app at the same path on macOS arm64, upgraded from build 1 to build 2 and rolled back to build 1. After Keychain approval, build 2 resumed the saved Jira root with an empty search, 14 visible rows and editing off. Build 1 restored the same state after rollback. Neither required reentering the Jira token. Returning to the same build 2 triggered another Keychain prompt even though its code directory hash matched the first launch. After approval, build 2 again resumed the same root with 14 visible rows, an empty search and editing off. This check covers ad hoc signatures only.

The offscreen keyboard check uses 200 tasks in a 640 × 380 window. It checks selection and scrolling at both ends, page navigation and Escape. The two-account test reorders the list before refresh and opens the retained selection with Enter.

For GitHub, a temporary in-memory account used a fine-grained token for this repository. The account code appended ` [test]` to the title of Canopy #159 and immediately restored the original. Both saves passed readback. A fresh tree read and a separate comparison of the original and final title hashes confirmed restoration. This exercised the provider path outside the window.

In the standalone app, End scrolled the last of 16 Jira tasks into view. Page Up, Page Down, Home and both arrow keys moved the selection. Enter opened the intended child from a row that had started offscreen. The check used the keyboard. Direct accessibility activation of an offscreen row remains unverified.

We enabled edits for the saved Jira account in the Canopy window, appended ` [test]` to the approved root’s summary and saved. The provider readback confirmed the temporary value. We reopened the editor, removed the suffix, saved again and verified that the editor showed the original summary. A refresh kept the root selected. Both providers may retain edit history and notifications.

### Automatic refresh and saved trees

These checks use fake accounts, a fake clock and disposable folders. They cover when each tree updates, request limits on one of two accounts, an expired sign-in, lost and restored connections, and answers that arrive late or incomplete. They check that your place survives issues being added, removed, moved and renamed, that updates wait for an open edit or a save, and that editing is off while a save would fail. For saved trees they cover resuming offline, damaged and oversized files, size limits, file permissions, and Disconnect.

- [ ] Leave a live GitHub tree and a live Jira tree open for an hour. Check that both stay current without reaching a request limit.
- [ ] Turn Wi-Fi off and on with a live tree open. Check the messages and that the tree updates when the network returns.
- [ ] With VoiceOver on, check that an update with no changes says nothing.

### Comments, descriptions and drafts

These checks use fake accounts and disposable folders. They cover each refusal and failure in [Saving and recovery](editing.md#saving-and-recovery), one send per choice, drafts after closing, quitting, a stop signal and a restart, damaged and newer draft files, a disk that refuses or never answers, and the question before **Disconnect**. Pictures of each card were checked at 1000 × 650 and 640 × 380, in light and dark, and with large text.

- [ ] On a throwaway issue at each provider, add a comment and change a description. Check both on the website.
- [ ] Turn Wi-Fi off right after adding a comment. Check it once you're back online, and make sure the issue has it once.
- [ ] Write with an input method, such as Japanese or Chinese, and with VoiceOver on.

### Live account persistence

On December 20, 2026, we opened `bazel run //native:pilot` with an empty account list on macOS arm64. We connected GitHub with a fine-grained token and Jira Cloud with a scoped token. Canopy #159 and the Jira root each opened and refreshed with 10 visible rows. We removed the temporary credential files and quit.

After recompiling and signing a fresh bundle, we reopened and refreshed both trees without entering credentials. Switching from Jira to GitHub cleared the previous tree and issue field. Disconnecting GitHub left Jira listed. We disconnected Jira and launched a third time to verify that Accounts was empty. All three launches exited 0 and removed their temporary bundles.

Those executables had the same SHA-256. We repeated the test at a fixed app path with a temporary change to the Accounts heading and raised the macOS bundle version from 1 to 2. Both builds used ad hoc signing and the bundle ID `dev.local.canopy-pilot`. The executable SHA-256 prefixes changed from `075d23ec9619` to `f1f8ca2d89b8` and the code directory hash prefixes from `ab67bf306284` to `cc1ee36c4cb6`.

We signed in on build 1, opened and refreshed both trees, removed the temporary credential files and quit. Build 2 loaded both saved accounts and refreshed both trees without another provider sign-in. Canopy lost focus while reading and changing Keychain data. We inspected only the Canopy window, so this run doesn't establish whether an unattended upgrade would work.

Disconnecting GitHub on build 2 left Jira listed. After disconnecting Jira, we relaunched each build and verified that both showed an empty account list. We restored the source and removed the test bundles. Release-signed upgrades, live token replacement and profile import remain unverified.

## Feature decisions for review

“Migrate” covers behavior available in the native app. “Defer” keeps responsibility with Electron. No feature is proposed for retirement.

| Area                                               | Migrate in Canopy                                                                                                                                                            | Defer and why                                                                                                                                                           |
| -------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Reading and navigation                             | Outline, keyboard selection, inline descriptions, one level of links, root tabs, Back and Forward, search and status filtering                                               | Keep Graph optional. Its readability on busy roots needs a separate review.                                                                                             |
| [Workspace and triage](workspace.md)               | Saved tabs, named filters, cross-account Next tasks, blocker evidence, fixed columns, reset, automatic refresh and saved trees                                               | Inbox, unread tracking and personalization need separate coverage.                                                                                                      |
| [Connections and reads](README.md#manage-accounts) | Live trees, descriptions and comments, multiple token accounts, Keychain or Secret Service storage and explicit session connections                                          | Verify live token replacement and release-signed upgrades. OAuth stays in Electron. Automatic refresh needs a check against live request limits.                        |
| [Writes and authoring](editing.md)                 | Opt-in titles, summaries, status, Jira priority, assignee and labels, plain comments and descriptions with saved drafts, conflict and timeout recovery with fake providers   | Verify live saves per provider and permission set. Keep bulk changes, rich authoring and attachments in Electron or the provider website.                               |
| [Profiles](README.md#rehearse-profile-recovery)    | Disposable sessions, synthetic backup and rollback checks, and [import from Electron](README.md#import-from-canopy-electron) with undo                                       | Browser sign-ins and views of several roots stay in Electron. Portable version 1 data excludes position, credentials and caches. Saved accounts keep positions locally. |
| [Desktop and distribution](desktop.md)             | Separate Canopy Sample identity, offline Help and diagnostics preview. In Canopy, one window per profile, `--canopy-open`, saved window position and prompts before quitting | Defer updates, signing and distribution until the platform checks pass.                                                                                                 |

On VBD (Ubuntu 22.04, x86-64), the [local Linux package](building.md#wayland-and-x11) opened on a private Sway compositor with XWayland disabled and no `DISPLAY`. Sway reported `xdg_shell` for the Canopy process. With a separate X11 server also available, Canopy still used Wayland. The window rendered at 1× and 2× without a graphics override.

We connected a synthetic GitHub account, opened an issue with Enter and read its description. A fresh session restored the account from GNOME Keyring. We resumed the workspace, checked search results at 640 × 380, reopened the saved search, refreshed, disconnected and checked that the workspace was empty. Canopy exited cleanly. The disposable keyring test also rejected stale updates and verified deletion.

The secondary X11 check used software OpenGL because software Vulkan gave a black window on the virtual display. We verified restart, resume, removal and session-only access without Secret Service. Physical displays, other Wayland compositors and live Linux accounts still need evaluation.

On December 23, 2026, we checked opening Canopy twice, closing it and reopening it, with synthetic accounts on private displays on VBD. On X11 with Openbox, a second launch brought back a minimized window, and the window returned to its size, position and maximized state. On Sway it returned to its size. Closing with an unsaved title showed the prompt, and stopping the compositor still saved the tabs. A window maximized before its first save returned to its original size after reopening. GNOME, KDE and logout haven't been checked. On macOS, a test app with no window confirmed that AppKit asks before it quits. The next paragraph covers the real window.

On macOS arm64, a script checked the real window on December 23, 2026, with synthetic accounts in a temporary profile. A second launch brought the open window to the front, including from minimized. The window came back at the same size and position on three launches. Sending the same quit request as the Dock, with an unsaved title, kept the window open and asked first. We didn’t click the Dock icon.

On the same day, a script checked these in the real macOS window, with sample accounts in a temporary profile:

- **Settings:** Light, Dark, Ocean and Large text applied at once and were saved. While a slow tree loaded, Settings kept the keyboard. Closing it moved the keyboard to the tree.
- **Commands:** choosing an issue, a theme or Graph did it and returned the keyboard to the tree. Escape returned it to the row it came from.
- **Import:** we cancelled the system file dialog once, then chose a copy of a real Electron workspace, imported it, restarted, resumed the tabs and undid the import. The workspace file ended up the same byte for byte. This was before Commands and the import were in one build.
- **Window size:** a zoomed window reopened zoomed and could go back to its earlier size. After quitting in full screen, the window reopened at its earlier size.

Not checked: a second display, a change between light and dark while the app is open, logging out, and the file dialog on Linux.

No native platform is release-qualified. The macOS arm64 evidence covers ad hoc packaging, disposable replacement and rollback, offscreen replay and live use of the offline review builds. Intel macOS, Windows and Linux arm64 remain unverified. See the [platform matrix](desktop.md#release-support).

## Return to Electron

1. Finish reviewing any sample text you want to retain. Disconnect restores the original sample. Quitting discards the session.
2. Open the existing Electron app with its usual profile. Leave its files in place. Canopy leaves Electron files alone. Quitting does not undo a live save.
3. If you want to remove the sample, remove only the generated bundle whose path the package command printed. Keep the Electron install.

The check exercises disconnect and restoration offscreen. It restores synthetic profile bytes twice and refuses rollback over later edits. In a temporary Applications directory it rejects a damaged replacement, installs the second bundle revision, restores the first byte for byte and removes the copy. Both revisions use the same executable. Actual launch, OS uninstall and recovery across released versions remain untested.

## Cutover recommendation

This was the recommendation on December 20, 2026. Since then Canopy gained editing, comments, import and offline trees, and it became the default on December 24. [Canopy Electron](../README.md#canopy-electron) stays available, and Windows and Intel Macs still use it.

Keep Electron installed and responsible for real workspaces, provider access and most external links. The [#175 review](https://github.com/vinnyputty/canopy/issues/175) supports keeping the native reader available for evaluation. The inline blocker link helped one reviewer and the [large-tree measurements](../docs/gpui-baseline.md#large-tree-interactions) show how the two readers behave on the same local data. Neither result establishes that a second production client would save users time.

### Coverage for [#159](https://github.com/vinnyputty/canopy/issues/159)

- **Build and performance (#160–161).** The [build and check commands](README.md) reproduce the sample. The [baseline](../docs/gpui-baseline.md) separates model runs, package sizes and desktop timings. Cold boot, sustained frame pacing and real provider latency remain unmeasured.
- **Reading (#162–166).** Replay covers hierarchy, one-hop links, independent details, history, shared graph selection and accessibility state. At both window sizes the alignment checks include a gap between key and title as well as matching column positions. Dense graphs, system display preferences and screen-reader usability still need human evaluation.
- **Workspace and authoring (#167–170).** The decision tables above link to the capability inventories. Synthetic recovery rejects damaged inputs and preserves the previous workspace on a failed replacement. Saved-account workspaces persist locally. Tests use simulated writes for real provider request formats.
- **Desktop and accounts (#171–174, #176).** The sample refuses Electron handoffs and offers local Help. Simulated GitHub and Jira reads distinguish missing children from a leaf. Disposable bundle recovery covers a damaged candidate and an interrupted replacement. Saved accounts survived an ad hoc upgrade on macOS. Platform lifecycle and release signing remain unqualified.

Before reconsidering adoption, have a fresh participant try Native first, including a failed load. Verify accessible navigation, sign-in after a release-signed upgrade, reversible profile transfer and distribution on each supported platform. Keep those checks separate from the offline results. Revisit the cost of supporting two clients if independent users see little benefit.
