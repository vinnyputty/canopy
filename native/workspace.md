# Choosing the next issue in Canopy

Start with **Next tasks** when you know the root but want to see what’s unfinished. Use **Outline** to read an issue in context. The [offline sample](README.md#try-the-offline-sample) keeps two roots in memory and discards the session on quit.

These decisions cover the [workspace and triage review](https://github.com/vinnyputty/canopy/issues/168). They don’t change [Canopy Electron’s workspace](../docs/workspace.md). **In Canopy** means that it works here, with saved accounts unless the row says otherwise. **Electron only** means that you need Canopy Electron for it for now. Nothing was dropped for good.

## Finding work

| Capability                        | Decision      | What it helps you do and where it stops                                                                                                                                                               |
| --------------------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Next tasks                        | In Canopy     | Scan unfinished parents and descendants in tree order. Ancestry distinguishes repeated summaries. Opening a task reveals its own path.                                                                |
| Alternate task ordering           | Electron only | Next tasks lists issues in tree order. In Electron you can order them by priority, status, assignee or blockers.                                                                                      |
| Open issues under a parent        | In Canopy     | In Outline, a [folded row](README.md#see-what-is-open-in-a-folded-branch) says how many issues under it are open, at every level. Electron counts the open and total issues one level down.           |
| Search and status                 | In Canopy     | Find a key, title, person or status in the current root. S filters by the selected issue’s status. Reset clears both and keeps the folds, except folds that hide the selected issue.                  |
| Filters and Hide done             | In Canopy     | Combine assignee, status, priority and labels with the search, and [hide finished issues](README.md#narrow-and-sort-a-tree). Assigned to me uses the signed-in account’s ID. Next tasks ignores them. |
| Blocker evidence                  | In Canopy     | Show active blocker keys from the loaded data, even when links are hidden in Outline. Missing evidence stays unknown. Follow links in the issue body.                                                 |
| Live blocker inspection           | Electron only | Canopy reads blockers together with the tree, and again with each update. Electron can also ask about the blockers of the issues in its lists on their own.                                           |
| GitHub “related” links            | Electron only | Canopy shows blockers and sub-issues of a GitHub issue. It doesn’t read the issues marked as related.                                                                                                 |
| Saved views                       | In Canopy     | Name a root with its search, filters and sort with a [saved account](README.md#resume-a-workspace). Views across several roots or accounts stay in Electron.                                          |
| Triage inbox, pins and snoozes    | Electron only | One list across accounts, with pins and reminders. It needs a way to read several roots without using up the request limit. See [saved views and inbox](#saved-views-and-inbox).                      |
| Changes since last seen           | Electron only | Marks what changed since you last looked. It needs a saved earlier state and a clear way to mark an issue as read.                                                                                    |
| Offline reads                     | In Canopy     | Browse the bundled data or, for a saved account, the [last tree saved on this computer](README.md#issue-trees-saved-on-this-computer). Descriptions and comments need a connection.                   |
| Manual refresh                    | In Canopy     | Refresh the active tree and keep the previous results with a warning on failure. A removed selection requires a new choice.                                                                           |
| Background refresh and disk cache | In Canopy     | Open trees of a saved account [stay current](README.md#how-trees-stay-current) and pause when the provider asks. The samples and command-line trees refresh on request.                               |

## Returning to a root

| Capability                    | Decision      | What it helps you do and where it stops                                                                                                                 |
| ----------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Whole repository as a root    | Electron only | Canopy opens one issue at a time. In Electron a GitHub repository can be a root and shows all its issues.                                               |
| Tabs and history              | In Canopy     | Switch between roots, close a tab and return through Back or Forward. History can reopen a closed destination. One tab stays open.                      |
| Reopen last closed            | In Canopy     | [Bring back a closed tab](README.md#return-to-a-root) with its place, filters and sort, even after a restart.                                           |
| Reorder tabs and close groups | Electron only | Drag tabs, or close all others at once. This saves time with many open tabs.                                                                            |
| Pinned roots                  | In Canopy     | [Pin the roots](README.md#return-to-a-root) you visit often, separately for each saved account. The list shows issue keys without titles.               |
| Recent roots                  | In Canopy     | Reopen one of the last 20 roots you had on screen. Each account has its own list.                                                                       |
| Parked roots                  | Electron only | Takes a root out of the sidebar while its tab stays open.                                                                                               |
| Command palette               | In Canopy     | [Find any action, issue, tab or root](README.md#find-an-action-issue-or-root) by name. Something you can't do now says why.                             |
| Import from Electron          | In Canopy     | [Bring tabs, views of one root, pins and settings along](README.md#import-from-canopy-electron) after a preview. One Undo takes it all back.            |
| Fixed columns                 | In Canopy     | Aligned keys, titles and statuses make adjacent rows easier to compare. Both views check three- and four-digit keys at two widths.                      |
| Custom columns and widths     | Electron only | Canopy has a fixed row with the title, status, priority and assignee. In Electron you choose the columns, their order and width.                        |
| Sibling sort                  | In Canopy     | [Sort the issues under each parent](README.md#narrow-and-sort-a-tree) without changing the provider’s order. The line of tools shows when a sort is on. |
| Reading preferences           | In Canopy     | Pick a [text size and row spacing](README.md#change-the-theme-and-text-size) for every tree and list. Descriptions wrap to fit.                         |
| Themes                        | In Canopy     | Use System, Light or Dark with three [palettes](README.md#change-the-theme-and-text-size). Every status has a mark or a word as well as a color.        |
| Keyboard shortcuts            | In Canopy     | Use the [fixed keys](README.md#keyboard-and-history) for your system to reach tasks, filters and history without a pointer.                             |
| Shortcut editing              | Electron only | Canopy’s shortcuts are fixed, so you can’t avoid a conflict with your keyboard layout or system.                                                        |

## Saved views and inbox

Canopy stores named views, open and closed tabs, and pinned and recent roots per provider, account and site or repository owner. Resume shows the trees saved on this computer, then updates them from the provider. Next tasks on Accounts reads all saved roots on demand and uses a saved tree for a root it can't read. A task can appear under more than one root when it has multiple paths.

The [triage inbox](../docs/workspace.md#triage-inbox) stays in Canopy Electron. Before it comes here, it has to handle roots that couldn’t be read, issues that appear twice, reminders that ran out and changes since you last looked. What you have seen and how you sort it stays on your computer.

## Verification

Run `bazel run //native:check`. The tests create a fresh workspace after changing another session, check empty and incomplete task lists, and verify that a failed refresh preserves the list. The replay switches roots and providers, returns from Graph, checks keyboard and click navigation, and captures both window sizes. A fresh workspace in the test harness covers startup defaults. See [what has been checked](acceptance.md) for the restarts tried in the real app.
