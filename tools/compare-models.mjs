import 'tsx/cjs';
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync, mkdtempSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { createHash } from 'node:crypto';
import { cpus, release } from 'node:os';
import { compareRows, summarize } from './model-samples.mjs';

const require = createRequire(import.meta.url);
const { largeProvider } = require('../tests/fixtures/large-trees.ts');
const {
  buildIssueTree,
  filterTree,
  visibleRows,
} = require('../src/renderer/tree.ts');
const { issueRelationships } = require('../src/shared/relationships.ts');
const [binary, head, rust] = process.argv.slice(2);
const digest = (data) => createHash('sha256').update(data).digest('hex');
const queries = ['', 'region 3'];
const cases = [];

async function prepare(provider, shape, size) {
  const name = provider + ' ' + shape;
  const stress = shape === 'oversized';
  const fixture = largeProvider(
    provider,
    stress ? 'wide' : shape,
    size,
    cases.length,
    0,
  );
  const { issues, rootKey } = await fixture.provider.tree(fixture.rootKey);
  const ids = new Map(issues.map((issue, i) => [issue.key, i + 1]));
  if (ids.size !== size || issues.length !== size || !ids.has(rootKey))
    throw new Error(name + ' incomplete fixture');
  const links = [];
  const searches = [...queries];
  if (stress) {
    searches.push('body-only-marker');
    const target = issues.at(-1);
    for (const source of issues.slice(1, 3)) {
      source.links = [
        { key: target.key, summary: target.summary, relationship: 'blocks' },
      ];
      source.linksAvailable = true;
      links.push([ids.get(source.key), ids.get(target.key)]);
    }
  }
  // Electron keeps descriptions in preview data, outside the formal tree.
  const previews = new Map();
  if (stress)
    previews.set(rootKey, {
      issue: issues.find((issue) => issue.key === rootKey),
      description: 'body-only-marker'.padEnd(1024 * 1024, 'x'),
    });
  const records = issues.map((issue) => ({
    key: issue.key,
    parent: issue.parentKey ? ids.get(issue.parentKey) : 0,
    title: issue.summary,
    status: issue.status.name,
    owner: issue.assignee?.name ?? '',
    body: previews.get(issue.key)?.description ?? '',
  }));
  const fixtureData = {
    provider,
    root: ids.get(rootKey),
    issues: records,
    links,
  };
  const fixtureSha256 = digest(JSON.stringify(fixtureData));
  const tree = buildIssueTree(issues, rootKey);
  const expanded = new Set(ids.keys());
  function rows(query) {
    const root = query ? filterTree(tree, query, {}, false) : tree;
    return root ? visibleRows(root, expanded) : [];
  }
  function native(mode) {
    return JSON.parse(
      execFileSync(binary, [mode], {
        input: JSON.stringify({
          ...fixtureData,
          queries: mode === 'time' ? queries : searches,
        }),
        encoding: 'utf8',
        maxBuffer: 16 * 1024 * 1024,
      }),
    );
  }
  const actual = native('verify');
  const counts = [];
  for (const [i, q] of searches.entries()) {
    const expected = rows(q).map(({ node, depth }) => [node.issue.key, depth]);
    compareRows(name + ' ' + (q || 'expanded'), expected, actual[i]);
    if (
      (!q && expected.length !== size) ||
      (q === queries[1] && !expected.length) ||
      (i === 2 && expected.length)
    )
      throw new Error(name + ' unexpected result count for ' + q);
    counts.push(expected.length);
  }
  if (stress) {
    const edges = issues.slice(1, 3).flatMap((source) =>
      issueRelationships(source)
        .groups.find((g) => g.kind === 'blocked')
        .items.map((link) => [source.key, link.relationship, link.key]),
    );
    compareRows(name + ' repeated links', edges, actual[searches.length]);
    if (edges.length !== 2) throw new Error(name + ' missing repeated links');
  }
  cases.push({
    name,
    rows,
    native,
    counts,
    fixtureSha256,
    descriptionBytes: previews.get(rootKey)?.description.length ?? 0,
    repeatedLinks: links.length,
  });
}

function electronSamples(rows, q) {
  rows(q);
  const times = [];
  for (let i = 0; i < 5; i++) {
    const start = performance.now();
    const result = rows(q);
    times.push(performance.now() - start);
    if (!result.length) throw new Error('Empty timed tree');
  }
  return summarize(times);
}

function display({ median, min, max }) {
  return [median, min, max].map((x) => x.toFixed(5)).join(' / ');
}

async function run() {
  for (const provider of ['jira', 'github']) {
    for (const [shape, size] of [
      ['wide', 9901],
      ['tiered', 10101],
      ['deep', 2001],
    ])
      await prepare(provider, shape, size);
  }
  for (const provider of ['jira', 'github'])
    await prepare(provider, 'oversized', 10);
  console.log('Model parity passed');
  console.log('Prepared rows in ms (median / min / max)');
  const results = [];
  for (const {
    name,
    rows,
    native,
    counts,
    fixtureSha256,
    descriptionBytes,
    repeatedLinks,
  } of cases) {
    const times = native('time');
    const operations = queries.map((query, i) => {
      const electron = electronSamples(rows, query);
      const rust = summarize(times[i]);
      console.log(
        `${name} ${query || 'expanded'} (${counts[i]} rows)  Electron ${display(electron)}  Rust ${display(rust)}`,
      );
      return { query, rows: counts[i], electron, rust };
    });
    results.push({
      name,
      fixtureSha256,
      descriptionBytes,
      repeatedLinks,
      bodyOnlyRows: counts[2],
      operations,
    });
  }
  const sources = [
    'src/renderer/tree.ts',
    'tests/fixtures/large-trees.ts',
    'src/shared/relationships.ts',
    'native/src/model.rs',
    'native/src/bin/compare.rs',
    'tools/compare-models.mjs',
    'tools/model-samples.mjs',
  ];
  const sourceSha256 = Object.fromEntries(
    sources.map((file) => [
      file,
      digest(readFileSync(join(process.env.BUILD_WORKSPACE_DIRECTORY, file))),
    ]),
  );
  const report = {
    recordedAt: new Date().toISOString(),
    head,
    sourceSha256,
    rust,
    node: process.version,
    kernel: release(),
    cpu: cpus()[0].model,
    arch: process.arch,
    binarySha256: digest(readFileSync(binary)),
    unit: 'ms',
    warmups: 1,
    results,
  };
  const file = join(
    mkdtempSync(join(dirname(binary), 'comparison.')),
    'report.json',
  );
  writeFileSync(file, JSON.stringify(report, null, 2) + '\n');
  console.log('Report:', file);
}
run().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
