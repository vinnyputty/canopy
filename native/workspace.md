# Choosing the next issue in Canopy

Start with **Next tasks** when you know the root but want to see what’s unfinished. Use **Outline** to read an issue in context. The [native sample](README.md) keeps two roots in memory and discards the session on quit.

These decisions cover the [workspace and triage review](https://github.com/vinnyputty/canopy/issues/168). They leave [Electron’s workspace](../docs/workspace.md) intact. Migrate means the named behavior works in the offline sample or the saved-account pilot as indicated. Defer means the behavior stays in Electron pending the linked follow-up. No capability is retired.

## Finding work

| Capability                        | Decision | What it helps you do and where it stops                                                                                                                                                                               |
| --------------------------------- | -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Next tasks                        | Migrate  | Scan unfinished parents and descendants in tree order. Ancestry distinguishes repeated summaries. Opening a task reveals its own path.                                                                                |
| Alternate task ordering           | Defer    | Priority, ownership and blocker order help compare a large backlog. Next tasks lists issues in tree order. Compare other orders in [planning views](https://github.com/vinnyputty/canopy/issues/91).                  |
| Search and status                 | Migrate  | Find a key, title, person or status in the current root. S filters by the selected issue’s status. Reset clears both and keeps the folds, except folds that hide the selected issue.                                  |
| Filters and Hide done             | Migrate  | Combine assignee, status, priority and labels with the search, and [hide finished issues](README.md#narrow-and-sort-a-tree). Assigned to me uses the signed-in account’s ID. Next tasks ignores them.                 |
| Blocker evidence                  | Migrate  | Show active blocker keys from the loaded data, even when links are hidden in Outline. Missing evidence stays unknown. Follow links in the issue body.                                                                 |
| Live blocker inspection           | Defer    | Fresh evidence matters before ruling work out. Verify request budgets and incomplete reads for [GitHub](https://github.com/vinnyputty/canopy/issues/174) and [Jira](https://github.com/vinnyputty/canopy/issues/176). |
| Saved views                       | Migrate  | Name a root with its search, filters and sort in the [saved-account pilot](README.md#resume-a-workspace). Views across several roots or accounts stay in Electron.                                                    |
| Triage inbox, pins and snoozes    | Defer    | A queue across accounts needs reliable ownership, duplicate handling and coverage. The trials run one at a time. See [saved views and inbox](#saved-views-and-inbox).                                                 |
| Changes since last seen           | Defer    | Unread markers need a trustworthy earlier snapshot and an explicit read action. Test those [local baselines](#saved-views-and-inbox) before displaying counts.                                                        |
| Offline reads                     | Migrate  | Browse the bundled data or, for a saved account, the [last tree saved on this computer](README.md#issue-trees-saved-on-this-computer). Descriptions and comments need a connection.                                   |
| Manual refresh                    | Migrate  | Refresh the active tree and keep the previous results with a warning on failure. A removed selection requires a new choice.                                                                                           |
| Background refresh and disk cache | Migrate  | Open trees of a saved account [stay current](README.md#how-trees-stay-current) and pause when the provider asks. The trial and command-line trees refresh on request.                                                 |

## Returning to a root

| Capability                    | Decision | What it helps you do and where it stops                                                                                                                          |
| ----------------------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Tabs and history              | Migrate  | Switch between roots, close a tab and return through Back or Forward. History can reopen a closed destination. One tab stays open.                               |
| Reopen last closed            | Migrate  | [Bring back a closed tab](README.md#return-to-a-root) with its place, filters and sort, even after a restart.                                                    |
| Reorder tabs and close groups | Defer    | These save time with many open tabs. Test them with [larger workspaces](https://github.com/vinnyputty/canopy/issues/164).                                        |
| Pinned roots                  | Migrate  | [Pin the roots](README.md#return-to-a-root) you visit often, separately for each saved account. The list shows issue keys without titles.                        |
| Recent roots                  | Migrate  | Reopen one of the last 20 roots you had on screen. Each account has its own list.                                                                                |
| Parked roots                  | Defer    | Parking clears sidebar clutter while keeping a tab open. Revisit with [multi-root navigation](https://github.com/vinnyputty/canopy/issues/164).                  |
| Command palette               | Defer    | A searchable command list helps discover less frequent actions. Check discoverability in the [keyboard review](https://github.com/vinnyputty/canopy/issues/166). |
| Import from Electron          | Migrate  | [Bring tabs, views of one root, pins and settings along](README.md#import-from-canopy-electron) after a preview. One Undo takes it all back.                     |
| Fixed columns                 | Migrate  | Aligned keys, titles and statuses make adjacent rows easier to compare. Both views check three- and four-digit keys at two widths.                               |
| Custom columns and widths     | Defer    | Comparing owners and priorities side by side needs more room. Test narrow windows in the [UI review](https://github.com/vinnyputty/canopy/issues/134).           |
| Sibling sort                  | Migrate  | [Sort the issues under each parent](README.md#narrow-and-sort-a-tree) without changing the provider’s order. The line of tools shows when a sort is on.          |
| Reading preferences           | Migrate  | Pick a [text size and row spacing](README.md#change-the-theme-and-text-size) for every tree and list. Descriptions wrap to fit.                                  |
| Themes                        | Migrate  | Use System, Light or Dark with three [palettes](README.md#change-the-theme-and-text-size). Every status has a mark or a word as well as a color.                 |
| Keyboard shortcuts            | Migrate  | Use the [fixed keys](README.md#keyboard-and-history) to reach tasks, filters and history without a pointer.                                                      |
| Shortcut editing              | Defer    | Remapping helps avoid platform conflicts. Verify conflicts and keyboard layouts in the [keyboard review](https://github.com/vinnyputty/canopy/issues/166).       |

## Saved views and inbox

The pilot stores named views, open and closed tabs, and pinned and recent roots per provider, account and site or repository owner. Resume shows the trees saved on this computer, then updates them from the provider. Next tasks on Accounts reads all saved roots on demand and uses a saved tree for a root it can't read. A task can appear under more than one root when it has multiple paths.

For the inbox, establish [account identity](https://github.com/vinnyputty/canopy/issues/172) first. Test partial coverage, duplicate issues, expired snoozes and changes since last seen against the [Electron inbox](../docs/workspace.md#triage-inbox). Keep seen history and triage preferences local. Compare the queue with Next tasks in the [side-by-side review](https://github.com/vinnyputty/canopy/issues/175).

## Verification

Run `bazel run //native:check`. The tests create a fresh workspace after changing another session, check empty and incomplete task lists, and verify that a failed refresh preserves the list. The replay switches roots and providers, returns from Graph, checks keyboard and click navigation, and captures both window sizes. A fresh workspace in the test harness covers startup defaults. Physical desktop relaunch remains part of the [desktop review](https://github.com/vinnyputty/canopy/issues/171).
