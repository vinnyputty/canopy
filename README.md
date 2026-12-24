# Canopy

Canopy shows your GitHub and Jira issues as trees, with one root issue per tab. You can search and filter a tree, follow links between issues, pick your next task, and edit issues without opening the browser.

There are two apps:

- **Canopy** is the native app for Apple Silicon Macs and x86-64 Linux. Start here.
- **[Canopy Electron](#canopy-electron)** is the earlier app. It also runs on Windows and Intel Macs, and it has some features that Canopy doesn't have yet.

## Open Canopy

1. Install [Bazelisk](https://github.com/bazelbuild/bazelisk), which provides the `bazel` command.
2. Set up what the build needs on [your Mac or Linux computer](native/building.md).
3. From the folder with this README, run:

```sh
bazel run //:dev
```

The first build takes a while and needs a network connection. When the window opens, choose **+ GitHub** or **+ Jira Cloud** to [connect an account](native/README.md#manage-accounts), then type an issue and choose **Open**.

To build an app that you can keep:

```sh
bazel run //:package
```

The last line it prints is the path of the app: `native/target/Canopy.app` on a Mac, or `native/target/canopy/bin/canopy` on Linux. See [how to add it to your Applications folder or app menu](native/README.md#open-and-package-canopy).

Builds are unsigned, and nothing is released yet. On Windows, Intel Macs and other Linux computers, the same two commands open Canopy Electron and build its installers.

## What Canopy does

- **Trees and links.** Open a GitHub or Jira issue with everything under it, as an outline or a graph. Follow blockers and related issues, and go back to where you were.
- **Finding work.** Search, combine filters, sort, hide done issues, and list the [next tasks](native/README.md#choose-the-next-issue) in one tree or across all your accounts.
- **Editing.** Once you turn editing on, change titles, summaries, status, priority, assignee and labels, close and reopen issues, add comments, and edit plain-text descriptions. If a save fails, your text is still there. See [editing](native/README.md#edit-a-live-issue).
- **Keeping your place.** Tabs, named views, and pinned and recent roots come back after a restart. Trees refresh by themselves, and the last ones you loaded open without a connection.
- **Keyboard and looks.** Every action is in **Commands** (⌘K, or Ctrl+K on Linux). There are light and dark themes and several text sizes.

The [guide](native/README.md) covers all of it.

## Where your data is

| What                                        | macOS                                         | Linux                                                                            |
| ------------------------------------------- | --------------------------------------------- | -------------------------------------------------------------------------------- |
| Tabs, views, settings, drafts, loaded trees | `~/Library/Application Support/Canopy Native` | `$XDG_STATE_HOME/canopy-native`, which is usually `~/.local/state/canopy-native` |
| Sign-ins                                    | One Keychain item                             | One item in your password store, such as GNOME Keyring                           |

[Disconnect](native/README.md#manage-accounts) an account to delete its sign-in, tabs, drafts and trees from this computer. To remove everything, see [Remove Canopy](native/building.md#remove-canopy).

## Coming from Canopy Electron

The two apps are separate. You can install and open both, and nothing you do in one changes the other's tabs or settings. Changes to issues are on GitHub or Jira, so both show them.

1. Connect your accounts in Canopy. Sign-ins don't come along.
2. On Accounts, choose **Import from Canopy Electron…**. A preview lists what comes along and what doesn't before anything changes, and **Undo import…** takes it back.

See [what an import brings](native/README.md#import-from-canopy-electron).

## Going back to Canopy Electron

Open Canopy Electron from where you installed it, or run:

```sh
bazel run //:electron_dev
```

Your tabs, views, settings and sign-ins are as you left them, because Canopy only ever reads Electron's workspace file. There is nothing to restore.

What you did in Canopy stays in Canopy:

- Comments and descriptions that you haven't sent. Send them first, or copy the text.
- Tabs, named views, and pinned and recent roots you added there, and its settings.
- Accounts you connected only there.

If you no longer want Canopy, see [where your data is](#where-your-data-is).

## Canopy Electron

Canopy Electron runs on macOS, Windows and Linux. It has these features that Canopy doesn't have yet:

- the triage inbox, whole GitHub repositories as a root, and views across several roots or whole accounts
- changing several issues at once, reordering siblings, changing parents, and creating sub-issues
- signing in to Jira in the browser, access to attachments, GitHub's related issues, milestones and due dates
- choosing and arranging columns, changing shortcuts, and work briefs
- the guided demo, and checking for updates

Canopy Electron is a focused desktop workspace for Jira and GitHub issue trees, with one root issue per tab. Expand the provider's parent/child hierarchy and open linked issues in their own tabs. Jira supports inline summaries, priorities, assignees, status, and sibling ranking. GitHub supports title, assignee, labels, and open/closed state. The preview offers description and comment authoring, eligible parent changes, GitHub sub-issue creation, provider fields, and attachment access.

Canopy Electron targets macOS, Windows, and Linux. Its provider boundary keeps the tree UI independent of Jira and GitHub REST payloads.

### Run

Install [Bazelisk](https://github.com/bazelbuild/bazelisk), then:

```sh
bazel run //:electron_dev
```

To check a change to it, run `bazel build //:build` and `bazel test //:test //:typecheck //:format_check --test_output=errors`.

Choose **Try demo** on the welcome screen or from the sidebar or app menu to open a separate local sample workspace. Each guided step highlights its target before acting, then shows the result while its progress bar fills. **Pause demo** freezes the step until **Resume demo**; use the Previous and Next buttons or Left and Right arrows to revisit steps. **Stop demo** leaves the sample tree available, and **Reset and replay** finishes dispatched workspace saves and blocks old-document autosaves before restoring its starting data. If reset fails, Canopy Electron retries saving the visible workspace. Closing the demo returns to the original Canopy Electron window. No account or network connection is needed, and demo changes last only for that launch. From a source checkout, `bazel run //:demo` opens the same experience and `bazel run //:demo_check` runs its Electron interaction checks at ten times the tour speed. Interactive demos retain their readable pace; `CANOPY_DEMO_TIME_SCALE` accepts a presentation delay multiplier between 0 and 1 (exclusive of 0). Element readiness timeouts remain unchanged.

Run `bazel run //:smoke` for an automated Electron demo test covering editing, tree controls, linked tabs, shortcuts, global reading settings and migration, scoped resets, and persistence across restarts. Failures print visible app errors and recent process output, and save a screenshot plus `failure.json` under `.cache/smoke-failure/`; CI uploads these as `smoke-failure-<OS>` artifacts. Set `CANOPY_SMOKE_TEST_DIAGNOSTICS=1` to verify capture with an intentional failure. It opens isolated app windows and writes a screenshot to `.cache/tree.png`; it does not use your saved connections.

After the smoke runner installs the Electron runtime, run `bazel run //:palette_check` for supplemental workspace navigation checks with two controlled sample connections. It uses a disposable profile, covers duplicate keys, saved-source navigation, keyboard/focus/scroll behavior and delayed-search races, and writes evidence under the system temporary directory. The runner requires settled audit operations, diagnostic/evidence writers, and verified launch-owned process shutdown before removing its profile; failed shutdown or abnormal exit fails the audit, and an unverified shutdown or profile-bearing launch retains the profile. An operation timeout retains the profile even if the original operation settles later. Launch capture remains installed until the original acquisition settles. Uncertain descendants retain the profile until verified evidence resolves their ownership or absence. Windows ancestry checks reject children older than their recorded parent, and forced cleanup rechecks and signals individual verified PIDs without a recursive external tree walk. Diagnostic and cleanup faults are reported alongside the original failure. Desktop and clipboard checks require exclusive desktop test ownership.

Windows CI forwards an already configured `PSModuleAnalysisCachePath` to Bazel source tests by variable name, preserving its value outside command arguments. An unset override remains unset; this preserves configuration and does not establish a loader remedy. Windows PowerShell snapshot children construct their compatible default module paths independently of an inherited PowerShell 7 environment. Windows CI compares inherited, default, and explicit system-module loading sequentially before source tests; each diagnostic comparison has the same finite snapshot deadline and leaves the required native lifecycle tests active. Within each Windows lifecycle test worker, bounded comparisons also exercise the unchanged raw snapshot and canonical import with synchronous input, asynchronous open stdin, explicit stdin EOF, and ignored input. They report sanitized schema/status/phase summaries, byte counts, child closure and output timing, enforcing the same per-stream output cap. Unconfirmed control closure fails worker setup before lifecycle fixtures start; fully closed diagnostic failures leave required tests active. Additional bounded module-only controls compare inherited context, system working directory, a disposable writable module cache, and runner temp directory in both prebuild and lifecycle workers. They report hashed image/home/cwd/temp/cache identities, manifest readability and hash, and allowlisted architecture/version metadata; only these child contexts change. The disposable cache is removed after confirmed child closure and retained if closure is unconfirmed. Per-operation durations are reported separately from cumulative suite elapsed time. These comparisons never grant cleanup authority; native results, not local transport models, establish whether the input/context difference matters. Audit finalization preserves caught failures, including falsy thrown values, while keeping diagnostic and cleanup errors secondary. Snapshot failures and module comparisons report allowlisted phase/status/error codes, stream byte counts, subprocess timing, and CPU/memory samples; raw child streams, error text, and child causes stay out of diagnostics. A missing script-entry marker leaves startup or script entry unestablished; load samples provide context, not a timeout diagnosis. The demo check holds the starting-tour render before initial UI assertions, then verifies Pause/Next/Resume at their expected steps. Hold failures log the requested target, render trace, pre-reset tree state, current workspace, and tour status with a bounded diagnostic read, preserving the assertion. These diagnostics require actual platform CI evidence to establish a failure cause.

Run `CANOPY_SMOKE_ACCESSIBILITY_ONLY=1 bazel run //:smoke` for the observed accessibility barrier regressions, after source review and desktop-test authorization. It captures Chromium accessibility snapshots, screenshots, and rendered contrast measurements in `.cache/accessibility/`. Native screen-reader qualification on macOS, Windows, and Linux remains a separate pending gate; see [the accessibility audit](docs/accessibility-audit.md).

Run `bazel run //:window_check` for the focused Electron window persistence fixture: native bounds changes, immediate close/quit and relaunch, maximize/minimize, controlled bounds-write failure, and unreachable saved coordinates. It uses a disposable sample profile and fake credential records, retaining the profile unless every launch has qualified ownership and full-scope termination. Desktop runs require the exclusive GUI token; unavailable fullscreen transitions are reported as pending. See [window persistence validation](docs/window-persistence-validation.md) for automated results and remaining native acceptance.

Run `bazel run //:smoke_github` for focused Electron tests covering setup dismissal and late results, canonical Jira reconnect, reviewed diagnostics save/cancel/failure, and mocked GitHub connection, cross-repository sub-issues, edits, labels, and grouped search. It uses isolated app data and does not use your saved credentials.

Each profile has one Canopy Electron process. Launching it again restores and focuses its window; demo and smoke profiles run independently. Run `bazel run //:instance_check` on an active desktop to check rapid duplicate launches, window restoration, profile isolation, and native focus with temporary app data on the host OS. CI passes `--state-only` to verify instance and window state on macOS, Windows, and Linux; native focus acceptance remains pending until the default check passes on each target OS.

The demo launcher removes the temporary profile it creates after the child exits or fails to start. An inherited `CANOPY_USER_DATA` path is retained, including when `CANOPY_DEMO_TEMP=1` is set.

On macOS, also close the window and click Canopy Electron's Dock icon to verify native activation recreates and focuses it. The automated check exercises the application’s `activate` handler; a real Dock click remains a separate native acceptance check.

Linux `--state-only` checks restoration of a hidden window so it can run on a virtual display without a window manager. Native minimized-window restoration remains part of the default check.

Run the full Electron CI sequence locally with:

```sh
bazel run //:ci
```

CI also [checks and packages the native app](native/README.md#what-ci-covers) in separate jobs. The Electron sequence builds, tests, checks the Bazel scripts from an unrelated working directory, runs the full Electron smoke, focused accessibility audit and guided demo and instance checks, and packages Canopy Electron. The accessibility mode is scoped to its separate smoke invocation on every CI platform; headless Linux wraps both smoke invocations in `xvfb-run`. CI runs test targets sequentially with the existing launcher budgets for the complete unit and working-directory suites. The extra working-directory check catches cross-platform runfiles assumptions before remote CI. Packaging produces installers only for the host operating system, so run it on each target OS to verify every installer format. Headless Linux needs `xvfb-run`. Windows uses PowerShell or Command Prompt. Bazel supplies Node.js for the runner. For an isolated Bazel output directory, use `bazel --output_base=/tmp/canopy-bazel run //:ci -- --output_base=/tmp/canopy-bazel`.

Bazel downloads pinned Node.js and npm dependencies from `pnpm-lock.yaml`. You do not need a global Node.js installation. `//:electron_dev` downloads the matching Electron runtime and starts the bundled app. Runtime downloads require network access. Normal builds start with your saved Jira connections. The local sample provider powers both the guided demo and the smoke-test entry point; smoke-only failure controls stay in the test fixture.

Use **Connect Jira or GitHub → Jira** to add a Jira Cloud site, your Atlassian account email, and a personal API token. Select **Scoped** for a token created with scopes, or **Classic** for a token created without scopes. Canopy Electron checks `/myself` before saving the connection and uses the operating system credential store to encrypt credentials. Tokens stay in the Electron main process. Each connection is associated with a site and account.

The connection dialog guides provider choice, token permissions, verification, and **Open first root**. Choose **Later** to keep a verified connection without opening a tab. **Setup help** in the sidebar opens over the current workspace and includes credential, permission, keyring, rate-limit, and connectivity recovery steps. It also offers **Review diagnostics** and **Save reviewed diagnostics…** for a local support report; no data is sent automatically. See [setup help and diagnostics](docs/connections.md#setup-help-and-diagnostics).

See [Jira connection setup](docs/connections.md) for token scopes and organization policy checks. [Browser OAuth](docs/oauth.md) is an optional alternative and requires the included broker service.

Use **Connect Jira or GitHub → GitHub** to connect selected repositories with a fine-grained personal access token. Open a repository root to browse all issues with native sub-issue nesting, or open one issue as a focused tree. See [GitHub connection setup](docs/github.md) for permissions, search, hierarchy, and writable actions.

Recently saved Jira fields and sibling placement remain visible while search catches up. Reconciliation covers the last 50 changed issues per connection for up to five minutes; rank undo remains retryable during catch-up. See [Jira consistency limits](docs/jira.md).

### Workspace

- Open a Jira root by exact key or browse URL, or find it by key prefix or summary. Open a GitHub root by selected repository, `owner/repo#number`, issue URL, or repository and issue search. Enter opens a typed direct reference; use Up/Down and Enter to open a suggestion. Load additional matches on demand. Each tab remembers hierarchy and linked-issue expansion, filters, subtree focus, hide-done setting, selection, and scroll position.
- Find loaded hierarchy keys and titles with `⌘F` / `Ctrl+F`. Search and assignee/status/priority filters show matches with ancestor paths; clearing them restores the saved expansion. Search is temporary per tab. Assigned-to-me uses your Jira account ID.
- Expand opens hierarchy descendants; double-click or `Alt`-click includes linked issues. From a fully expanded tree, Collapse first hides links, then hierarchy; double-click or `Alt`-click collapses both. Tree actions also expose linked expansion, depth controls, selected-branch controls, subtree focus, reveal-selection, and back-to-root.
- Row titles lead the hierarchy; keys and metadata stay secondary. The row action menu stays visible, and keyboard focus reveals copy-link and eligible reorder controls. Linked rows expose their open action directly. Multi-selection uses a wider selection rail; inline edits have a separate surface and field outline.
- Breadcrumbs navigate subtree focus. Reveal-selection temporarily includes a filtered-out selection without clearing filters. Collapsed rows show open/total direct children; hover the count for total descendants. Counts use the unfiltered hierarchy and Jira’s Done category.
- Hide done uses Jira's Done status category and retains done ancestors with unfinished descendants.
- Use **View** to show or hide columns, change their order, and set root-specific sorting. Choose Small/Medium/Large text and Compact/Comfortable row spacing in **Settings → Reading**; fresh workspaces start with Medium text and Comfortable spacing, existing workspaces retain their reading choices, and changes apply immediately to all trees and saved views and persist across launches. Drag column dividers to resize, use arrow keys on a focused divider for 10px steps, or double-click to reset its width. Issue stays first and visible; row actions stay last. Headers remain visible as the tree scrolls.
- Click a column header to sort siblings ascending or descending while keeping descendants with their parents. Priority follows Jira's configured order, with highest first; Issue sorts by summary. Select **Jira rank** in View to return to Jira order.
- Each root remembers its columns, widths, sorting, filters, and hide-done setting even after closing its tab. **Use as connection default** applies its view to uncustomized roots on that Jira connection. **Reset this root to default** clears the root's full override.
- Sidebar sections show counted active tabs, pinned roots, saved views, and recent roots with connection context. Use Move favorite up/down to save favorite order, Park for this session to keep a root out of these sections while retaining its tabs and saved views, Restore to sidebar to bring it back, and Undo to reverse organization. Parking ends on restart. See [workspace controls](docs/workspace.md).
- Saved views collect matching issues across chosen roots or all configured roots on selected connections. The starter views cover issues assigned to you, a literal `Blocked` status, and common review status names; edit their sources, filters, and sort in **Edit view**. The summary shows active filters, result counts, and partial failures. Results show provider, connection, and source root, and **Open in tree** reveals the issue in its hierarchy. An issue under several selected roots appears once per connection, with the first selected root as its source.
- Double-click a summary to edit it; click priority, assignee, or status to choose a value. Use **Open in Jira** beside workflow transitions requiring additional fields; returning refreshes the tree and available choices.
- Use **Assign to me** in an issue’s assignee picker to assign it to the signed-in account for that connection. Canopy Electron checks assignment eligibility and supports undo.
- Select multiple tree rows with Command/Control-click or Shift-click to copy their keys and summaries, assign, change Jira priority, or move to a common status. Review per-issue eligibility before applying; failures have Retry and supported edits have Undo. See [bulk triage](docs/workspace.md#bulk-triage).
- Assignees have consistent palette colors; unassigned avatars are gray. Familiar status names use consistent badge colors across connections when their Jira category or GitHub state agrees. Custom statuses use stable, distinct colors within their category across refreshes and restarts; the status text identifies the workflow state.
- Inline edits and sibling ranking appear immediately in every open tree for the same Jira connection. A saving indicator stays visible until Jira responds; failed edits restore the last confirmed value without losing newer edits.
- Press `Enter` to edit the focused field (or the selected row’s summary), `Escape` to cancel, and `Tab` / `Shift+Tab` to advance through visible columns in their configured order and through the displayed sorted hierarchy. Use `↑` / `↓` to choose assignees and status transitions. Summary drafts survive background refreshes. Edited and pending rows remain visible through filters and keep their position during column sorting until the edit settles.
- Use the post-change Undo action or `⌘Z` / `Ctrl+Z` outside text fields to undo completed edits and ranking during the current session. Undo checks current Jira values and workflow options first; unavailable inverses are reported and skipped. Jira does not provide an atomic compare-and-set for these writes, so another remote edit can still race the check.
- In Jira rank order, drag a grab handle onto a sibling to place it before that issue, or focus a handle and use `Alt+↑` / `Alt+↓`. Handles appear for issues with verified ranking permissions and are disabled during column sorting. Reordering writes Jira rank; it does not change parents.
- The active tab refreshes every 30 seconds. Background tabs (including all tabs while the window is unfocused) back off from one minute to one hour. Activating a tab or returning to the window refreshes the active tree and resets its cadence. Refresh preserves your place and waits for active edits and pending writes. The footer shows the last successful update and connection state; failed refreshes retain the tree and offer Retry. Offline polling pauses until connectivity returns. Overlapping trees share identical in-flight Jira reads on the same connection. Jira rate limits pause all requests on that connection until `Retry-After` expires (or an increasing fallback delay); the tree stays visible, sync status shows the recovery time, and the active tab resumes first.
- Quit with `⌘Q`, toggle the sidebar with `⌘B`, and select tabs 1–9 with `⌘1`–`⌘9` (`Ctrl` on Windows/Linux).
- Open sidebar **Settings** for Updates, Reading, Appearance, keyboard shortcuts, and connection setup. **Check for updates** shows compatible official GitHub releases, version and notes; **Quiet update notices** defaults off and checks at most weekly when enabled. Prereleases require an explicit preference. Downloads and installation are started by you; Canopy Electron never downloads or installs updates automatically. See [release discovery](docs/updates.md) for privacy, compatibility and failure behavior. See [shared visual styles](docs/visual-styles.md) for system fonts, design tokens, and rendered typography checks. Reading reset restores Medium text / Comfortable spacing without changing root views or connections. Appearance reset previews System / Default until saved; keyboard shortcuts can restore their defaults.
- Open **Settings → Appearance** to choose Default, Ocean, or Forest and a System, Light, or Dark mode. Every palette has light and dark variants; System follows the operating system. The whole window previews changes until you save or cancel. Saved choices persist across restarts, and existing workspaces retain their current mode with the Default palette.
- Drag tabs to reorder, right-click for root actions, and pin favorites independently of open tabs. Reopen closed tabs with `⌘⇧T` / `Ctrl+Shift+T`; use Back/Forward to restore visited positions. See [workspace controls](docs/workspace.md) for saved layouts and keyboard controls.
- Press `Space` on a focused issue row to preview its metadata, description, recent comments, and directional links. Open Development in the preview to load available pull request, commit, and remote link references. The pane stays open across tabs, saved views, and Back/Forward, showing the destination’s selected issue or an empty selection prompt. Its width applies throughout the app. Resize it with its drag handle or arrow keys; `Escape` closes it and restores focus to the current selection.
- Right-click a row, press `Shift+F10`, or use its actions button to copy its key, title, link, or Markdown work brief, or open the issue in its provider. The preview also offers **Copy work brief**. Review the exact text before copying; the brief includes identity, source, status, priority, parent path, description, and dependency links when available. Choose **Custom issue context** in the review dialog to configure a saved metadata template with allowed placeholders. See [work handoff](docs/work-handoff.md) for privacy limits and the optional running-app CLI and pending native acceptance. Hover a truncated title to read it in full.
- On a Jira row, choose **Create child issue** to add a child using the issue types and fields available for that parent. Jira screens requiring other fields offer a link to the parent in Jira.
- Open workspace navigation with `⌘K` (`Ctrl+K` on Windows/Linux) to search open/recent roots, saved views, connections, loaded issues, and actions. Results show their type and source; exact keys rank first. Arrow keys select, Enter opens, and Escape restores the previous focus and tree scroll position. Loaded issues use local snapshots and may be stale or incomplete. Choose **Search remote issues…** or a connection, then **Search issues** to request provider results; Enter opens a typed key or selected result and leaves unmatched text waiting for **Search issues**. Pagination and incomplete-result disclosures remain visible. `⌘P` opens the issue picker and `⌘/` opens keyboard shortcuts (`Ctrl` on Windows/Linux). The shortcut editor receives keyboard focus, restores the previous focus and scroll on dismissal, and detects conflicts before saving.

Priority, assignee, and status pickers load independently with field-specific Retry actions. Assignee suggestions use the last 100 people seen on the connection; selection checks issue eligibility, and search or Load more fetches additional results within Jira’s 1,000-user discovery limit.

Jira roots prefetch status choices by issue type so child menus open with cached transitions. The View menu’s default-on sharing setting can be disabled per root. Full workflow prefetch needs Jira workflow-view or admin permission; otherwise Canopy Electron prefills statuses represented in the open tree.

Jira Cloud limits and hierarchy behavior are described in [Jira API notes](docs/jira.md).

### About & Support

Open **About & Support** from the sidebar, command palette, or **Help** menu on every platform; macOS also has **Canopy Electron → About Canopy Electron**. The view shows the running application's version and opens Releases, Documentation, and Report an issue in your browser. Issue reports open a blank form; Canopy Electron does not attach workspace data or credentials.

### Packaging

```sh
bazel run //:electron_package
```

This builds the Canopy Electron installers and ends by listing where they are, in `release/`. On Windows and Intel Macs, `//:package` does the same.

- macOS: `Canopy-Electron-<version>-mac-arm64.dmg` and `.zip`, or `mac-x64` on an Intel Mac
- Windows: `Canopy-Electron-<version>-win-x64.exe`
- Linux: `Canopy-Electron-<version>-linux-x86_64.AppImage` and `Canopy-Electron-<version>-linux-amd64.deb`

Packaging runs on the target operating system. Builds are unsigned; macOS distribution needs signing and notarization for a smooth installation experience. CI builds and checks each OS and creates platform artifacts for pull requests. It also tests and packages the native app on macOS and Linux; see [what CI covers](native/README.md#what-ci-covers). GUI launch and real-site integration must also be verified on the target machine.

#### If you used the Electron app when it was called Canopy

Earlier builds of the Electron app were called Canopy. New ones are called Canopy Electron, and Canopy is now the name of the native app. Only the name of the Electron app changed. It's the same app, and it opens the same tabs, views, settings and saved sign-ins as before. You don't need to export, copy or connect anything again.

Your data stays in the folder it was in, which is still named `Canopy`:

- macOS: `~/Library/Application Support/Canopy`
- Windows: `%APPDATA%\Canopy`
- Linux: `~/.config/Canopy`

Your sign-ins stay protected by the same entry in your computer's password store. On macOS that entry is still called `Canopy Safe Storage`. macOS may ask whether Canopy Electron can use it the first time you open a new build, as it could for any rebuild. Enter your Mac password and choose **Always Allow**.

The old app can't find the new one with **Check for updates**, so install it yourself. Quit Canopy first, then:

- **macOS**. Open the DMG and drag Canopy Electron to Applications. The old `Canopy.app` stays there until you move it to the Trash. Do that before you add the native Canopy, which has the same file name. The old app and Canopy Electron use the same data, so only one can be open at a time: opening the second one shows the window of the first. If you keep Canopy in the Dock, remove it and add Canopy Electron.
- **Windows**. Run the installer. It removes the old app and its shortcuts and adds ones named Canopy Electron. The app stays in the same folder, `%LOCALAPPDATA%\Programs\canopy`. If you pinned Canopy to the taskbar, pin the new one.
- **Linux, from the DEB**. Run `sudo apt install ./release/Canopy-Electron-0.1.0-linux-amd64.deb` with the name of the file you built. It removes the `canopy` package. The app is now in `/opt/Canopy Electron`, and the command is `canopy-electron` instead of `canopy`. If you pinned Canopy to a dock or favorites, pin the new one.
- **Linux, from the AppImage**. Open the new file and delete the old one.

If a script opens Canopy, for example with [`--canopy-open`](docs/work-handoff.md), change the path in it. The program is now `/Applications/Canopy Electron.app/Contents/MacOS/Canopy Electron` on macOS, `%LOCALAPPDATA%\Programs\canopy\Canopy Electron.exe` on Windows and `canopy-electron` on Linux.

To go back, quit Canopy Electron and install the earlier build. Your data stays where it is, and the earlier app opens it. On macOS, delete `Canopy Electron.app` if you no longer want it. On Linux, run `sudo apt remove canopy-electron` before you install the old DEB.

#### Branding

`assets/branding/icon.svg` is the source mark: a rounded green tile with a white issue hierarchy, extending the app's tree and lucide line visual system. The sidebar and About view use the same SVG. Platform assets are generated with the repository's pinned Electron/Chromium canvas renderer and PNG-backed ICO/ICNS containers, without additional tools or global configuration:

```sh
bazel --output_base=/tmp/canopy-bazel-79 run //:icons
bazel --output_base=/tmp/canopy-bazel-79 test //:branding_check --test_output=errors
```

Run `bazel run //:branding_smoke` to check About version, support links and browser failures, menus, command palette, runtime icon decoding, held window creation and renderer subscription, keyboard focus/Tab containment and restoration, and macOS About reopening using a disposable profile and intercepted browser links. Set `CANOPY_PACKAGED_EXE` to an unsigned packaged executable to run the same check against that app. Run icon generation separately from other Electron/desktop checks. Commit the generated PNG set, ICO, ICNS, and source/version/hash manifest together with the SVG. `branding_check` validates the package schema, source freshness, image dimensions, PNG decoding, and containers. Bazel includes branding resources in build and desktop runfiles; the desktop launcher stages them for electron-builder and packages runtime icons under `dist/branding`.

Explicit [electron-builder v26 icon paths](https://www.electron.build/v26/docs/features/icons-and-images/) cover macOS app and DMG volume, Windows executable and NSIS installer/uninstaller, and Linux icon sizes. Linux's `desktopName`, `syncDesktopName`, executable name, and `StartupWMClass` agree with [desktop entry integration](https://www.electron.build/v26/docs/linux/). Windows uses the configured app ID for taskbar grouping; macOS source launches set the Dock icon.

Native acceptance remains pending on target machines. Keep release/branding PRs pending until installers and installed apps are checked at normal and high-DPI scales:

- macOS: DMG volume and app icon, Finder, Dock, window switcher, app/Help menus, version and support links; include closing all windows and reopening About from the menu.
- Windows: NSIS installer/uninstaller, installed shortcut and executable, Start menu, taskbar grouping, window switcher, Help menu, version and support links.
- Linux: AppImage and installed DEB, desktop entry and launcher icon, taskbar grouping and window switcher under X11/Wayland, Help menu, version and support links.

About & Support has its own sidebar entry alongside Settings and is also available from the command palette and native menus.

### Development

The renderer uses React and TypeScript. Electron's sandboxed preload exposes a narrow typed IPC API. Jira requests and credentials remain in the main process; the renderer cannot make network requests. Workspace state is stored under Electron's application user-data directory. Linux requires a working Secret Service/KWallet backend for real credentials; the insecure `basic_text` fallback is rejected.

The standalone [planning views experiment](docs/planning-prototype.md) provides synthetic graph and milestone fixtures plus an evaluation worksheet for optional post-v1 views.

For an editor's local `node_modules`, with Node.js available:

```sh
npx pnpm@10.22.0 install --frozen-lockfile
```

Dependency install scripts are disabled. Use the Bazel launcher to obtain Electron. To update dependencies, update `package.json`, regenerate `pnpm-lock.yaml` with pnpm 10.22.0, and run the Bazel checks. `npm run format` formats TypeScript, CSS, JSON, YAML, and documentation; Bazel files use standard Starlark formatting.

The preview groups issue identity and provider context, properties, description, comments, and supporting references. GitHub label edits show local loading, save confirmation, and retry feedback; Escape closes the label choices and returns focus to **Edit labels**. The preview’s **Edit and discuss** panel saves description and comment drafts locally by account and issue. GitHub Markdown is sent verbatim. Jira uses plain paragraphs for new text and preserves native formatting when editing existing rich text runs. Parent changes require a hierarchy effects preview and fresh eligibility checks. GitHub sub-issue creation preserves the created key if linking fails. Uncertain or partial writes block retries until the provider is checked; running requests must settle before retry acknowledgment. Newer drafts survive completion of an earlier request. Canopy Electron never automatically replays writes.

Attachment uploads, repository transfers, Jira project moves and issue type conversions, structural Jira document changes, and unsupported custom fields offer an explicit browser handoff. Issue deletion remains outside this scope.

The sidebar Triage inbox collects unread changes, assigned work, confirmed blockers and selected review statuses across known workspace roots and providers. Local pins, snoozes and bounded action history save with the workspace; coverage limits and partial failures remain visible. See [workspace controls](docs/workspace.md#triage-inbox).

Portable source checks run from an unrelated temporary directory. The aggregate source suite has a ten-minute child deadline within Bazel’s `long` test bound; type and format children retain their one-minute deadlines on macOS/Linux and ten-minute Windows deadlines. Individual fixture and native operation deadlines remain unchanged. Windows CI includes successful test output so operators can inspect sanitized input-control results alongside required lifecycle assertions. Context comparisons remain read-only diagnostics and may report bounded failures or unavailable outcomes.

Large-tree loading, cache budgets and reproducible performance checks are documented in [the performance audit](docs/performance.md).

Workspace setups can be backed up and transferred from Settings with reviewed metadata and import previews. See [backup format and recovery](docs/workspace-backup.md).
