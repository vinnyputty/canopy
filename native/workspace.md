# Choosing the next issue in Canopy

Start with **Next tasks** when you know the root but want to see what’s unfinished. Use **Outline** to read an issue in context. The [native sample](README.md) keeps two roots in memory and discards the session on quit.

These decisions cover the [workspace and triage review](https://github.com/vinnyputty/canopy/issues/168). They leave [Electron’s workspace](../docs/workspace.md) intact. Migrate means the named behavior works in the offline sample or the saved-account pilot as indicated. Defer means the behavior stays in Electron pending the linked follow-up. No capability is retired.

## Finding work

| Capability                                 | Decision | What it helps you do and where it stops                                                                                                                                                                               |
| ------------------------------------------ | -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Next tasks                                 | Migrate  | Scan unfinished parents and descendants in tree order. Ancestry distinguishes repeated summaries. Opening a task reveals its own path.                                                                                |
| Alternate task ordering and Assigned to me | Defer    | Priority, ownership and blocker order help compare a large backlog. Verify account identity and provider coverage before offering those choices in [planning views](https://github.com/vinnyputty/canopy/issues/91).  |
| Search and status                          | Migrate  | Find a key, title, person or status in the current root. Status uses the same search field. Reset clears it and preserves folds.                                                                                      |
| Compound filters and Hide done             | Defer    | Combining owner, priority and status helps narrow a busy root. Next tasks already omits completed work. Revisit combinations with [saved views](#saved-views-and-inbox).                                              |
| Blocker evidence                           | Migrate  | Show active blocker keys from the loaded data, even when links are hidden in Outline. Missing evidence stays unknown. Follow links in the issue body.                                                                 |
| Live blocker inspection                    | Defer    | Fresh evidence matters before ruling work out. Verify request budgets and incomplete reads for [GitHub](https://github.com/vinnyputty/canopy/issues/174) and [Jira](https://github.com/vinnyputty/canopy/issues/176). |
| Saved views                                | Migrate  | Name a root and filter in the [saved-account pilot](README.md#resume-a-workspace).                                                                                                                                    |
| Triage inbox, pins and snoozes             | Defer    | A queue across accounts needs reliable ownership, duplicate handling and coverage. The trials run one at a time. See [saved views and inbox](#saved-views-and-inbox).                                                 |
| Changes since last seen                    | Defer    | Unread markers need a trustworthy earlier snapshot and an explicit read action. Test those [local baselines](#saved-views-and-inbox) before displaying counts.                                                        |
| Offline reads                              | Migrate  | Browse the bundled data or, for a saved account, the [last tree saved on this computer](README.md#issue-trees-saved-on-this-computer). Descriptions and comments need a connection.                                   |
| Manual refresh                             | Migrate  | Refresh the active tree and keep the previous results with a warning on failure. A removed selection requires a new choice.                                                                                           |
| Background refresh and disk cache          | Migrate  | Open trees of a saved account [stay current](README.md#how-trees-stay-current) and pause when the provider asks. The trial and command-line trees refresh on request.                                                 |

## Returning to a root

| Capability                                   | Decision | What it helps you do and where it stops                                                                                                                                                             |
| -------------------------------------------- | -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Tabs and history                             | Migrate  | Switch between roots, close a tab and return through Back or Forward. History can reopen a closed destination. One tab stays open.                                                                  |
| Reorder, reopen last closed and close groups | Defer    | These save time with many open tabs. Test them with [larger workspaces](https://github.com/vinnyputty/canopy/issues/164).                                                                           |
| Pinned roots                                 | Defer    | Favorites shorten the route to frequently visited roots. Both sample roots already have tabs. Verify durable identity during [workspace recovery](https://github.com/vinnyputty/canopy/issues/167). |
| Recent roots                                 | Defer    | A recent list helps resume yesterday’s work. Test it after [restart and recovery](https://github.com/vinnyputty/canopy/issues/167).                                                                 |
| Parked roots                                 | Defer    | Parking clears sidebar clutter while keeping a tab open. Revisit with [multi-root navigation](https://github.com/vinnyputty/canopy/issues/164).                                                     |
| Command palette                              | Defer    | A searchable command list helps discover less frequent actions. Check discoverability in the [keyboard review](https://github.com/vinnyputty/canopy/issues/166).                                    |
| Fixed columns                                | Migrate  | Aligned keys, titles and statuses make adjacent rows easier to compare. Both views check three- and four-digit keys at two widths.                                                                  |
| Custom columns and widths                    | Defer    | Comparing owners and priorities side by side needs more room. Test narrow windows in the [UI review](https://github.com/vinnyputty/canopy/issues/134).                                              |
| Sibling sort                                 | Defer    | Local sort helps compare peers but can obscure provider order. Compare both orders during the [planning review](https://github.com/vinnyputty/canopy/issues/91).                                    |
| Reading preferences                          | Defer    | Text size and spacing affect scanning and long descriptions. Test zoom, wrapping and focus in the [accessibility review](https://github.com/vinnyputty/canopy/issues/166).                          |
| Themes                                       | Defer    | Contrast affects status recognition. Check light, dark and system settings with the [accessibility review](https://github.com/vinnyputty/canopy/issues/166).                                        |
| Keyboard shortcuts                           | Migrate  | Use the [fixed keys](README.md#keyboard-and-history) to reach tasks, filters and history without a pointer.                                                                                         |
| Shortcut editing                             | Defer    | Remapping helps avoid platform conflicts. Verify conflicts and keyboard layouts in the [keyboard review](https://github.com/vinnyputty/canopy/issues/166).                                          |

## Saved views and inbox

The pilot stores named filters and open tabs per provider, account and site or repository owner. Resume shows the trees saved on this computer, then updates them from the provider. Next tasks on Accounts reads all saved roots on demand and uses a saved tree for a root it can't read. A task can appear under more than one root when it has multiple paths.

For the inbox, establish [account identity](https://github.com/vinnyputty/canopy/issues/172) first. Test partial coverage, duplicate issues, expired snoozes and changes since last seen against the [Electron inbox](../docs/workspace.md#triage-inbox). Keep seen history and triage preferences local. Compare the queue with Next tasks in the [side-by-side review](https://github.com/vinnyputty/canopy/issues/175).

## Verification

Run `bazel run //native:check`. The tests create a fresh workspace after changing another session, check empty and incomplete task lists, and verify that a failed refresh preserves the list. The replay switches roots and providers, returns from Graph, checks keyboard and click navigation, and captures both window sizes. A fresh workspace in the test harness covers startup defaults. Physical desktop relaunch remains part of the [desktop review](https://github.com/vinnyputty/canopy/issues/171).
