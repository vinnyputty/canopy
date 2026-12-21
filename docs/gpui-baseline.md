# Electron model baseline for the GPUI study

On 2026-12-19, the unchanged Canopy provider and tree code ran under Node 20.18.1 on an Apple M1 with 8 GiB of RAM and macOS 27.0.1 (26A434). The [large-tree benchmark](../tools/benchmark-large-trees.mjs) uses deterministic in-memory transports with zero added delay. These measurements isolate work outside the desktop UI.

## Reproduce

From the repository root with pnpm 10.22.0, run the following in a subshell. Keep the printed directory for the six JSON reports.

```sh
(
  set -eu
  export CANOPY_PERF_HEAD=fc8bf086015d52626e42ea3b72f9357b8e0dc8ef
  unset CANOPY_PERF_SOURCE CANOPY_PERF_LATENCY_MS
  trial=$(mktemp -d)
  printf '%s\n' "$trial"
  mkdir "$trial/base"
  git archive "$CANOPY_PERF_HEAD" | tar -x -C "$trial/base"
  builtin cd "$trial/base"
  pnpm install --frozen-lockfile --ignore-scripts
  for run in warmup model-1 model-2 model-3 model-4 model-5; do
    node --expose-gc tools/benchmark-large-trees.mjs > "../$run.json"
  done
)
```

## Results

Timings are medians in milliseconds with the minimum and maximum in parentheses across five fresh processes after one discarded warmup process. Each process times provider load and concurrent refresh once. For synchronous operations it reports the median of five iterations. Filter uses `region 3`, flatten expands all issues, and reconcile includes cloning the snapshot.

| Source        | Expanded rows | Calls |       Provider load |            Build |           Filter |          Flatten |           Reconcile |
| ------------- | ------------: | ----: | ------------------: | ---------------: | ---------------: | ---------------: | ------------------: |
| Jira wide     |         9,901 |   308 | 96.12 (95.64–99.87) | 3.97 (3.93–4.08) | 3.66 (3.62–3.68) | 1.64 (1.61–1.67) | 60.37 (59.34–62.94) |
| Jira tiered   |        10,101 |   313 | 61.44 (60.79–67.63) | 3.22 (3.02–3.90) | 2.48 (2.02–2.66) | 1.46 (1.43–1.61) | 62.96 (62.50–67.99) |
| Jira deep     |         2,001 | 2,004 | 16.07 (15.94–16.66) | 0.56 (0.55–0.56) | 0.33 (0.33–0.37) | 0.24 (0.24–0.27) | 11.14 (11.10–11.94) |
| GitHub wide   |         9,901 |   200 | 41.08 (40.55–43.25) | 3.82 (3.78–3.95) | 3.44 (3.35–3.55) | 1.56 (1.56–1.59) | 64.73 (64.39–65.37) |
| GitHub tiered |        10,101 |   304 | 36.30 (36.10–36.68) | 3.75 (3.69–3.94) | 2.61 (2.60–2.79) | 1.64 (1.58–1.69) | 67.98 (67.76–71.72) |
| GitHub deep   |         2,001 | 4,001 | 21.12 (20.99–26.03) | 0.54 (0.54–0.55) | 0.36 (0.36–0.37) | 0.28 (0.27–0.28) | 12.03 (11.98–12.13) |

All six processes returned the expected issue and expanded row counts, the same per-root call counts and 29,338 saved-view results. The saved view took 28.19 (27.95–30.42) ms. Refresh grouped 18 requests into six root reads with 7,130 transport calls in 261.80 (261.14–263.24) ms. Rebuilding the view afterward took 28.50 (28.27–31.03) ms.

## Paired offline comparison

On December 20, 2026, both models returned the same ordered keys and depths on all eight fixtures. Rust took 2.2–2.7 times as long to produce the filtered rows on the six large trees. The largest median difference was 3.25 ms on the tiered Jira tree. Both models produced fully expanded rows in under 1 ms at the median. These measurements stop before rendering.

Run `bazel run //native:compare` from the repository root with the [study prerequisites](../native/README.md). The command checks every fixture before printing `Model parity passed`. It prints the median, minimum and maximum in milliseconds, then the path to a JSON report with every sample, source and fixture hashes, and tool versions. Success exits zero. A mismatch reports the fixture and first differing row and skips all timings. Missing tools, failed steps and mismatches exit nonzero.

This run used the same Apple M1 Mac as the first baseline, Bazel’s Node 22.16.0, Rust 1.100.1 in release mode and the local study on top of `fc8bf086015d52626e42ea3b72f9357b8e0dc8ef`. The Rust model’s SHA-256 was `87c50b5959a499c190f3e6144bfda364951ab3f2ca2372b2d2b84ae2aa720495`. The Electron source and provider fixtures were unchanged.

The [runner](../tools/compare-models.mjs) loads each provider fixture once with zero added delay. It sends the same hierarchy and searchable fields to the [Rust runner](../native/src/bin/compare.rs). Each model starts with its tree prepared and all branches expanded. The timer covers producing visible rows, including filtering when a query is present. Electron uses `visibleRows` and, for search, `filterTree`. Rust uses `Page::rows` with the query already set. Input conversion, provider work, tree construction, serialization and result checks fall outside the timer. Each operation gets one warmup and five measured calls in the same process. Values below show the median and range in milliseconds.

| Fixture          | Rows (all / search) |              Electron all |                  Rust all |           Electron search |               Rust search |
| ---------------- | ------------------: | ------------------------: | ------------------------: | ------------------------: | ------------------------: |
| Jira wide        |         9901 / 1101 | 0.27008 (0.26083–0.28083) | 0.50833 (0.50513–0.51654) | 2.37075 (2.02904–3.18683) | 5.22846 (5.21983–5.23946) |
| Jira tiered      |        10101 / 1212 | 0.30000 (0.29692–0.31550) | 0.61492 (0.60992–0.62425) | 2.20754 (2.19392–2.74783) | 5.45296 (5.43392–5.50488) |
| Jira deep        |         2001 / 1993 | 0.05767 (0.05504–0.06629) | 0.15092 (0.15058–0.15371) | 0.44000 (0.43104–1.08513) | 1.19121 (1.18517–1.19279) |
| GitHub wide      |         9901 / 1101 | 0.30350 (0.30333–0.32946) | 0.50562 (0.49529–0.50708) | 2.09921 (2.04042–2.80588) | 5.33258 (5.32204–5.36587) |
| GitHub tiered    |        10101 / 1212 | 0.33129 (0.32404–0.34375) | 0.61958 (0.61421–0.62767) | 2.30125 (2.25962–2.87387) | 5.53042 (5.51896–5.53571) |
| GitHub deep      |         2001 / 1993 | 0.06517 (0.05912–0.07713) | 0.15383 (0.15108–0.15450) | 0.45829 (0.45300–1.00429) | 1.22354 (1.20704–1.22637) |
| Jira oversized   |              10 / 2 | 0.00025 (0.00025–0.00083) | 0.00054 (0.00046–0.00075) | 0.00192 (0.00192–0.00238) | 0.02225 (0.02017–0.02475) |
| GitHub oversized |              10 / 2 | 0.00033 (0.00021–0.00050) | 0.00054 (0.00046–0.00071) | 0.00200 (0.00192–0.00350) | 0.02258 (0.02175–0.02375) |

- Search uses `region 3` with completed issues shown. The earlier baseline hides completed issues and times filtering and flattening independently. Compare only the paired columns here. Electron searches key and summary. Rust also checks status and owner, so the agreement applies to these queries.
- Each oversized case has a 1 MiB description and two sources pointing to the same target. Electron keeps descriptions in preview data. The original Rust matcher cloned the entire issue, including its description, on each match attempt. A marker found only in the body returned zero rows in both models. The ten-row timings are too small to extrapolate to large trees.
- Electron shows relationships separately. The runners check the source, direction and target of each link against native linked leaves outside the timed formal outline. This leaves the cost of displaying links open.

## Search with prepared text

On December 20, 2026, the native model returned the same ordered rows on all eight fixtures. On the six large trees, the median time for filtered rows fell by 69–78%. Electron still produced unfiltered rows faster on all six. The comparison measures model work before the UI draws a frame.

Run `bazel run //native:compare` from the repository root. The table compares two runs with identical fixture hashes, toolchains and runner code. Each value is the median of five measured calls in milliseconds after one warmup. The first two timing columns use the native models before and after caching. The last column comes from the paired Electron run with the cache enabled on the Rust side.

| Fixture          | Rust before | Rust after | Electron |
| ---------------- | ----------: | ---------: | -------: |
| Jira wide        |     5.21625 |    1.16812 |  2.44671 |
| Jira tiered      |     5.44525 |    1.33213 |  2.32663 |
| Jira deep        |     1.18700 |    0.37292 |  0.44096 |
| GitHub wide      |     5.33708 |    1.18075 |  2.04100 |
| GitHub tiered    |     5.51383 |    1.31642 |  2.27600 |
| GitHub deep      |     1.20958 |    0.37346 |  0.44596 |
| Jira oversized   |     0.02279 |    0.00233 |  0.00192 |
| GitHub oversized |     0.02208 |    0.00208 |  0.00200 |

The [model](../native/src/model.rs) prepares lowercase key, title, status and owner text once per snapshot. Linked rows use the target’s text. A title edit updates every occurrence in the edited snapshot. Refresh replaces the index with the new snapshot. Preparing the text up front keeps that work off the first keystroke.

A separate local timing of `Page::from_issues` on the 10,101-row tiered fixtures rose from 9.01 to 11.26 ms for Jira and from 9.24 to 11.54 ms for GitHub. These are medians of three process medians, each with one warmup and five measured builds. The strings add about 1 MB per tiered snapshot, plus the index. Neither figure measures whole-app memory or startup.

The Rust model SHA-256 changed from `87c50b5959a499c190f3e6144bfda364951ab3f2ca2372b2d2b84ae2aa720495` to `b0e608881c6c2b76e5adfd030d5a67f2c18ef5661814cf23075d031a8db37a1c`.

## Local macOS arm64 package sizes

On December 20, 2026, the native study occupied 93.0% fewer bundle bytes and 93.6% fewer ZIP bytes than Electron. The study uses bundled responses and has fewer features. A full native client may need more space. Neither package is a release candidate.

Run `bazel run //native:footprint` on Apple Silicon with the [study prerequisites](../native/README.md) and populated Bazel, Cargo and Electron caches. The command verifies the cached arm64 runtime against the checksum in the installed Electron package. It looks in `~/Library/Caches/electron` or the directory specified by `electron_config_cache`. Cargo runs offline and the macOS sandbox blocks outbound IP connections from the Electron packaging step. Missing inputs or failed checks print the problem and exit nonzero. Success prints both byte counts and the report path and exits zero. The two ZIPs sit beside the report in a fresh directory under `native/target/`.

The run used macOS 27.0.1 (26A434), the unchanged Electron app at `fc8bf086015d52626e42ea3b72f9357b8e0dc8ef` and the local study. Electron Builder 26.15.3 packaged Electron 44.3.0 as an unsigned app directory. The Rust release bundle has a local ad hoc signature. Neither app was installed or launched.

| Package      | Bundle bytes |   ZIP bytes |
| ------------ | -----------: | ----------: |
| Electron     |  301,172,469 | 127,878,147 |
| Native study |   21,037,029 |   8,223,278 |

Bundle bytes sum regular file lengths and symlink text once per path. This excludes directory metadata, filesystem allocation and user data. Both ZIPs use `ditto` with compression level 6, the enclosing app directory and no resource forks. Each archive extracted to the same file inventory as its source.

### SHA-256 for the measured pair

The bundle digest covers the [ordered inventory](../tools/footprint.mjs) of relative paths, modes, sizes and either file digests or link targets. ZIP digests identify these exact archives. Timestamps can change on a rebuild.

| Artifact                 | SHA-256                                                            |
| ------------------------ | ------------------------------------------------------------------ |
| Electron runtime ZIP     | `49b91ef265c603c8888500f807484b63816069c30f87ba2b403e7c87f0f45035` |
| Electron bundle          | `11ac4edb22788b5ba42b5205af400b701d22c3ac5d480a2229b97fb7c8868971` |
| Electron main executable | `588478afc5f2bc73b6433d6e565a214dc830144be39a3d79805723292754ccd8` |
| Electron ZIP             | `47861a9d4a8c203913d8e5f311ad3a84e662d3b5b809f8ed6a58bc767ba37fe5` |
| Native bundle            | `5fcf6bc3c6cba5c0305d845ef7146343bd475c3ae0d962adb859f9be719be833` |
| Native main executable   | `6f14e8c146df313321a5ef0534a8c8c183ce5885d058bbf41cb0c3e5395f106d` |
| Native ZIP               | `4454906c6046273b1326ac9853532613112e4599aa9089d7894d1dfe27dd8dfd` |

## Live startup and memory

With continuous frame observation, the probe first saw #419 about half a second after launch in both apps. Electron showed #417 sooner in all five measured pairs. Native used 76% less resident memory at idle and 79% less at the sampled peak.

The first launch of each app took longer. Electron’s window took 1,090 ms to detect, #419 appeared in the stream at 1,304 ms and #417 at 1,403 ms. Native took 731, 828 and 1,026 ms respectively. These two warmups are separate from the five measured runs below. The OS kept its caches throughout, so the warmups tell us little about a cold boot or a live workspace.

The largest consistent difference came between observing #419 and sending the click. The median wait was 22 ms for Electron and 101 ms for Native. Each measured Native launch needed one activation request and two retries to confirm that the window would receive the click. Each retry waits 25 ms. Electron passed immediately. The wait includes the probe’s own checks. It cannot tell us the exact instant a user could have clicked.

Each row reports a separate median. We calculated click-to-selection time within each run before taking the median.

| Measurement                        | Electron median (range) | Native median (range) |
| ---------------------------------- | ----------------------: | --------------------: |
| Launch to window detection (ms)    |     340.1 (326.1–347.2) |   321.8 (310.8–393.0) |
| Launch to first observed #419 (ms) |     499.0 (480.1–501.7) |   504.3 (469.4–586.9) |
| Launch to click (ms)               |     520.9 (506.8–524.6) |   612.8 (572.6–680.8) |
| Click to #417 (ms)                 |       91.6 (78.5–100.7) |     65.8 (62.9–136.4) |
| Launch to #417 (ms)                |     613.0 (585.7–616.1) |   698.7 (635.5–773.7) |
| Idle resident memory (MiB)         |     440.9 (427.8–497.1) |   106.4 (106.1–106.7) |
| Sampled peak resident memory (MiB) |     503.6 (501.3–507.3) |   106.5 (106.1–106.8) |

### Earlier screenshot measurements

Electron reached the selected row sooner in four of five measured pairs. Its median was 150 ms lower, with overlapping ranges. Native used about 79% less summed resident memory at idle and at the sampled peak. Both apps showed #419 and then #417 on every launch. The sample contained nine Relay issues and six Storage issues. These results apply to the offline review builds and this workflow.

| Measurement from launch            | Electron median (range) | Native median (range) |
| ---------------------------------- | ----------------------: | --------------------: |
| Window detected (ms)               |     388.9 (323.3–580.3) |   453.1 (322.0–524.1) |
| Click sent (ms)                    |     550.3 (538.1–795.3) |   634.0 (502.3–702.5) |
| Selection visible (ms)             |     626.1 (613.5–876.2) |   776.3 (651.8–849.2) |
| Idle resident memory (MiB)         |     497.1 (451.0–498.1) |   105.6 (105.5–105.7) |
| Sampled peak resident memory (MiB) |     502.2 (496.9–503.0) |   105.7 (105.6–106.0) |

The median interval from click to observed change was 75 ms in Electron and 146 ms in Native. Each observation requires another window capture. Native also opens inline details and Electron changes the selection with its preview closed. This test cannot separate application work from the cost of observing a frame.

### Reproduce the desktop comparison

The review command opens both apps and clicks a row in each one. Use it only during an approved exclusive desktop session on an Apple Silicon Mac with the Swift toolchain, Accessibility and Screen Recording access. Keep the desktop unlocked and leave the mouse and keyboard alone until the command exits. Use the path and digest from the [approved review pair](../native/review.md). Set `CANOPY_DESKTOP_TOKEN` for that command only after the session owner grants access.

```sh
CANOPY_DESKTOP_TOKEN=approved-session bazel run //native:measure-review -- "<manifest path>" "<SHA-256>"
```

The command verifies both apps before and after the run. It prints `Desktop comparison passed`, medians and ranges in milliseconds and MiB, and the JSON report path. Exit 0 means all twelve launches passed. A failure names the step and exits nonzero. Once the run directory exists, the report keeps partial results. If a trial fails, check that the review app closed before trying again.

On December 20, 2026, the test used an 8 GiB Apple M1 Mac on macOS 27.0.1 (26A434). The review builds came from the working tree based on `fc8bf086015d52626e42ea3b72f9357b8e0dc8ef`. Manifest SHA-256 `16ecb6d2c01a03cb36368ddcbc50bea670695bb72f19ffd63534baf447f6aca4` identifies the exact pair. Both apps used the same local GitHub fixture and fresh disposable state. The OS cache stayed warm. Electron ran first for the warmup and the first measured pair. The first app alternated over five measured pairs.

The [probe](../native/measurement/Probe.swift) starts a monotonic clock just before launching the process. It waits for the expected window and the selection on #419, checks that the target belongs to the active review window, then clicks #417. ScreenCaptureKit streams only that window. The probe checks frames in order and uses the window server’s display timestamp for the first frame showing #417 selected after input. It records callback arrival separately. After quit, local text recognition checks both issue numbers and titles. Window discovery, stream setup and activation contribute to the time before the click. The first observed frame can arrive after the app has already drawn #419. The first instant the app could accept input is unknown.

The click targets the default window layout. Electron opened at 1000 × 650 and Native at 1000 × 682 including its title bar. A different theme, display scale or window layout can prevent recognition. The first calibration attempts failed on display initialization, click delivery and text recognition. We excluded those attempts and ran the entire schedule again.

The [memory sampler](../native/measurement/Memory.swift) sums resident bytes for the app and its descendants every 250 ms and at launch, window detection, input, response and idle. Idle is a single reading five seconds after the response. Sampled peaks can miss brief spikes. Summing resident sizes can count shared pages more than once, especially across Electron processes. The numbers include the Electron profile cleanup helper and exclude the measurement tool.

In the continuous run the idle readings landed 5.01 to 5.16 seconds after the visible response. All twelve temporary directories were empty after shutdown, and both bundles passed verification again.

### Where the startup gap came from

The original 150 ms median gap shrank to 11 ms when we repeated the test on the same builds. The probe detected Native’s window sooner on the repeat. The consistent difference came after the click, and the screenshot interval magnified it.

Each cell is the median of five runs in milliseconds. We subtracted timestamps within each run before taking medians. The columns therefore need not add up to the total.

| Series            | Process launch to window detection | Window detection to click | Click to observed selection | Total |
| ----------------- | ---------------------------------: | ------------------------: | --------------------------: | ----: |
| Original Electron |                                389 |                       215 |                        75.5 |   626 |
| Original Native   |                                453 |                       181 |                         146 |   776 |
| Repeat Electron   |                                390 |                       170 |                          79 |   653 |
| Repeat Native     |                                340 |                       186 |                         144 |   664 |

The screenshot probe logged process creation, window queries, activation requests, and the request and delivery times of each screenshot. The process creation call returned in under 1 ms in every measured repeat. Native needed one activation request each time. Electron needed none. The probe checks for a window periodically, so this test cannot tell how long the apps spent initializing internally.

In the repeat, both first screenshots arrived about 79 ms after the click. Electron already showed #417 every time. Native still showed #419 every time. The next capture cost another 62–69 ms. That delay includes waiting for the next observation.

We changed only the pause before the first post-click screenshot in a Native control, from 15 to 45 ms. All five first screenshots now showed #417. Waiting 30 ms longer reduced the median measured response from 144 to 110 ms (106–121) without any change to Native.

For a separate control we streamed each review window with ScreenCaptureKit and used the window server’s display timestamp for the first observed frame with #417 selected. We waited at least 200 ms after detecting the window and checked that it was frontmost before clicking. An initial series stopped on a failed window check. We discarded it and repeated the full schedule with a bounded wait for the same check to pass.

The median click-to-display interval was 87 ms for Electron (66–98) and 95 ms for Native (71–160). In a separate Native run, the Up arrow moved the selection without opening the new issue’s details in 94 ms (82–123). The keyboard result gives little reason to blame the inline details alone. The stream changes capture behavior and input timing. With five runs per app and overlapping ranges, it cannot establish a precise rendering penalty.

The current command uses the stream for both timing and workflow verification. It clicks as soon as the foreground and selection checks pass. The 200 ms delay applied only to the diagnostic control.

## Large-tree startup and search

Native reached the selected issue and showed the search results sooner in all five pairs. The median launch gap was 89 ms. The largest difference came after window detection. The probe waited a median of 334 ms to see the root in Electron and 124 ms in Native. Once the root appeared, it waited 16 ms before clicking Electron and 75 ms before clicking Native. The median click response was within 4 ms across apps.

| Measurement                           | Electron median (range) | Native median (range) |
| ------------------------------------- | ----------------------: | --------------------: |
| Launch to window detection (ms)       |     395.1 (388.6–662.6) |   405.9 (401.6–450.2) |
| Launch to first observed #1 (ms)      |   741.9 (683.4–1,113.6) |   552.4 (524.7–587.7) |
| Click to #2 (ms)                      |        84.2 (80.3–86.4) |     87.9 (85.4–155.7) |
| Launch to #2 (ms)                     |   839.8 (782.7–1,210.2) |   750.9 (683.7–779.7) |
| Final keystroke to filtered rows (ms) |        77.9 (59.6–97.6) |      40.7 (28.4–51.6) |
| Idle resident memory (MiB)            |     574.5 (565.6–629.3) |   184.3 (184.1–184.6) |
| Sampled peak resident memory (MiB)    |     656.8 (605.8–661.4) |   184.5 (184.2–184.8) |

The separate warmups took 1,852 ms in Electron and 1,197 ms in Native through selection, then 56 ms and 40 ms respectively for search. One measured Electron launch took 1,210 ms. The other nine measured launches finished within a second. The small pair’s median launch times were 613 ms and 699 ms. The large pair also changed the number of tabs, the data loader and the selected issue, so these runs cannot isolate the effect of issue count.

We ran the [large-tree commands](../native/review.md#large-tree-startup-and-search) on December 20, 2026 on the same M1 Mac and base revision as the small pair. The large manifest SHA-256 was `3659cc90ed9024797d5c7bb7aa1ff27401d151b6716dcb9b06f90bb3ee076ea8`. Each app loaded the same pre-parsed GitHub snapshot into its own renderer. Preparation checked every ordered key and depth against Electron’s tree functions for the full tree and the 1,212 rows including ancestors that remain for `region 3`. Electron displayed its unread tracking limit of 1,000 issues per root.

The probe clicked #2, focused search and typed `region `. After a 600 ms pause it sent the final `3`. It collected 1.5 seconds of window frames and timed the first one whose two result rows matched the final pixels. After shutdown, local text recognition verified #1, #2 and the filtered rows #202 and #1102 with their titles. A missing result within that period fails the trial. Idle memory was sampled five seconds after the matching frame with search active.

Calibration exposed a locked desktop and stalls during macOS text recognition. We excluded those attempts and ran the full alternating schedule with text recognition after shutdown using Vision revision 2. All twelve trials passed, the temporary profiles were empty and the pair passed verification again. The run covers local startup and search. It excludes live provider requests, cold boot, scrolling, expansion and refresh.

## Large-tree interactions

On December 20 we repeated the [large-tree run](../native/review.md#large-tree-startup-and-search) on the same M1 Mac and base revision. The verified manifest SHA-256 was `f307291651dcf77e40341bae064e3c4634a6e8ce39b7e2ca5f2081a8425cae83`. Both apps used fresh disposable state on every launch. We retained OS caches, ran one warmup each and alternated the order over five measured pairs. Times are milliseconds. Each cell gives the median and range. Warmups appear separately in Electron / Native order.

| Measure                | Electron             | Native              | Warmups         |
| ---------------------- | -------------------- | ------------------- | --------------- |
| First selected root    | 794.4 (714.3–973.4)  | 569.4 (514.9–610.5) | 1445.1 / 800.4  |
| Selection after launch | 893.2 (814.2–1073.5) | 756.2 (706.0–776.0) | 1541.1 / 1000.7 |
| Search                 | 79.0 (65.3–104.0)    | 51.7 (29.2–67.4)    | 69.5 / 56.7     |
| Collapse               | 73.9 (66.3–82.6)     | 71.8 (56.0–75.9)    | 69.7 / 59.4     |
| Expand                 | 89.4 (66.5–95.6)     | 61.9 (54.8–72.3)    | 80.9 / 74.1     |
| Local refresh          | 262.1 (234.2–274.4)  | 139.5 (122.5–148.4) | 260.4 / 148.4   |
| Scroll three rows      | 138.1 (132.6–163.9)  | 57.9 (49.6–73.7)    | 135.6 / 57.0    |
| Idle MiB               | 636.0 (619.0–640.4)  | 201.5 (193.1–202.6) | 643.8 / 201.3   |
| Peak MiB               | 645.1 (638.8–670.1)  | 202.7 (197.8–203.6) | 648.7 / 201.3   |

Native reached the selected child sooner in every measured pair. Two of five measured Electron launches exceeded one second, as did its warmup. These runs show that a local launch can take that long on this machine. They cannot establish what delayed an earlier session. Collapse times overlapped. Local refresh and the three-row scroll had the largest median gaps among the interactions.

Preparation checked the same ordered IDs and depths for 10,101 issues, 1,212 filtered rows and 10,001 rows with #2 collapsed. Launch ends at visible selection of #2 after a click. Search starts at the final keystroke in `region 3` and ends at #202 and #1102. We then cleared the query and checked #102 and #202 before timing these actions.

- Collapse #2 to reveal #3 and #103 in the two sampled rows. Expand it to restore #102 and #202.
- Refresh to show “Updated 27” on #102 alongside unchanged #202. Electron clones a prepared snapshot. Native reads and parses the bundled JSON and rebuilds the tree. This measures each offline path end to end. Neither app waits for a provider.
- Scroll down three rows with one wheel event, 90 pixels in Electron and 105 in Native. Check #402 and #502. This measures a single movement. Sustained scrolling and dropped frames remain untested.

For each action the probe finds the first captured display timestamp whose two row crops match the final pixels. It observes 850 ms per action, 1.5 seconds for search and 1.8 seconds for refresh. After shutdown it checks both IDs and title prefixes with Vision, retrying a crop at higher resolution if necessary. We excluded calibration runs, including one where the recognizer missed the refreshed key. No timings from earlier builds enter this table.

Peak sums resident memory across the app and its children at each sample, taken every 250 ms and at phase boundaries. Shared pages can count more than once and brief peaks can fall between samples. Idle follows five quiet seconds after the scroll frame callback. The earlier search-only run sampled idle after search.

## Remaining comparison

Cold boot, live provider latency and distribution-ready packages remain open in the [desktop audit](performance.md). Keep Electron as the default.
