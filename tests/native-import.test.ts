import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { before, test } from 'node:test';
import { DEFAULT_VIEW } from '../src/renderer/table-view';
import { defaultShortcuts } from '../src/renderer/tree';
import { readForNative, type NativeImport } from '../src/shared/native-import';
import type { Connection, Workspace } from '../src/shared/types';
import { createBackup } from '../src/shared/workspace-backup';
import {
  connections,
  empty,
  githubWorkspace,
  hostileWorkspace,
  jiraWorkspace,
  tab,
} from './fixtures/native-import';

let accounts: Awaited<ReturnType<typeof connections>>;
let jira: Connection, github: Connection, browser: Connection;
before(async () => {
  accounts = await connections();
  ({ jira, github, browser } = accounts);
});

function read(value: unknown): NativeImport {
  const answer = readForNative(JSON.stringify(value));
  assert.ok(answer.ok, JSON.stringify(answer));
  return answer.data;
}
const refused = (value: unknown) =>
  readForNative(typeof value === 'string' ? value : JSON.stringify(value));

for (const [name, workspace] of [
  ['jira', jiraWorkspace],
  ['github', githubWorkspace],
  ['hostile', hostileWorkspace],
] as const)
  test(`the native app reads this ${name} workspace from its own copy`, () => {
    const file = join(__dirname, `../native/fixtures/electron-${name}.json`);
    const data = read(workspace(accounts));
    // The native tests start from this file. Set the variable to write it again after a change.
    if (process.env.UPDATE_NATIVE_FIXTURES)
      writeFileSync(file, `${JSON.stringify(data)}\n`);
    assert.deepEqual(data, JSON.parse(readFileSync(file, 'utf8')));
  });

test('a tab shows what Electron shows for its root', () => {
  const own = { ...DEFAULT_VIEW, hideDone: false, filters: { status: '3' } };
  const usual = { ...DEFAULT_VIEW, filters: { assignee: 'me' as const } };
  const data = read({
    ...empty,
    // What the tab says itself is out of date.
    tabs: [
      tab(jira, 'A-1', { filters: { priority: '1' } }),
      tab(jira, 'A-2', { hideDone: false }),
      tab(github, 'o/r#1'),
    ],
    rootViews: { [JSON.stringify([jira.id, 'A-1'])]: own },
    viewDefaults: { [jira.id]: usual },
  } satisfies Workspace);
  const [first, second, third] = data.tabs.map((item) => item.arrangement);
  assert.deepEqual(first.filters, { status: [{ id: { id: '3' } }] });
  assert.equal(first.hide_done, false);
  assert.deepEqual(second.filters, { assignee: ['me'] });
  assert.equal(second.hide_done, true);
  assert.deepEqual(third.filters, {});
  assert.deepEqual(data.defaults, [jira.id]);
});

test('a closed tab keeps the view it reopens with', () => {
  const workspace: Workspace = {
    ...empty,
    closedTabs: [
      tab(jira, 'A-1', {
        view: { ...DEFAULT_VIEW, sort: { column: 'issue', direction: 'desc' } },
      }),
      tab(jira, 'A-2', { hideDone: false, filters: { assignee: 'me' } }),
    ],
    rootViews: {},
    viewDefaults: {
      [jira.id]: {
        ...DEFAULT_VIEW,
        sort: { column: 'status', direction: 'asc' },
      },
    },
  };
  const [first, second] = read(workspace).closed;
  assert.deepEqual(first.arrangement.sort, { by: 'title', descending: true });
  assert.deepEqual(second.arrangement, {
    filters: { assignee: ['me'] },
    hide_done: false,
    sort: { by: 'status', descending: false },
  });
});

test('a place counts rows of the height the person chose', () => {
  const at = (spacing: 'compact' | 'comfortable', scrollTop: number) =>
    read({
      ...empty,
      reading: { textSize: 'small', spacing },
      tabs: [tab(jira, 'A-1', { scrollTop })],
    }).tabs[0].place!.rows;
  assert.equal(at('compact', 90), 3);
  assert.equal(at('comfortable', 90), 2.25);
  assert.equal(at('comfortable', -20), 0);
});

test('a focused root is not a focus', () => {
  const data = read({
    ...empty,
    tabs: [
      tab(jira, 'A-1', { focusKey: 'A-1' }),
      tab(jira, 'A-2', { focusKey: 'A-3', selectedKey: 'A-4' }),
    ],
  });
  assert.equal(data.tabs[0].focus, undefined);
  assert.deepEqual([data.tabs[1].focus, data.tabs[1].selected], ['A-3', 'A-4']);
});

test('what Electron does not check itself never stops an import', () => {
  const data = read(hostileWorkspace(accounts));
  const text = JSON.stringify(data);
  assert.ok(data.tabs.every((item) => item.selected !== null));
  for (const item of [...data.tabs, ...data.closed]) {
    assert.ok(['string', 'undefined'].includes(typeof item.selected), text);
    assert.ok(['string', 'undefined'].includes(typeof item.focus), text);
    assert.ok(Number.isFinite(Math.fround(item.place!.rows)), text);
  }
  // Half of a character can't be written as UTF-8.
  assert.doesNotMatch(text, /\\ud[89a-f]/);
});

test('only what the person changed is left behind', () => {
  const plain = read(empty);
  assert.deepEqual(
    [
      plain.layout,
      plain.shortcuts,
      plain.inbox,
      plain.template,
      plain.transitions,
      plain.titles,
      plain.defaults,
      plain.arranged,
      plain.unreadable,
    ],
    [
      false,
      false,
      false,
      false,
      false,
      false,
      [],
      [],
      { views: false, layouts: 0 },
    ],
  );
  assert.equal(
    read({ ...empty, shortcuts: defaultShortcuts('Linux') }).shortcuts,
    false,
  );
  const view = (key: string, change: object) => ({
    ...empty,
    rootViews: {
      [JSON.stringify([jira.id, key])]: { ...DEFAULT_VIEW, ...change },
    },
  });
  assert.equal(read(view('A-1', { columns: ['issue'] })).layout, true);
  assert.equal(
    read(
      view('A-1', {
        widths: { ...DEFAULT_VIEW.widths, status: 200 },
      }),
    ).layout,
    true,
  );
  assert.equal(read({ ...empty, previewWidth: 500 }).layout, true);
  assert.equal(read({ ...empty, sidebarCollapsed: true }).layout, true);
  assert.equal(
    read(view('A-1', { assumeMatchingStatusTransitions: false })).transitions,
    true,
  );
  assert.deepEqual(read(view('A-1', { columns: ['issue'] })).arranged, []);
  assert.deepEqual(read(view('A-1', { hideDone: false })).arranged, [
    { connection: jira.id, root: 'A-1' },
  ]);
  assert.deepEqual(
    read({ ...view('A-1', { hideDone: false }), tabs: [tab(jira, 'A-1')] })
      .arranged,
    [],
  );
  assert.equal(read({ ...empty, copyTemplate: '{{key}}' }).template, true);
  assert.equal(
    read({ ...empty, seenRoots: { a: { touchedAt: 1, issues: {} } } }).inbox,
    true,
  );
});

test('a workspace from an early version is read the way Electron does', () => {
  const data = read({
    tabs: [tab(jira, 'A-1', { hideDone: false, summary: undefined })],
    activeTabId: 'gone',
    theme: 'light',
    sidebarCollapsed: false,
    shortcuts: {},
  });
  assert.equal(data.active, null);
  assert.equal(data.tabs[0].arrangement.hide_done, false);
  assert.deepEqual(data.look, {
    theme: 'light',
    palette: 'default',
    textSize: 'medium',
    spacing: 'compact',
  });
});

test('views that Electron cannot read are counted', () => {
  const data = read({
    ...empty,
    tabs: [tab(jira, 'A-1')],
    savedViews: [{ name: 'broken' }],
    rootViews: {
      [JSON.stringify([jira.id, 'A-1'])]: { ...DEFAULT_VIEW, columns: [] },
    },
    viewDefaults: 7,
  });
  assert.deepEqual(data.unreadable, { views: true, layouts: 2 });
  assert.deepEqual(data.views, []);
  assert.equal(data.tabs.length, 1);
});

test('a backup names its accounts and has no places', () => {
  const workspace = jiraWorkspace(accounts);
  workspace.tabs.pop();
  workspace.pinnedRoots = workspace.pinnedRoots!.filter(
    ({ connectionId }) => connectionId !== 'demo',
  );
  const data = read(createBackup(workspace, [jira, browser]));
  assert.equal(data.backup, true);
  assert.deepEqual(
    data.connections,
    [jira, browser].map(({ id, name, url }) => ({ id, name, url })),
  );
  assert.ok(data.tabs.length > 20);
  assert.ok([...data.tabs, ...data.closed].every((item) => !item.place));
});

test('a file that cannot be used says which kind it is', () => {
  const backup = createBackup({ ...empty, tabs: [tab(jira, 'A-1')] }, [jira]);
  assert.deepEqual(refused({ ...backup, version: 2, later: true }), {
    ok: false,
    error: 'newer',
  });
  for (const damaged of [
    '',
    '{"tabs":[',
    '[]',
    'null',
    '{}',
    { ...empty, theme: 'neon' },
    { ...empty, tabs: [{ ...tab(jira, 'A-1'), rootKey: 'nonsense' }] },
    { ...backup, format: 'something-else', version: 2 },
    { ...backup, connections: [] },
    { ...backup, version: 0 },
  ])
    assert.deepEqual(refused(damaged), { ok: false, error: 'damaged' });
});

test('a file is read up to the size Electron saves', () => {
  const sized = (length: number, start: object) => {
    const text = JSON.stringify(start);
    return text + ' '.repeat(length - text.length);
  };
  assert.equal(refused(sized(4_000_000, empty)).ok, true);
  assert.deepEqual(refused(sized(4_000_001, empty)), {
    ok: false,
    error: 'large',
  });
  // Electron counts the characters of a workspace, and the bytes of a backup.
  const summary = 'é'.repeat(10_000);
  const tabs = Array.from({ length: 100 }, (_, n) =>
    tab(jira, `A-${n + 1}`, { summary }),
  );
  const wide = {
    ...empty,
    tabs,
    recentRoots: Array.from({ length: 150 }, (_, n) => ({
      connectionId: jira.id,
      rootKey: `B-${n + 1}`,
      summary,
    })),
  } satisfies Workspace;
  assert.equal(read(wide).recent.length, 150);
  assert.deepEqual(
    refused({
      format: 'canopy-workspace',
      version: 1,
      createdAt: new Date(0).toISOString(),
      connections: [jira],
      workspace: wide,
    }),
    { ok: false, error: 'large' },
  );
});
