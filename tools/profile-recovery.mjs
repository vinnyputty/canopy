import assert from 'node:assert/strict';
import {
  copyFileSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
  mkdirSync,
  existsSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createRequire } from 'node:module';
import 'tsx/cjs';
const require = createRequire(import.meta.url);

const {
  createBackup,
  parseBackup,
  planImport,
} = require('../src/shared/workspace-backup.ts');
const {
  backupWorkspace,
  backupConnections,
} = require('../tests/fixtures/workspace-backup.ts');

const dir = mkdtempSync(join(tmpdir(), 'canopy-recovery-'));
const source = join(dir, 'electron.json');
const copy = join(dir, 'copy.json');
const workspace = join(dir, 'native.json');
const position = join(dir, 'position.json');
const backup = join(dir, 'before.json');
const staged = join(dir, 'pending.json');
const read = (file) => readFileSync(file, 'utf8');
const write = (file, contents) =>
  writeFileSync(file, contents, { mode: 0o600, flag: 'wx' });
const mapping = {
  'sample-jira': 'native-jira',
  'sample-github': 'native-github',
};
const destinations = backupConnections.map((c) => ({
  ...c,
  id: mapping[c.id],
}));
const empty = {
  tabs: [],
  activeTabId: null,
  theme: 'light',
  sidebarCollapsed: false,
  shortcuts: {},
};
const stamp = '2026-10-02T00:00:00.000Z';

function preview(contents) {
  const portable = parseBackup(contents);
  const plan = planImport(portable, empty, destinations, mapping, 'replace');
  return JSON.stringify(createBackup(plan.workspace, destinations, stamp));
}

function recoverPosition(contents, tabs) {
  const state = JSON.parse(contents);
  assert.deepEqual(Object.keys(state).sort(), ['tabs', 'version']);
  assert.equal(state.version, 1);
  assert.equal(state.tabs.length, tabs.length);
  return tabs.map((tab) => {
    const saved = state.tabs.find((t) => t.id === tab.id);
    const {
      id,
      connectionId,
      rootKey,
      expanded,
      scrollTop,
      selectedKey,
      ...extra
    } = saved;
    assert.deepEqual(extra, {});
    assert.equal(connectionId, tab.connectionId);
    assert.equal(rootKey, tab.rootKey);
    assert(
      Array.isArray(expanded) &&
        expanded.every((key) => typeof key === 'string'),
    );
    assert(Number.isFinite(scrollTop) && scrollTop >= 0);
    assert(selectedKey === undefined || typeof selectedKey === 'string');
    return { ...tab, expanded, scrollTop, selectedKey };
  });
}

function apply(contents, replace = renameSync) {
  const reviewed = preview(contents);
  assert.equal(
    read(workspace),
    read(backup),
    'Native workspace changed after preview',
  );
  write(staged, reviewed);
  try {
    replace(staged, workspace);
  } finally {
    rmSync(staged, { force: true });
  }
}

function rollback(reviewed, replace = renameSync) {
  const original = read(backup);
  parseBackup(original);
  const current = read(workspace);
  if (current === original) return;
  assert.equal(current, reviewed, 'Refusing to erase later edits');
  write(staged, original);
  try {
    replace(staged, workspace);
  } finally {
    rmSync(staged, { force: true });
  }
}

let step = 'copy synthetic workspace';
try {
  const local = structuredClone(backupWorkspace);
  local.credentials = { marker: 'PRIVATE CREDENTIAL' };
  local.issueSnapshots = { marker: 'PRIVATE CACHE' };
  local.tabs[0].selectedKey = 'SAMPLE-2';
  const original = JSON.stringify(local);
  write(source, original);
  copyFileSync(source, copy);
  const incoming = JSON.parse(read(copy));
  const portable = JSON.stringify(
    createBackup(incoming, backupConnections, stamp),
  );
  const prior = JSON.stringify(createBackup(empty, [], stamp));
  write(workspace, prior);
  copyFileSync(workspace, backup);
  const snapshot = {
    version: 1,
    tabs: incoming.tabs.map(
      ({ id, connectionId, rootKey, selectedKey, expanded, scrollTop }) => ({
        id,
        connectionId,
        rootKey,
        selectedKey,
        expanded,
        scrollTop,
      }),
    ),
  };
  write(position, JSON.stringify(snapshot));
  step = 'preview transfer';
  const reviewed = preview(portable);
  for (const data of [portable, reviewed]) {
    assert.doesNotMatch(
      data,
      /selectedKey|PRIVATE|seenRoots|credentials|issueSnapshots/,
    );
    for (const tab of parseBackup(data).workspace.tabs) {
      assert.deepEqual(tab.expanded, []);
      assert.equal(tab.scrollTop, 0);
    }
  }
  console.log(
    'Recovery preview: transfer two roots, tabs, settings and saved views. Keep selection, folds and scroll local. Skip credentials and issue caches.',
  );
  step = 'reject damaged and unknown backups';
  for (const bad of [
    '{',
    { ...JSON.parse(portable), version: 2 },
    { ...JSON.parse(portable), unknown: true },
    {
      ...JSON.parse(portable),
      workspace: { ...JSON.parse(portable).workspace, credentials: {} },
    },
  ]) {
    assert.throws(() =>
      apply(typeof bad === 'string' ? bad : JSON.stringify(bad)),
    );
    assert.equal(read(workspace), prior);
    assert(!existsSync(staged));
  }
  step = 'recover legacy settings';
  const legacy = JSON.parse(portable);
  legacy.workspace.tabs[0].view =
    legacy.workspace.rootViews['["sample-jira","SAMPLE-1"]'];
  legacy.workspace.tabs[0].view.widths.issue = 777;
  delete legacy.workspace.rootViews;
  delete legacy.workspace.reading;
  const migrated = parseBackup(preview(JSON.stringify(legacy))).workspace;
  assert.deepEqual(migrated.reading, {
    textSize: 'medium',
    spacing: 'compact',
  });
  assert.equal(
    migrated.rootViews['["native-jira","SAMPLE-1"]'].widths.issue,
    777,
  );
  step = 'reject stale preview';
  writeFileSync(workspace, reviewed);
  assert.throws(() => apply(portable), /changed after preview/);
  assert.equal(read(workspace), reviewed);
  copyFileSync(backup, workspace);
  step = 'failed staging and interrupted import';
  mkdirSync(staged);
  assert.throws(() => apply(portable), { code: 'EEXIST' });
  rmSync(staged, { recursive: true });
  write(staged, reviewed.slice(0, 50));
  assert.throws(() => apply(portable), { code: 'EEXIST' });
  assert.equal(read(workspace), prior);
  rmSync(staged);
  step = 'failed replacement';
  assert.throws(() => apply(portable, (file) => renameSync(file, dir)), {
    code: /^(EISDIR|ENOTEMPTY)$/,
  });
  assert(!existsSync(staged));
  assert.equal(read(workspace), prior);
  assert.equal(read(backup), prior);
  step = 'apply and round trip';
  apply(portable);
  assert.equal(read(workspace), reviewed);
  const imported = parseBackup(read(workspace));
  assert.equal(
    imported.workspace.savedViews[0].roots[0].connectionId,
    'native-jira',
  );
  assert.equal(imported.workspace.tabs[1].connectionId, 'native-github');
  const reverse = Object.fromEntries(
    Object.entries(mapping).map(([a, b]) => [b, a]),
  );
  const restored = planImport(
    imported,
    empty,
    backupConnections,
    reverse,
    'replace',
  ).workspace;
  assert.deepEqual(
    createBackup(restored, backupConnections, stamp),
    createBackup(
      planImport(
        parseBackup(portable),
        empty,
        backupConnections,
        Object.fromEntries(backupConnections.map((c) => [c.id, c.id])),
        'replace',
      ).workspace,
      backupConnections,
      stamp,
    ),
  );
  step = 'recover local position';
  for (const invalid of [
    { version: 2 },
    { unknown: true },
    { tabs: [] },
    { tabs: [...snapshot.tabs, snapshot.tabs[0]] },
  ]) {
    assert.throws(() =>
      recoverPosition(
        JSON.stringify({ ...snapshot, ...invalid }),
        restored.tabs,
      ),
    );
  }
  for (const invalid of [
    { unknown: true },
    { rootKey: 'WRONG-1' },
    { connectionId: 'other' },
    { scrollTop: -1 },
    { expanded: [1] },
    { selectedKey: 42 },
  ]) {
    const damaged = structuredClone(snapshot);
    Object.assign(damaged.tabs[0], invalid);
    assert.throws(() =>
      recoverPosition(JSON.stringify(damaged), restored.tabs),
    );
  }
  restored.tabs = recoverPosition(read(position), restored.tabs);
  assert.deepEqual(
    restored.tabs.map(({ id }) => id),
    local.tabs.map(({ id }) => id),
  );
  assert.equal(restored.activeTabId, local.activeTabId);
  assert.equal(restored.tabs[0].selectedKey, 'SAMPLE-2');
  assert.deepEqual(restored.tabs[0].expanded, local.tabs[0].expanded);
  assert.equal(restored.tabs[0].scrollTop, 100);
  step = 'rollback';
  writeFileSync(backup, '{');
  assert.throws(() => rollback(reviewed));
  assert.equal(read(workspace), reviewed);
  writeFileSync(backup, prior);
  assert.throws(() => rollback('stale'), /later edits/);
  assert.equal(read(workspace), reviewed);
  assert.throws(
    () =>
      rollback(reviewed, () => {
        throw new Error('Replacement failed');
      }),
    /Replacement failed/,
  );
  assert(!existsSync(staged));
  assert.equal(read(workspace), reviewed);
  assert.equal(read(backup), prior);
  rollback(reviewed);
  assert.equal(read(workspace), prior);
  rollback(reviewed);
  assert.equal(read(workspace), prior);
  assert.equal(read(source), original);
  assert.equal(read(copy), original);
} catch (error) {
  throw new Error('Profile recovery failed during ' + step, { cause: error });
} finally {
  rmSync(dir, { recursive: true, force: true });
}
assert(!existsSync(dir));
console.log('Profile recovery passed');
