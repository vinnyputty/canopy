import { execFileSync } from 'node:child_process';
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  realpathSync,
  writeFileSync,
} from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { arch, hostname, release, type } from 'node:os';
import { fileURLToPath } from 'node:url';
import { verify } from './review-pair.mjs';

const actions = ['collapse', 'expand', 'refresh', 'scroll'];
const apps = ['Canopy Electron Review.app', 'Canopy Native Review.app'];
export function summarize(trials) {
  const result = {};
  for (const app of apps) {
    const rows = trials.filter((t) => t.app === app && !t.warmup && t.result);
    result[app] = {};
    for (const metric of [
      'startupMs',
      'windowMs',
      'firstDisplayMs',
      'responseMs',
      'inputMs',
      'peakMiB',
      'idleMiB',
      ...(rows.some((t) => 'searchMs' in t.metrics)
        ? ['searchInputMs', 'searchDisplayMs', 'searchDeliveryMs', 'searchMs']
        : []),
      ...(rows.some((t) => 'collapseMs' in t.metrics)
        ? actions.map((action) => action + 'Ms')
        : []),
    ]) {
      const values = rows.map((t) => t.metrics[metric]).sort((a, b) => a - b);
      result[app][metric] = {
        median: values[Math.floor(values.length / 2)],
        min: values[0],
        max: values.at(-1),
      };
    }
  }
  return result;
}
export function metrics(result, largeTree = false, interactions = false) {
  if (
    result.error ||
    result.closed !== true ||
    result.profileRemoved !== true ||
    (largeTree
      ? result.visible?.length !== 3 ||
        result.visible.some((text) => typeof text !== 'string' || !text.trim())
      : result.visible?.length !== 2 ||
        !String(result.visible[0]).includes('419') ||
        !String(result.visible[1]).includes('417'))
  )
    throw new Error('unverified response or incomplete cleanup');
  if (!(
    result.windowMs <= result.firstDisplayMs &&
    result.firstDisplayMs <= result.inputMs &&
    result.inputMs <= result.startupMs &&
    result.startupMs <= result.deliveryMs
  ))
    throw new Error('invalid measurement order');
  const values = [
    'startupMs',
    'windowMs',
    'firstDisplayMs',
    'inputMs',
    'deliveryMs',
    ...(largeTree
      ? ['searchInputMs', 'searchDisplayMs', 'searchDeliveryMs']
      : []),
  ];
  for (const key of values)
    if (!Number.isFinite(result[key]) || result[key] < 0)
      throw new Error('invalid ' + key);
  if (
    largeTree &&
    !(
      result.deliveryMs <= result.searchInputMs &&
      result.searchInputMs <= result.searchDisplayMs &&
      result.searchDisplayMs <= result.searchDeliveryMs
    )
  )
    throw new Error('invalid search measurement order');
  const interactionMetrics = {};
  if (interactions) {
    if (
      !largeTree ||
      !Array.isArray(result.interactions) ||
      result.interactions.length !== actions.length
    )
      throw new Error('missing complete interaction evidence');
    let previous = result.searchDeliveryMs;
    for (const [index, action] of actions.entries()) {
      const entry = result.interactions[index];
      if (
        !entry ||
        entry.action !== action ||
        !['inputMs', 'displayMs', 'receivedMs'].every(
          (key) => Number.isFinite(entry[key]) && entry[key] >= 0,
        ) ||
        !(
          previous <= entry.inputMs &&
          entry.inputMs <= entry.displayMs &&
          entry.displayMs <= entry.receivedMs
        ) ||
        typeof entry.visible !== 'string' ||
        !entry.visible.trim()
      )
        throw new Error('invalid ' + action + ' interaction evidence');
      interactionMetrics[action + 'Ms'] = entry.displayMs - entry.inputMs;
      previous = entry.receivedMs;
    }
    if (!(result.samples?.at(-1)?.ms >= previous + 5000))
      throw new Error('missing idle five seconds after scroll');
  }
  if (!Array.isArray(result.frames) || !result.frames.length)
    throw new Error('missing frame evidence');
  for (const frame of result.frames) {
    if (
      !Number.isFinite(frame.displayMs) ||
      frame.displayMs < 0 ||
      !Number.isFinite(frame.receivedMs) ||
      frame.receivedMs < frame.displayMs ||
      typeof frame.originSelected !== 'boolean' ||
      typeof frame.targetSelected !== 'boolean' ||
      typeof frame.afterInput !== 'boolean'
    )
      throw new Error('invalid frame evidence');
  }
  if (
    !result.frames.some(
      (f) =>
        f.displayMs === result.firstDisplayMs &&
        f.originSelected &&
        !f.afterInput &&
        f.receivedMs <= result.inputMs,
    ) ||
    !result.frames.some(
      (f) =>
        f.displayMs === result.startupMs &&
        f.receivedMs === result.deliveryMs &&
        f.targetSelected &&
        f.afterInput,
    )
  )
    throw new Error('missing matching selection frames');
  if (
    largeTree &&
    !result.frames.some(
      (f) =>
        f.searchMatched === true &&
        f.afterInput &&
        f.displayMs === result.searchDisplayMs &&
        f.receivedMs === result.searchDeliveryMs,
    )
  )
    throw new Error('missing matching search frame');
  if (
    !Array.isArray(result.samples) ||
    !result.samples.length ||
    result.samples.at(-1).phase !== 'idle'
  )
    throw new Error('missing final idle sample');
  const sums = result.samples.map((s) => {
    if (!s.rss || !Number.isFinite(s.ms) || typeof s.phase !== 'string')
      throw new Error('invalid memory sample');
    const bytes = Object.values(s.rss);
    if (!bytes.length || bytes.some((n) => !Number.isFinite(n) || n < 0))
      throw new Error('invalid RSS');
    return bytes.reduce((a, b) => a + b, 0) / 1048576;
  });
  return {
    ...Object.fromEntries(values.map((k) => [k, result[k]])),
    ...interactionMetrics,
    responseMs: result.startupMs - result.inputMs,
    ...(largeTree
      ? { searchMs: result.searchDisplayMs - result.searchInputMs }
      : {}),
    peakMiB: Math.max(...sums),
    idleMiB: sums.at(-1),
  };
}
export function run(args, dependencies = {}) {
  const env = dependencies.env ?? process.env;
  const execute = dependencies.execute ?? execFileSync;
  const check = dependencies.verify ?? verify;
  const print = dependencies.print ?? console.log;
  if (!env.CANOPY_DESKTOP_TOKEN)
    throw new Error('CANOPY_DESKTOP_TOKEN is required');
  if (args.length !== 2 || !env.BUILD_WORKSPACE_DIRECTORY)
    throw new Error(
      'expected manifest and SHA-256 with BUILD_WORKSPACE_DIRECTORY',
    );
  const workspace = resolve(env.BUILD_WORKSPACE_DIRECTORY);
  const file = resolve(workspace, args[0]);
  const parent = join(workspace, 'native/target');
  mkdirSync(parent, { recursive: true });
  const directory = mkdtempSync(join(parent, 'measurement.'));
  const reportPath = join(directory, 'report.json');
  const report = {
    manifest: file,
    manifestSha256: args[1],
    machine: {
      hostname: hostname(),
      os: type(),
      release: release(),
      arch: arch(),
    },
    command: ['bazel', 'run', '//native:measure-review', '--', ...args],
    schedule:
      'one warmup per app, Electron first; five measured pairs, alternating first app',
    method:
      'Continuous window frame stream: firstDisplayMs is the WindowServer display timestamp for selected #419; startupMs is the display timestamp for selected #417 after input, relative to process launch. responseMs measures input to that display; deliveryMs records callback arrival. Input follows observation of #419 without a deliberate delay. Summed process-tree resident bytes every 250 ms and at boundaries. Idle after five seconds. OS caches retained.',
    trials: [],
    failures: [],
  };
  const save = () => {
    writeFileSync(reportPath + '.tmp', JSON.stringify(report, null, 2) + '\n');
    renameSync(reportPath + '.tmp', reportPath);
  };
  let step = 'verify before';
  try {
    save();
    check(file, args[1]);
    const manifest = JSON.parse(readFileSync(file, 'utf8'));
    const largeTree = manifest.largeTree === true;
    const interactions = largeTree && manifest.interactions === true;
    report.baseCommit = manifest.baseCommit;
    if (largeTree) {
      report.largeTree = true;
      report.method =
        'Continuous window frame stream: firstDisplayMs records selected root Service 0; startupMs records selected child #2 after input. Search measures the final 3 in region 3 through the first frame matching the verified #202 and #1102 rows. Delivery timestamps record callback arrival. Summed process-tree resident bytes every 250 ms and at boundaries. Idle five seconds after the matching frame. OS caches retained.';
    }
    if (interactions) {
      report.interactions = true;
      report.method = report.method.replace(
        'Idle five seconds after the matching frame. ',
        '',
      );
      report.method +=
        ' Collapse, expand, refresh and scroll measure input to verified display in that order after search. Idle five seconds after the last interaction callback.';
    }
    step = 'compile probe';
    const probe = join(directory, 'probe');
    execute(
      '/usr/bin/xcrun',
      [
        'swiftc',
        '-O',
        '-parse-as-library',
        join(workspace, 'native/measurement/Memory.swift'),
        join(workspace, 'native/measurement/Probe.swift'),
        '-o',
        probe,
      ],
      { encoding: 'utf8', env },
    );
    const schedule = [
      apps,
      ...Array.from({ length: 5 }, (_, i) =>
        i % 2 ? [...apps].reverse() : apps,
      ),
    ];
    for (const [pair, order] of schedule.entries())
      for (const app of order) {
        step = app + ' ' + (pair === 0 ? 'warmup' : 'trial ' + pair);
        const profile = mkdtempSync(join(directory, 'profile.'));
        console.error('Measuring ' + step);
        const output = join(
          directory,
          'trial-' + report.trials.length + '.json',
        );
        const trial = { app, warmup: pair === 0, pair, profile, output };
        report.trials.push(trial);
        save();
        try {
          execute(
            probe,
            [
              join(dirname(file), app),
              profile,
              output,
              ...(largeTree ? ['--large-tree'] : []),
              ...(interactions ? ['--interactions'] : []),
            ],
            {
              encoding: 'utf8',
              env,
            },
          );
        } finally {
          try {
            trial.result = JSON.parse(readFileSync(output, 'utf8'));
          } catch {}
          save();
        }
        trial.metrics = metrics(trial.result ?? {}, largeTree, interactions);
        if (largeTree && trial.warmup)
          print(
            `${app} warmup: startupMs ${trial.metrics.startupMs.toFixed(1)}, searchMs ${trial.metrics.searchMs.toFixed(1)}${interactions ? actions.map((action) => ', ' + action + 'Ms ' + trial.metrics[action + 'Ms'].toFixed(1)).join('') : ''}`,
          );
        save();
      }
    step = 'verify after';
    check(file, args[1]);
    report.summary = summarize(report.trials);
    save();
    print('Desktop comparison passed');
    for (const [app, summary] of Object.entries(report.summary))
      print(
        app +
          ': ' +
          Object.entries(summary)
            .map(
              ([k, v]) =>
                `${k} ${v.median.toFixed(1)} (${v.min.toFixed(1)}–${v.max.toFixed(1)})`,
            )
            .join(', '),
      );
    print('Report: ' + reportPath);
    return report;
  } catch (error) {
    report.failures.push({
      step,
      error: error.message,
      stderr: error.stderr?.toString(),
    });
    save();
    throw new Error(
      step +
        ': ' +
        error.message +
        '\n' +
        (error.stderr?.toString() ?? '') +
        '\nReport: ' +
        reportPath,
    );
  }
}
if (
  process.argv[1] &&
  realpathSync(fileURLToPath(import.meta.url)) === realpathSync(process.argv[1])
) {
  try {
    run(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
