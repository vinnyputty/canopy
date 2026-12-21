import { isDeepStrictEqual } from 'node:util';

export function compareRows(name, expected, actual) {
  for (let i = 0; i < Math.max(expected.length, actual.length); i++) {
    if (!isDeepStrictEqual(expected[i], actual[i])) {
      const show = (row) => (row === undefined ? 'end' : JSON.stringify(row));
      throw new Error(
        `${name}, row ${i + 1}: Electron ${show(expected[i])}, Rust ${show(actual[i])}`,
      );
    }
  }
}

export function summarize(samples) {
  if (
    samples.length !== 5 ||
    !samples.every((x) => Number.isFinite(x) && x >= 0)
  )
    throw new Error('Expected five finite, nonnegative times');
  const sorted = [...samples].sort((a, b) => a - b);
  return { samples, median: sorted[2], min: sorted[0], max: sorted[4] };
}
