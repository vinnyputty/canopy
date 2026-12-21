# Offline desktop review

Prepare the two review apps on an Apple Silicon Mac. Stop before opening them. A desktop session needs separate approval for the exact pair and exclusive use of the desktop. Electron remains the default app.

## Prepare and verify

Use the [study prerequisites](README.md#run-from-the-repository-root) with the Bazel and Cargo dependencies and the pinned Electron runtime already cached. From the repository root, run the following command.

```sh
bazel run //native:prepare-review
```

Preparation checks the order and depth of all nine Relay issues and six Storage issues in both apps. It runs the native startup replay offscreen, stages the apps, signs them locally and verifies their signatures. Node exercises the packaged cleanup helper with disposable files. It records the fixture, runtime and bundle hashes. It leaves the regular packages in place. A successful run exits 0 and ends like this.

```text
Review pair prepared
<directory>/Canopy Electron Review.app
<directory>/Canopy Native Review.app
Manifest: <directory>/manifest.json
SHA-256: <64 hexadecimal digits>
```

Keep that digest with the approval. Use the original digest and the printed manifest path to recheck both apps before a session.

```sh
bazel run //native:verify-review -- "<manifest path>" "<SHA-256>"
```

`Review pair verified` means the command exited 0. It checked the manifest, the checkout’s GitHub fixture and both apps beside the manifest. The inventory covers file paths, modes, sizes, contents and symbolic links. The base commit identifies the checkout. Local edits can change the artifacts at the same commit.

Both commands exit nonzero on failure. Preparation names the failing step. Verification reports the problem, for example `Review verification failed: manifest SHA-256 mismatch`. Stop on a mismatch. A rebuilt pair needs its own approval.

## Large-tree startup and search

To build a separate pair with a three-level GitHub tree, run the following command.

```sh
bazel run //native:prepare-review -- --large-tree
```

Use the new manifest and digest with the same verification command. This variant checks the generated `large-tree.json` beside the manifest and the copy in each bundle. Preparation compares the order and depth of 10,101 expanded rows and 1,212 rows for `region 3`, including ancestors. It also checks the 10,001 rows left after folding #2 and the refreshed tree. The apps load the same parsed issues offline. The small pair keeps its original manifest and apps.

After approval, unlock the desktop and leave the keyboard and mouse alone until the command exits.

```sh
CANOPY_DESKTOP_TOKEN=approved-session bazel run //native:measure-review -- "<manifest path>" "<SHA-256>"
```

The command opens one app at a time, selects #2 from #1 and types `region 3`. On large pairs with `interactions: true`, it clears the search, collapses and expands #2, refreshes the local tree and scrolls three rows. Earlier large pairs finish after search. The small pair still measures selection from #419 to #417.

The command prints each warmup separately. Look for `Desktop comparison passed`, medians and ranges over five measured launches per app, and the JSON report path. Read `startupMs` for launch through the visible selection change and `searchMs` for the last keystroke through the visible results. Read `collapseMs`, `expandMs`, `refreshMs` and `scrollMs` for input through the first frame with the expected rows. Exit 0 means all twelve trials and the final verification passed. A failure names the step, keeps the partial report once created and exits nonzero. Check that the review window closed before retrying. See the [measurements](../docs/gpui-baseline.md#large-tree-interactions) for timing boundaries.

## Review sheet for the approved session

Both apps use their own renderers with bundled GitHub responses. Electron uses a temporary profile. Its cleanup helper waits for Electron to exit. Confirm the directory disappears after quit. The [offline follow-up](acceptance.md#offline-follow-up) describes what the rehearsal covered. Native keeps the session in memory. Neither needs an account or checks for updates. Provider writes are disabled. Leave the clipboard, external links and timing tools alone.

| Task                | What to check                                                                                                                                                                                                                                                                          |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Start               | At 1000 × 650, Relay and Storage are open. Relay #419, Recover interrupted transfers, is selected. Completed issues are visible. Look for #421 under Sync engine. Check that Electron has no guided demo footer. Record any control that appears to allow edits.                       |
| Find the blocker    | Fold Client updates, search for `team/relay` and scroll if possible. Note the visible rows. From #419 follow Storage #514. Check that Storage opens in its existing tab under #500 → #512, with Persist upload offsets selected.                                                       |
| Go Back             | Check the active tab, query, fold, selected issue, body, focus and scroll against the position you recorded. Mark scroll untested if all rows fit.                                                                                                                                     |
| Find both checksums | Clear the query and search for `checksum`. Trace Relay #400 → #402 → #419 → Storage #423 and Relay #400 → #410 → Relay #428. Can you tell which repository owns each result?                                                                                                           |
| Narrow the window   | Repeat the blocker and Back at 920 × 600 in both apps. Check clipping, key and status alignment, body scrolling and keyboard access. Continue to 640 × 380 of content in Native (640 × 412 including the title bar on the review Mac). Electron’s minimum is 920 × 600.                |
| Failed load         | `bazel run //native:check` covers a missing Electron root (#999) and native failed reads with the previous position retained. The pair has no failure switch. If a load fails, record the message, what remains visible and whether retry works. Otherwise leave the human check open. |

Record completion, wrong turns, attempted browser switches and legibility for each task in each app. Keep unobserved results blank. The [acceptance review](acceptance.md) tracks what remains before a cutover decision.
