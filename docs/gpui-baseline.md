# Canopy and Canopy Electron measured

These are the size, speed and memory of Canopy, the native app, next to Canopy Electron. They were measured on December 24, 2026, on one Apple M1 Mac with 8 GB of memory and macOS 27.0.1. "Before" always means December 20, 2026: the same Mac, with earlier versions of both apps.

A median is the middle value of repeated runs. The range from the lowest to the highest value follows it in parentheses. Lower is better in every table. A "before" column shows only the median. MiB is a unit of memory, about a million bytes.

In short:

- **Size.** The packaged app is less than half the size of Canopy Electron, and about a third when zipped.
- **Memory.** Right after opening, Canopy uses about a quarter of what Electron uses. With an account open, its Node.js reader adds 42 to 71 MiB when measured alone.
- **Opening.** With an empty profile, Canopy's first window shows up sooner. With a small tree open, both take about the same time to show it. With a small tree Electron reaches the second issue sooner, with a very large one Canopy does.
- **Working in a large tree.** Refreshing and scrolling are about twice as fast in Canopy. Searching and unfolding are somewhat faster, and folding takes the same time.
- **Since December 20.** With a very large tree, Canopy's first window shows up about 0.08 seconds later. No other step got slower by more than 0.06 seconds.

## What got slower or larger

Canopy against December 20:

- **Building the list of rows in very deep trees.** A search in a chain of 2,001 issues takes 0.56 ms instead of 0.37, about 1.5 times as long. Listing all its rows takes 0.20 ms instead of 0.15. Searches in the other large trees take about 10% longer. The cause is the change that added [filters and Hide done](https://github.com/vinnyputty/canopy/pull/192): a search now first works out what to show, then lists it. We timed the code right before and right after that change to confirm it. The difference is at most 0.2 ms for a tree twice as large as Canopy opens.
- **Small tree.** The window shows up after 344 ms instead of 322. For the click, the middle value went from 66 to 88 ms. The ranges overlap, and in the large tree the same click went from 88 to 75 ms. These runs can't tell whether anything changed.
- **First window with the large tree.** It shows up after 488 ms instead of 406. Electron's took longer too, 575 ms instead of 395, so part of this may come from the Mac and not from Canopy. Both older values are from the faster of [two runs](#a-tree-with-10101-issues). We didn't look for the cause.
- **Large tree.** The first issue shows after 607 ms instead of 569, and memory is 207 MiB instead of 202. Scrolling three rows takes 64 ms instead of 58, but the rows are taller now, so the distance is longer. The second issue takes 778 ms instead of 756, search 58 instead of 52, and folding and unfolding 3 to 4 ms longer.
- **Size of the app you use.** The December 20 numbers were for the sample. The real app is about seven times as large, because it includes Node.js.

Canopy against Canopy Electron, today:

- **From launch to the second issue in the small tree** takes 679 ms in Canopy and 582 in Electron. Both show the first issue at about the same time. Most of the rest is the measuring script, which waits until it may click. It has to ask Canopy to come to the front, but not Electron. It was 699 and 613 ms on December 20.
- **Listing all rows** takes about twice as long in Canopy, and three times as long in a deep tree. That is 0.63 ms at most. Searching a deep tree was faster in Canopy on December 20 and is now slower than in Electron, by 0.1 ms.

## Size

`bazel run //:package` builds the app you use. `bazel run //:electron_package` builds Canopy Electron.

|            | Canopy Electron |      Canopy |  Difference |
| ---------- | --------------: | ----------: | ----------: |
| App, bytes |     301,062,112 | 131,606,781 | 56% smaller |
| ZIP, bytes |     127,741,998 |  43,762,630 | 66% smaller |

The Canopy ZIP was made for this page with `ditto -c -k --norsrc --keepParent --zlibCompressionLevel 6`. `//:package` itself makes only the app. The Electron ZIP is one of its installers.

The app includes Node.js, a separate program that reads GitHub and Jira for it. That is 109.8 of the 131.6 million bytes. Canopy Electron has Node.js built in.

On December 20 only the [offline sample](../native/README.md#try-the-offline-sample) was measured. It has no Node.js. This table comes from `bazel run //native:footprint`.

|            | Electron before |    Electron | Sample before |     Sample |
| ---------- | --------------: | ----------: | ------------: | ---------: |
| App, bytes |     301,172,469 | 301,173,347 |    21,037,029 | 18,655,959 |
| ZIP, bytes |     127,878,147 | 127,889,287 |     8,223,278 |  7,361,114 |

The ZIPs in this table were all made the same way, with `ditto` at compression level 6. The bundle sizes add up the files without the space that the disk rounds up to. Neither app is signed for release, and signing changes the size a little. SHA-256 of the ZIPs of the sample pair: Electron `7416228bca4d2797d18ea8310a881b7993c7943d07d4988f1b28d7a3155ce599`, sample `ed15e23557a1123024645a54f59d7874d376e2b83cfe4d2c0c37798888beea04`.

## Starting the packaged apps

Both packaged apps were opened with an empty profile, 14 times each, in two sets of seven. The time runs from starting the program until macOS first lists its window. That window can still be blank. Memory was read 10 seconds after the window appeared, and covers the app and all processes it started. No account was connected.

|                               | Canopy Electron |        Canopy |
| ----------------------------- | --------------: | ------------: |
| Launch to window (ms)         |   341 (314–628) | 232 (198–682) |
| Memory after 10 seconds (MiB) |   413 (313–414) |  104 (96–104) |
| Memory, highest seen (MiB)    |   418 (417–419) | 104 (102–104) |
| Processes                     |               4 |             1 |

With an account's tree open, Canopy also keeps its Node.js reader running. That adds memory which the table doesn't show:

- 42 MiB while it waits for its first request
- 71 MiB (71–73) after it read a tree of 1,000 issues

The reader was measured on its own, with made-up answers from GitHub. So this isn't the memory of a real session with your account. Canopy Electron does this work inside the processes that the table already counts, but its table row has no tree open either.

## The same issues in both apps

The next two sections use the [review pair](../native/review.md): both apps with the same offline issues and no account. A script opened one app at a time, clicked and typed in it, and timed the first picture that showed the result. Afterwards it read the issue numbers and titles off the pictures, to confirm that both apps showed the same issues. Each number covers ten launches per app, in two sets of five.

### A small tree

The pair opens two trees with 15 issues in total. #419 is selected at the start. The script clicks #417.

|                              |      Electron | Electron before |        Canopy | Canopy before |
| ---------------------------- | ------------: | --------------: | ------------: | ------------: |
| Launch to window (ms)        | 332 (315–710) |             340 | 344 (309–492) |           322 |
| Launch to #419 shown (ms)    | 476 (442–840) |             499 | 492 (458–582) |           504 |
| Click to #417 selected (ms)  |    79 (73–95) |              92 |   88 (65–190) |            66 |
| Launch to #417 selected (ms) | 582 (548–958) |             613 | 679 (623–751) |           699 |
| Memory, idle (MiB)           | 496 (419–499) |             441 | 107 (107–108) |           106 |
| Memory, highest seen (MiB)   | 502 (498–505) |             504 | 107 (107–108) |           107 |

### A tree with 10,101 issues

Canopy opens at most 1,000 issues of a real tree, so this is ten times more than you can load in it. The offline build has no such limit. The script clicks #2, searches for `region 3`, clears the search, folds and unfolds #2, refreshes, and scrolls three rows.

|                                    |          Electron | Electron before |        Canopy | Canopy before |
| ---------------------------------- | ----------------: | --------------: | ------------: | ------------: |
| Launch to window (ms)              |     575 (367–638) |             395 | 488 (386–566) |           406 |
| Launch to #1 shown (ms)            |   926 (682–1,061) |             794 | 607 (538–729) |           569 |
| Click to #2 selected (ms)          |       83 (77–112) |              84 |   75 (66–102) |            88 |
| Launch to #2 selected (ms)         | 1,026 (782–1,157) |             893 | 778 (722–896) |           756 |
| Last letter to search results (ms) |       73 (64–102) |              79 |    58 (38–77) |            52 |
| Fold #2 (ms)                       |        75 (67–89) |              74 |    76 (56–88) |            72 |
| Unfold #2 (ms)                     |        84 (65–95) |              89 |    65 (55–85) |            62 |
| Refresh (ms)                       |     266 (256–278) |             262 | 138 (104–149) |           140 |
| Scroll three rows (ms)             |      139 (63–162) |             138 |    64 (47–80) |            58 |
| Memory, idle (MiB)                 |     637 (612–691) |             636 | 207 (196–208) |           202 |
| Memory, highest seen (MiB)         |     660 (638–701) |             645 | 207 (200–208) |           203 |

- **Refresh** reads the offline issues again. Nobody waits for GitHub here. Each app does it in its own way: Electron copies a prepared tree, and Canopy reads the file and rebuilds the tree.
- **Scroll** is one movement of three rows. That is 90 pixels in Electron and 120 in Canopy, because its rows are taller now. It was 105 on December 20.
- The large tree was measured twice on December 20. "Before" shows the later run, except for the window and the click, which only the earlier run timed. The earlier run was the faster one for both apps. For Canopy it gave 552 ms to #1, 751 ms to #2 and 41 ms to search. Its idle memory was 184 MiB, read five seconds after the search instead of at the end.
- Steady scrolling and dropped frames weren't measured.

## Building the list of rows

This leaves out the window. It times only the code that decides which rows to show, for trees of different shapes. Both apps gave the same issues in the same order and depth for all eight trees. Times are milliseconds (thousandths of a second).

| Tree          | Rows, all / search | All rows: Electron | Canopy | Canopy before | Search: Electron | Canopy | Canopy before |
| ------------- | -----------------: | -----------------: | -----: | ------------: | ---------------: | -----: | ------------: |
| Jira wide     |      9,901 / 1,101 |               0.27 |   0.52 |          0.51 |             2.47 |   1.29 |          1.17 |
| Jira tiered   |     10,101 / 1,212 |               0.31 |   0.62 |          0.61 |             2.37 |   1.45 |          1.33 |
| Jira deep     |      2,001 / 1,993 |               0.06 |   0.20 |          0.15 |             0.45 |   0.56 |          0.37 |
| GitHub wide   |      9,901 / 1,101 |               0.30 |   0.52 |          0.51 |             2.19 |   1.30 |          1.18 |
| GitHub tiered |     10,101 / 1,212 |               0.33 |   0.63 |          0.62 |             2.47 |   1.44 |          1.32 |
| GitHub deep   |      2,001 / 1,993 |               0.06 |   0.20 |          0.15 |             0.45 |   0.55 |          0.37 |

Each tree was prepared before the timer started. Every number is the median of five calls after one warmup, and the middle of two such runs. The search is `region 3`. In the wide trees every issue is directly under the root. The tiered trees have 100 issues under the root with 99 or 100 issues under each. The deep trees are one chain of 2,001 issues. The two trees with a very long description have ten rows and took less than 0.05 ms in both apps, so they aren't in the table.

## Repeat the measurements

You need an Apple Silicon Mac with the [build tools](../native/README.md#build-and-test). For the parts that open windows, the terminal also needs **Accessibility** and **Screen Recording** permission in System Settings. Leave the mouse and keyboard alone while they run, and keep the display awake and unlocked.

These numbers come from revision `6202fdc` with the measuring scripts of this page added. The app code is the same as in that revision, except for a small style change in Canopy Electron's sidebar.

1. Build everything first, so that nothing else is running later.

   ```sh
   bazel run //:package
   bazel run //:electron_package
   bazel run //native:footprint
   bazel run //native:prepare-review
   bazel run //native:prepare-review -- --large-tree
   ```

   `footprint` prints the sizes and the path of a report. Each `prepare-review` prints a manifest path and a SHA-256 for the next step.

2. Wait until the Mac is quiet. Here each part waited until the processor was at least 85% idle three times in a row, with nothing building.

3. Measure the small and the large pair. This takes about one and a half minutes for the small pair and three for the large one.

   ```sh
   CANOPY_DESKTOP_TOKEN=approved-session bazel run //native:measure-review -- "<manifest path>" "<SHA-256>"
   ```

   `Desktop comparison passed` means that all twelve launches showed the right issues. It then prints the medians, the ranges and the path of a report with every value. If a launch fails, the command names the step and exits nonzero. Check that the review window closed before you try again.

4. Measure the packaged apps. Give full paths.

   ```sh
   bazel run //native:measure-launch -- "$PWD/native/target/Canopy.app" "$PWD/release/mac-arm64/Canopy Electron.app"
   ```

   It opens each app eight times with an empty throwaway profile and removes the profile afterwards. Your own profile isn't used. The Node.js reader comes last.

5. Compare the row lists.

   ```sh
   bazel run //native:compare
   ```

   `Model parity passed` means that both apps listed the same rows. A difference names the tree and the first row that differs, and prints no times.

## How the numbers were taken

- **Order.** Everything ran twice: small tree, large tree, packaged apps and row lists, then the same in the opposite order. The tables pool both sets. The first launch of each app in a run is a warmup and doesn't count. The apps took turns going first.
- **Conditions.** Nothing was building. Before each part the processor was 88% to 94% idle, 43% to 49% of memory was free, and about 2 GB was swapped out. The files were already in memory from earlier starts.
- **When a time stops.** macOS sends a copy of the window each time it changes. The time ends at the first copy that shows the result. The apps may have been ready slightly before that.
- **When the click happens.** The script clicks once the window is in front and the first issue is selected. Canopy needs one request to come to the front. That is why "launch to second issue" includes some of the script's own waiting.
- **Memory.** It's the resident memory of the app and its child processes, read every 250 ms. Memory that processes share is counted more than once, which affects Electron more. "Idle" is one reading, five seconds after the last action for the review pair.
- **Text recognition** runs after the app has quit, on the processor rather than the Neural Engine, so it doesn't disturb a time.

## What wasn't measured

- A start right after turning the Mac on. All starts here were warm, with the files already in memory.
- Waiting for GitHub or Jira. See [large trees](../native/README.md#large-trees-and-parts-that-cant-be-read) for how much Canopy loads.
- The whole app's memory with a real account open.
- Wide and deep trees on the desktop. The script knows where the rows of the three-level tree are, so other shapes need their own positions. [Building the list of rows](#building-the-list-of-rows) covers them without the window.
- Speed and memory on Linux, or on any other Mac.
- Builds signed for release. There are none yet.

The page [as it was on December 20](https://github.com/vinnyputty/canopy/blob/ec50d3a/docs/gpui-baseline.md) has more detail about the first measurements, including how the measuring script itself affected the times.
