import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  mkdtempSync,
  mkdirSync,
  writeFileSync,
  readFileSync,
  readdirSync,
  rmSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { metrics, run, summarize } from './measure-review.mjs';
const sample = {
  startupMs: 4,
  closed: true,
  profileRemoved: true,
  visible: ['419', '417'],
  windowMs: 2,
  inputMs: 3,
  firstDisplayMs: 2.5,
  deliveryMs: 5,
  frames: [
    {
      displayMs: 2.5,
      receivedMs: 2.8,
      originSelected: true,
      targetSelected: false,
      afterInput: false,
    },
    {
      displayMs: 4,
      receivedMs: 5,
      originSelected: false,
      targetSelected: true,
      afterInput: true,
    },
  ],
  samples: [
    { ms: 0, phase: 'startup', rss: { 1: 1048576, 2: 2097152 } },
    { ms: 1, phase: 'idle', rss: { 1: 1048576 } },
  ],
};
test('memory sums process RSS and requires final idle and valid metrics', () => {
  assert.equal(metrics(sample).peakMiB, 3);
  assert.equal(metrics(sample).idleMiB, 1);
  for (const bad of [
    { ...sample, startupMs: -1 },
    { ...sample, error: 'failure' },
    { ...sample, closed: false },
    { ...sample, profileRemoved: false },
    { ...sample, visible: [] },
    { ...sample, samples: [] },
    { ...sample, firstDisplayMs: NaN },
    { ...sample, deliveryMs: 3 },
    { ...sample, inputMs: 2 },
    { ...sample, visible: ['417', '419'] },
    { ...sample, frames: [] },
    { ...sample, frames: sample.frames.slice(1) },
    { ...sample, frames: sample.frames.slice(0, 1) },
    ...[
      'displayMs',
      'receivedMs',
      'originSelected',
      'targetSelected',
      'afterInput',
    ].map((key) => ({
      ...sample,
      frames: [{ ...sample.frames[0], [key]: null }, sample.frames[1]],
    })),
    {
      ...sample,
      frames: [sample.frames[0], { ...sample.frames[1], receivedMs: 3 }],
    },
    {
      ...sample,
      frames: [
        sample.frames[0],
        { ...sample.frames[1], targetSelected: false },
      ],
    },
    { ...sample, samples: [{ ms: 0, phase: 'idle', rss: { 1: -1 } }] },
  ])
    assert.throws(() => metrics(bad));
});
test('consent refuses before launching', () =>
  assert.throws(
    () => run([], { env: {}, execute: () => assert.fail() }),
    /TOKEN/,
  ));
for (const fail of [false, true])
  test(
    'orchestration ' +
      (fail ? 'retains failed trial' : 'alternates and verifies'),
    () => {
      const workspace = mkdtempSync(join(tmpdir(), 'measure-test.'));
      try {
        writeFileSync(
          join(workspace, 'manifest.json'),
          JSON.stringify({ baseCommit: 'abc' }),
        );
        let checks = 0;
        const calls = [];
        const deps = {
          env: {
            CANOPY_DESKTOP_TOKEN: 'yes',
            BUILD_WORKSPACE_DIRECTORY: workspace,
          },
          verify: () => checks++,
          print: () => {},
          execute: (cmd, args) => {
            calls.push([cmd, args]);
            if (cmd === '/usr/bin/xcrun') return;
            assert.equal(args.length, 3);
            assert.equal(readdirSync(args[1]).length, 0);
            writeFileSync(args[2], JSON.stringify(sample));
            if (fail)
              throw Object.assign(new Error('probe failed'), {
                stderr: 'specific failure',
              });
          },
        };
        if (fail) {
          assert.throws(
            () => run(['manifest.json', 'digest'], deps),
            /specific failure/,
          );
          const dir = join(
            workspace,
            'native/target',
            readdirSync(join(workspace, 'native/target'))[0],
          );
          const report = JSON.parse(readFileSync(join(dir, 'report.json')));
          assert.deepEqual(report.trials[0].result, sample);
          assert.equal(report.failures.length, 1);
        } else {
          const report = run(['manifest.json', 'digest'], deps);
          assert.equal(checks, 2);
          assert.equal(report.trials.length, 12);
          assert.equal(report.trials.filter((t) => t.warmup).length, 2);
          assert.match(report.trials[4].app, /Native/);
          assert.equal(
            report.summary['Canopy Electron Review.app'].peakMiB.median,
            3,
          );
          assert.equal(calls.length, 13);
        }
      } finally {
        rmSync(workspace, { recursive: true, force: true });
      }
    },
  );

test('display and response summaries exclude warmups and show median and range', () => {
  assert.equal(metrics(sample).responseMs, 1);
  const trials = [1, 3, 2].map((n) => ({
    app: 'Canopy Electron Review.app',
    result: sample,
    metrics: { ...metrics(sample), firstDisplayMs: n, responseMs: n * 2 },
  }));
  trials.push({
    ...trials[0],
    warmup: true,
    metrics: { firstDisplayMs: 999, responseMs: 999 },
  });
  const summary = summarize(trials)['Canopy Electron Review.app'];
  assert.deepEqual(summary.firstDisplayMs, { median: 2, min: 1, max: 3 });
  assert.deepEqual(summary.responseMs, { median: 4, min: 2, max: 6 });
});

const largeSample = {
  ...sample,
  visible: ['#1 Service 0', '#2 Service 1', 'Search match'],
  searchInputMs: 6,
  searchDisplayMs: 7,
  searchDeliveryMs: 8,
  frames: [
    ...sample.frames,
    {
      displayMs: 7,
      receivedMs: 8,
      originSelected: false,
      targetSelected: false,
      afterInput: true,
      searchMatched: true,
    },
  ],
};
test('large search requires ordered timestamps, OCR and matching frame evidence', () => {
  assert.equal(metrics(largeSample, true).searchMs, 1);
  for (const change of [
    { searchInputMs: 4 },
    { searchDisplayMs: 5 },
    { searchDeliveryMs: 6 },
    { searchInputMs: NaN },
    { searchDisplayMs: Infinity },
    { searchDeliveryMs: -1 },
    { visible: ['one', 'two'] },
    { visible: ['one', 'two', ''] },
    { closed: false },
    { profileRemoved: false },
    { frames: sample.frames },
    ...['searchMatched', 'afterInput', 'displayMs', 'receivedMs'].map(
      (key) => ({
        frames: [...sample.frames, { ...largeSample.frames[2], [key]: null }],
      }),
    ),
  ])
    assert.throws(() => metrics({ ...largeSample, ...change }, true));
});
test('large manifest passes variant flag and reports separate search metrics and warmups', () => {
  const workspace = mkdtempSync(join(tmpdir(), 'measure-large-test.'));
  try {
    writeFileSync(
      join(workspace, 'manifest.json'),
      JSON.stringify({ baseCommit: 'abc', largeTree: true }),
    );
    const printed = [];
    const report = run(['manifest.json', 'digest'], {
      env: {
        CANOPY_DESKTOP_TOKEN: 'yes',
        BUILD_WORKSPACE_DIRECTORY: workspace,
      },
      verify: () => {},
      print: (line) => printed.push(line),
      execute: (cmd, args) => {
        if (cmd === '/usr/bin/xcrun') return;
        assert.equal(args[3], '--large-tree');
        writeFileSync(args[2], JSON.stringify(largeSample));
      },
    });
    assert.equal(
      report.summary['Canopy Electron Review.app'].searchMs.median,
      1,
    );
    assert.equal(
      report.summary['Canopy Electron Review.app'].searchInputMs.median,
      6,
    );
    assert.equal(
      printed.filter((line) => /warmup: startupMs .*searchMs/.test(line))
        .length,
      2,
    );
    assert.doesNotMatch(report.method, /419|417/);
  } finally {
    rmSync(workspace, { recursive: true, force: true });
  }
});

const interactionSample = {
  ...largeSample,
  interactions: ['collapse', 'expand', 'refresh', 'scroll'].map(
    (action, i) => ({
      action,
      inputMs: 9 + i * 3,
      displayMs: 10 + i * 3,
      receivedMs: 11 + i * 3,
      visible: 'Verified ' + action,
    }),
  ),
  samples: [{ ms: 5020, phase: 'idle', rss: { 1: 1048576 } }],
};
test('interactions require every ordered action and final idle evidence', () => {
  assert.equal(metrics(interactionSample, true, true).scrollMs, 1);
  for (const interactions of [
    undefined,
    [],
    interactionSample.interactions.slice(1),
    ...['action', 'inputMs', 'displayMs', 'receivedMs', 'visible'].map((key) =>
      interactionSample.interactions.map((entry, i) =>
        i === 2 ? { ...entry, [key]: null } : entry,
      ),
    ),
    interactionSample.interactions.map((entry, i) =>
      i === 1 ? { ...entry, inputMs: 0 } : entry,
    ),
    interactionSample.interactions.map((entry, i) =>
      i === 1 ? { ...entry, visible: ' ' } : entry,
    ),
  ])
    assert.throws(() =>
      metrics({ ...interactionSample, interactions }, true, true),
    );
  assert.throws(
    () =>
      metrics({ ...interactionSample, samples: sample.samples }, true, true),
    /idle/,
  );
  assert.throws(() => metrics(interactionSample, false, true));
});
test('interaction manifest reports action summaries and warmups with ordered flags', () => {
  const workspace = mkdtempSync(join(tmpdir(), 'measure-interactions.'));
  try {
    writeFileSync(
      join(workspace, 'manifest.json'),
      JSON.stringify({ largeTree: true, interactions: true }),
    );
    const printed = [];
    const report = run(['manifest.json', 'digest'], {
      env: {
        CANOPY_DESKTOP_TOKEN: 'yes',
        BUILD_WORKSPACE_DIRECTORY: workspace,
      },
      verify: () => {},
      print: (line) => printed.push(line),
      execute: (cmd, args) => {
        if (cmd === '/usr/bin/xcrun') return;
        assert.deepEqual(args.slice(3), ['--large-tree', '--interactions']);
        writeFileSync(args[2], JSON.stringify(interactionSample));
      },
    });
    assert.equal(
      report.summary['Canopy Native Review.app'].refreshMs.median,
      1,
    );
    assert.equal(
      printed.filter((line) => /warmup:.*scrollMs/.test(line)).length,
      2,
    );
  } finally {
    rmSync(workspace, { recursive: true, force: true });
  }
});
