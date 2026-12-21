import assert from 'node:assert/strict';
import { test } from 'node:test';
import { compareRows, summarize } from './model-samples.mjs';

test('ordered parity reports the first changed, extra or missing row', () => {
  const root = ['#400', 0],
    a = ['#419', 1],
    b = ['#423', 2];
  compareRows('deep', [root, a, b], [root, a, b]);
  for (const other of [[root, b, a], [root, ['#419', 2], b], [root]]) {
    assert.throws(
      () => compareRows('deep', [root, a, b], other),
      /deep, row 2: Electron .*#419.*Rust/,
    );
  }
  assert.throws(
    () => compareRows('wide', [root], [root, a]),
    /wide, row 2: Electron end.*#419/,
  );
  assert.throws(
    () => compareRows('links', [['a', 'blocks', 'b']], [['c', 'blocks', 'b']]),
    /links, row 1/,
  );
});

test('summary preserves sample order and rejects incomplete or invalid measurements', () => {
  const samples = [12, 1, 100, 3, 2];
  assert.deepEqual(summarize(samples), {
    samples: [12, 1, 100, 3, 2],
    median: 3,
    min: 1,
    max: 100,
  });
  for (const bad of [
    [],
    [0, 1, 2, 3],
    [1, 2, 3, 4, 5, 6],
    [0, 1, 2, 3, NaN],
    [1, 2, 3, 4, Infinity],
    [1, 2, 3, 4, -1],
  ])
    assert.throws(() => summarize(bad), /five finite/);
});
