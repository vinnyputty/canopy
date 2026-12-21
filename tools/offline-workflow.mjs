import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import 'tsx/cjs';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { showDemoTour } = require('../src/renderer/demo-tour.ts');
const { reviewFixture } = require('../tests/fixtures/review-data.ts');
const {
  buildIssueTree,
  ancestorPath,
  filterTree,
  flattenVisible,
  expansionKeys,
  visibleRows,
} = require('../src/renderer/tree.ts');
const { relationshipDestination } = require('../src/renderer/relationships.ts');
const { activateTab, visit, travel } = require('../src/renderer/workspace.ts');
let step = 'read fixture';
const check = (actual, expected) => assert.deepEqual(actual, expected);
try {
  const reviewOrder = JSON.parse(
    readFileSync(join(dirname(process.argv[2]), 'github-order.json'), 'utf8'),
  );
  const fixture = JSON.parse(readFileSync(process.argv[2], 'utf8'));
  const {
    provider,
    workspace: initial,
    windowSize,
    connection,
  } = reviewFixture(fixture);
  step = 'review startup';
  check(showDemoTour(true, [connection]), false);
  check(windowSize, { width: 1000, height: 650 });
  check(initial.activeTabId, 'relay');
  check(
    initial.tabs.map((t) => [t.rootKey, t.hideDone]),
    [
      ['team/relay#400', false],
      ['team/storage#500', false],
    ],
  );
  check(initial.tabs[0].selectedKey, 'team/relay#419');
  check((await provider.preview('team/relay#419')).issue.key, 'team/relay#419');
  step = 'load Relay and Storage trees';
  const relay = await provider.tree('team/relay#400');
  const storage = await provider.tree('team/storage#500');
  const tree = buildIssueTree(relay.issues, relay.rootKey);
  const storageTree = buildIssueTree(storage.issues, storage.rootKey);
  step = 'complete ordered trees';
  for (const [name, root] of [
    ['relay', tree],
    ['storage', storageTree],
  ])
    check(
      visibleRows(root, new Set(expansionKeys(root))).map(({ node, depth }) => [
        node.issue.key,
        depth,
      ]),
      reviewOrder[name],
    );
  step = 'resume path';
  check(
    ancestorPath(tree, 'team/storage#423').map((n) => n.issue.key),
    ['team/relay#400', 'team/relay#402', 'team/relay#419', 'team/storage#423'],
  );
  step = 'checksum search paths';
  const filtered = filterTree(tree, 'checksum', {}, false);
  check(
    flattenVisible(filtered, new Set(expansionKeys(filtered))).map(
      (n) => n.issue.key,
    ),
    [
      'team/relay#400',
      'team/relay#402',
      'team/relay#419',
      'team/storage#423',
      'team/relay#410',
      'team/relay#428',
    ],
  );
  step = 'storage blocker';
  const graph = await provider.relationships('team/relay#419');
  check(
    graph.groups.find((g) => g.kind === 'blockers')?.items.map((i) => i.key),
    ['team/storage#514'],
  );
  check(
    ancestorPath(storageTree, 'team/storage#514').map((n) => n.issue.key),
    [500, 512, 514].map((n) => `team/storage#${n}`),
  );
  const origin = {
    id: 'relay',
    connectionId: 'offline',
    rootKey: 'team/relay#400',
    hideDone: false,
    expanded: ['team/relay#400', 'team/relay#402', 'team/relay#419'],
    selectedKey: 'team/relay#419',
    scrollTop: 38,
  };
  const target = {
    id: 'storage',
    connectionId: 'offline',
    rootKey: 'team/storage#500',
    expanded: [],
    hideDone: false,
    scrollTop: 80,
  };
  const queries = { relay: 'team/relay', storage: '' };
  const expectedOrigin = structuredClone(origin);
  const workspace = { tabs: [origin, target], activeTabId: origin.id };
  step = 'route existing tab';
  const destination = relationshipDestination(
    'offline',
    'team/storage#514',
    [origin, target],
    { relay, storage },
    'relay',
  );
  check(destination?.id, 'storage');
  check(destination?.selectedKey, 'team/storage#514');
  check(
    destination?.expanded,
    [500, 512, 514].map((n) => `team/storage#${n}`),
  );
  check(destination?.scrollTop, 0);
  const opened = activateTab(workspace, destination, false);
  check(opened.activeTabId, 'storage');
  check(opened.tabs.length, 2);
  step = 'Back restores position';
  const history = visit({ back: [], forward: [] }, origin, destination);
  const back = travel(history, destination, 'back').tab;
  check(back, expectedOrigin);
  const restored = activateTab(opened, back, true);
  check(restored.activeTabId, 'relay');
  const query = queries[restored.activeTabId];
  check(query, 'team/relay');
  const tab = restored.tabs.find((t) => t.id === restored.activeTabId);
  check(
    [tab.selectedKey, tab.expanded, tab.scrollTop],
    [
      expectedOrigin.selectedKey,
      expectedOrigin.expanded,
      expectedOrigin.scrollTop,
    ],
  );
  check(
    flattenVisible(
      filterTree(tree, query, {}, tab.hideDone),
      new Set(tab.expanded),
    ).some((node) => node.issue.key === tab.selectedKey),
    true,
  );
  step = 'missing target refusal';
  check(
    relationshipDestination(
      'offline',
      'team/storage#999',
      [origin, target],
      { relay, storage },
      'relay',
    ),
    null,
  );
  step = 'failed read refusal';
  const refusal = await provider.tree('team/relay#999').then(
    () => 'unexpected success',
    (error) => error.message,
  );
  check(refusal, 'Offline read refused: /repos/team/relay/issues/999');
} catch (error) {
  console.error(
    JSON.stringify(
      {
        app: 'Electron',
        step,
        expected:
          'expected' in error ? error.expected : 'successful offline read',
        actual: 'actual' in error ? error.actual : error.message,
      },
      (_, value) => (value === undefined ? 'missing' : value),
    ),
  );
  process.exitCode = 1;
}
