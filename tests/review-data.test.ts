import assert from 'node:assert/strict';
import { test } from 'node:test';
import { reviewFixture, reviewRequest } from './fixtures/review-data';
const data = require('../native/fixtures/github.json');
test('review trees, preview and blocker use offline GitHub responses', async () => {
  const f = reviewFixture(data);
  assert.equal(
    (await f.provider.preview('team/relay#419')).issue.key,
    'team/relay#419',
  );
  for (const key of ['team/relay#400', 'team/storage#500'])
    assert.equal((await f.provider.tree(key)).rootKey, key);
  const graph = await f.provider.relationships('team/relay#419');
  assert.deepEqual(
    graph.groups.find((g) => g.kind === 'blockers')?.items.map((i) => i.key),
    ['team/storage#514'],
  );
  assert.equal(f.workspace.tabs[0].selectedKey, 'team/relay#419');
  assert.ok(f.workspace.tabs.every((tab) => !tab.hideDone));
});
test('review refuses writes and unexpected reads', async () => {
  const f = reviewFixture(data);
  await assert.rejects(f.provider.update(), /read-only/);
  await assert.rejects(f.provider.rank(), /read-only/);
  await assert.rejects(f.disconnect(), /fixed/);
  assert.throws(() => f.openIssue(), /disabled/);
  const request = reviewRequest(data);
  await assert.rejects(request('/user', { method: 'POST' }), /read-only/);
  await assert.rejects(request('https://example.com/user'), /external host/);
  await assert.rejects(request('/unavailable'), /refused/);
});

test('recorded pages are repaged to the request size without losing the tail', async () => {
  const request = reviewRequest(data);
  const endpoint = '/repos/team/relay/issues/402/sub_issues';
  for (const [query, expected] of [
    ['', [417, 419, 421]],
    ['?per_page=100', [417, 419, 421]],
    ['?per_page=2&page=1', [417, 419]],
    ['?per_page=2&page=2', [421]],
    ['?per_page=2&page=3', []],
  ] as const) {
    const result = await request(endpoint + query);
    assert.deepEqual(
      result.map((issue: any) => issue.number),
      expected,
    );
    if (result[0]) result[0].number = -1;
  }
  for (const query of ['?page=0', '?page=abc', '?per_page=0', '?per_page=101'])
    await assert.rejects(request(endpoint + query), /invalid pagination/);
});

test('large review serves generated production rows and refuses other roots', async () => {
  const { largeProvider } = await import('./fixtures/large-trees');
  const { largeReviewFixture } = await import('./fixtures/review-data');
  const { buildIssueTree, filterTree, visibleRows } =
    await import('../src/renderer/tree');
  const source = largeProvider('github', 'tiered', 10101, 0, 0);
  const data = await source.provider.tree(source.rootKey);
  const expanded = new Set(data.issues.map((issue) => issue.key));
  const rows = (issues: typeof data.issues, query: string) => {
    const tree = buildIssueTree(issues, data.rootKey);
    assert.ok(tree);
    return visibleRows(
      query ? filterTree(tree, query, {}, false)! : tree,
      expanded,
    ).map(({ node, depth }) => [node.issue.key, depth] as [string, number]);
  };
  const generated = {
    ...data,
    refresh: { key: 'sample/project-0#102', title: 'Updated 27' },
    rows: rows(data.issues, ''),
    filtered: rows(data.issues, 'region 3'),
  };
  const fixture = largeReviewFixture(JSON.parse(JSON.stringify(generated)));
  const actual = await fixture.provider.tree(data.rootKey);
  const next = await fixture.provider.tree(data.rootKey);
  assert.equal(
    next.issues.find((i) => i.key === generated.refresh.key)?.summary,
    generated.refresh.title,
  );
  assert.match(
    actual.issues.find((i) => i.key === generated.refresh.key)!.summary,
    /^Service 27:/,
  );
  assert.deepEqual(rows(next.issues, ''), generated.rows);
  const broken = largeReviewFixture({
    ...generated,
    refresh: { key: 'missing', title: 'Updated' },
  });
  await broken.provider.tree(data.rootKey);
  await assert.rejects(
    broken.provider.tree(data.rootKey),
    /Missing refresh issue/,
  );
  assert.equal(actual.issues.length, 10101);
  assert.deepEqual(rows(actual.issues, ''), generated.rows);
  assert.deepEqual(rows(actual.issues, 'region 3'), generated.filtered);
  assert.equal(generated.rows.length, 10101);
  assert.ok(generated.filtered.length > 0);
  assert.deepEqual(generated.rows.slice(0, 2), [
    [data.rootKey, 0],
    ['sample/project-0#2', 1],
  ]);
  assert.equal(fixture.workspace.tabs.length, 1);
  assert.equal(fixture.workspace.tabs[0].selectedKey, data.rootKey);
  assert.equal(fixture.workspace.tabs[0].hideDone, false);
  assert.equal(fixture.workspace.tabs[0].expanded.length, 10101);
  await assert.rejects(fixture.provider.tree('other'), /refused/);
  await assert.rejects(fixture.provider.update(), /read-only/);
  await assert.rejects(fixture.provider.rank(), /read-only/);
});
