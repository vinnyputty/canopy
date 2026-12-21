import 'tsx/cjs';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { writeFileSync } from 'node:fs';
const require = createRequire(import.meta.url);
const { largeProvider } = require('../tests/fixtures/large-trees.ts');
const {
  buildIssueTree,
  filterTree,
  visibleRows,
} = require('../src/renderer/tree.ts');
const output = process.argv[2];
if (!output || process.argv.length !== 3)
  throw new Error('Usage: node tools/large-review.mjs <output file>');
const fixture = largeProvider('github', 'tiered', 10101, 0, 0);
const { rootKey, issues } = await fixture.provider.tree(fixture.rootKey);
const { largeReviewFixture } = require('../tests/fixtures/review-data.ts');
const refresh = {
  key: 'sample/project-0#102',
  title:
    'Updated 27: investigate queue saturation and retry budget for region 2',
};
const review = largeReviewFixture({ rootKey, issues, refresh });
const snapshot = await review.provider.tree(rootKey);
const tree = buildIssueTree(snapshot.issues, snapshot.rootKey);
const expanded = new Set(review.workspace.tabs[0].expanded);
const rows = visibleRows(tree, expanded).map(({ node, depth }) => [
  node.issue.key,
  depth,
]);
const filtered = visibleRows(
  filterTree(tree, 'region 3', {}, false),
  expanded,
).map(({ node, depth }) => [node.issue.key, depth]);
if (
  issues.length !== 10101 ||
  expanded.size !== 10101 ||
  rows.length !== 10101 ||
  filtered.length !== 1212 ||
  rows[2][0] !== 'sample/project-0#102' ||
  filtered[2][0] !== 'sample/project-0#202' ||
  filtered[3][0] !== 'sample/project-0#1102' ||
  rows[0][0] !== rootKey ||
  rows[1][0] !== 'sample/project-0#2'
)
  throw new Error('Incomplete large review fixture');
const collapsed = new Set(expanded);
collapsed.delete(rows[1][0]);
assert.deepEqual(
  visibleRows(tree, collapsed).map(({ node, depth }) => [
    node.issue.key,
    depth,
  ]),
  [...rows.slice(0, 2), ...rows.slice(102)],
  'unexpected collapsed order',
);
const next = await review.provider.tree(rootKey);
assert.deepEqual(
  visibleRows(buildIssueTree(next.issues, rootKey), expanded).map(
    ({ node, depth }) => [node.issue.key, depth],
  ),
  rows,
  'unexpected refreshed order',
);
if (
  next.issues.find((i) => i.key === refresh.key)?.summary !== refresh.title ||
  snapshot.issues.find((i) => i.key === refresh.key)?.summary === refresh.title
)
  throw new Error('Missing visible refresh change');
writeFileSync(
  output,
  JSON.stringify({ rootKey, issues, rows, filtered, refresh }) + '\n',
);
console.log(
  `Wrote ${rows.length} rows and ${filtered.length} filtered rows to ${output}`,
);
