import { Auth } from '../../src/main/auth';
import type { Storage } from '../../src/main/storage';
import { starterViews } from '../../src/renderer/saved-views';
import {
  DEFAULT_VIEW,
  defaultRootView,
  setRootView,
  viewKey,
} from '../../src/renderer/table-view';
import { defaultShortcuts } from '../../src/renderer/tree';
import {
  activateTab,
  closeTabs,
  togglePinned,
} from '../../src/renderer/workspace';
import type {
  Connection,
  RootView,
  SavedIssueView,
  TabState,
  Workspace,
} from '../../src/shared/types';

/** Synthetic accounts, with the IDs that signing in gives them. */
export async function connections(): Promise<
  Record<'jira' | 'github' | 'browser', Connection>
> {
  const auth = new Auth(
    { assertSecure() {}, async writeSecrets() {} } as unknown as Storage,
    async () => {},
  );
  const original = globalThis.fetch;
  globalThis.fetch = async (url) =>
    String(url).endsWith('/user')
      ? Response.json({ id: 42, login: 'Mira-Sample' })
      : Response.json({ accountId: '557058:sample', displayName: 'Mira' });
  try {
    await auth.connect({
      siteUrl: 'https://Harbor-Sample.atlassian.net',
      email: 'mira@example.invalid',
      token: 'synthetic-token',
      scoped: false,
    });
    await auth.connectGithub({
      token: 'synthetic-token',
      repositories: ['Harbor/Lantern', 'harbor/meadow'],
    });
  } finally {
    globalThis.fetch = original;
  }
  const [jira, github] = auth.connections();
  return {
    jira,
    github,
    browser: {
      id: '1f0c5b5e-0000-4000-8000-000000000001:2a0c5b5e-0000-4000-8000-000000000002',
      name: 'Cove',
      url: 'https://cove-sample.atlassian.net',
      provider: 'jira',
    },
  };
}

export const empty: Workspace = {
  tabs: [],
  activeTabId: null,
  shortcuts: defaultShortcuts('Mac'),
  theme: 'system',
  palette: 'default',
  sidebarCollapsed: false,
  sidebarWidth: 220,
  previewWidth: 420,
  reading: { textSize: 'medium', spacing: 'comfortable' },
};

export function tab(
  connection: Connection,
  rootKey: string,
  rest: Partial<TabState> = {},
): TabState {
  return {
    id: `${connection.id}/${rootKey}/${rest.id ?? ''}`,
    connectionId: connection.id,
    rootKey,
    summary: `Synthetic ${rootKey}`,
    expanded: [rootKey],
    hideDone: true,
    scrollTop: 0,
    ...rest,
  };
}

const saved = (
  name: string,
  roots: [Connection, string][],
  rest: Partial<SavedIssueView> = {},
): SavedIssueView => ({
  id: `view-${name}`.slice(0, 100),
  name,
  roots: roots.map(([connection, rootKey]) => ({
    connectionId: connection.id,
    rootKey,
  })),
  connectionIds: [],
  filters: { assignee: 'any', statuses: [], priority: '', hideDone: false },
  sort: { column: 'key', direction: 'asc' },
  ...rest,
});

/** Opens, arranges and closes roots with the functions behind Electron's buttons. */
function lived(
  key: (n: number) => string,
  mine: Connection,
  other: Connection,
  arrangements: Partial<RootView>[],
): Workspace {
  let workspace: Workspace = {
    ...empty,
    theme: 'dark',
    palette: 'forest',
    reading: { textSize: 'large', spacing: 'compact' },
  };
  for (let n = 1; n <= 60; n++) {
    const connection = n % 7 === 0 ? other : mine;
    const root = connection === mine ? key(n * 100) : `COVE-${n}`;
    const child = (at: number) =>
      connection === mine ? key(n * 100 + at) : `COVE-${n * 1000 + at}`;
    workspace = activateTab(
      workspace,
      tab(connection, root, {
        expanded:
          n % 5 === 0
            ? []
            : [
                root,
                ...Array.from({ length: n % 9 }, (_, at) => child(at + 1)),
              ],
        ...(n % 3 === 0 ? { selectedKey: child(2) } : {}),
        ...(n % 11 === 0 ? { focusKey: child(1) } : {}),
        ...(n % 13 === 0 ? { linkedExpanded: [child(3)] } : {}),
        scrollTop: (n % 4) * 75,
      }),
    );
    const patch = arrangements[n % (arrangements.length + 2)];
    if (patch)
      workspace = setRootView(workspace, workspace.tabs.at(-1)!, patch);
    if (n % 10 === 0)
      workspace = togglePinned(workspace, workspace.tabs.at(-1)!);
  }
  workspace = defaultRootView(workspace, workspace.tabs[0]);
  workspace = closeTabs(
    workspace,
    workspace.tabs.filter((_, at) => at % 2).map(({ id }) => id),
  );
  const [open] = workspace.tabs;
  return {
    ...workspace,
    activeTabId: workspace.tabs[4].id,
    pinnedRoots: [
      ...workspace.pinnedRoots!,
      { connectionId: mine.id, rootKey: open.rootKey },
      { connectionId: 'demo', rootKey: 'CAN-100' },
    ],
    savedViews: [
      ...starterViews().map((view) => ({
        ...view,
        connectionIds: [mine.id, other.id],
      })),
      saved('Blocked here', [[mine, key(100)]], {
        filters: {
          assignee: 'me',
          statuses: ['Blocked', 'In Review'],
          priority: 'High',
          hideDone: true,
        },
        sort: { column: 'summary', direction: 'desc' },
      }),
      saved('Unowned', [[mine, key(200)]], {
        filters: {
          assignee: 'unassigned',
          statuses: [],
          priority: '',
          hideDone: false,
        },
        sort: { column: 'priority', direction: 'asc' },
      }),
      saved('Two roots', [
        [mine, key(100)],
        [mine, key(300)],
      ]),
      saved('Two accounts', [
        [mine, key(100)],
        [other, 'COVE-7'],
      ]),
      saved('Cove only', [[other, 'COVE-14']]),
      { ...saved('Unowned', [[mine, key(300)]]), id: 'view-unowned-again' },
      saved('Grüße aus Zürich '.repeat(6).slice(0, 100), [[mine, key(100)]]),
    ],
    shortcuts: { ...workspace.shortcuts, refresh: 'Meta+Shift+R' },
    copyTemplate: '{{key}} {{summary}}',
    sidebarWidth: 300,
    triage: {
      version: 1,
      items: [
        {
          connectionId: mine.id,
          issueKey: key(101),
          touchedAt: 1,
          pinned: true,
        },
      ],
      reviewStatuses: {},
      history: [],
    },
    seenRoots: {
      [`${mine.id}:${key(100)}`]: {
        touchedAt: 1,
        issues: { [key(101)]: { seenAt: 1, fields: { status: '3' } } },
      },
    },
  };
}

export function jiraWorkspace({
  jira,
  browser,
}: Record<'jira' | 'browser', Connection>): Workspace {
  const workspace = lived((n) => `HARBOR-${n}`, jira, browser, [
    { hideDone: false, filters: { assignee: 'me' } },
    {
      filters: { status: '10001', priority: '__none__' },
      sort: { column: 'priority', direction: 'desc' },
    },
    {
      filters: { assignee: 'unassigned', priority: '2' },
      sort: { column: 'rank', direction: 'desc' },
    },
    { sort: { column: 'issue', direction: 'asc' }, columns: ['issue'] },
  ]);
  return {
    ...workspace,
    tabs: [
      ...workspace.tabs,
      // From before roots were matched whatever their case.
      tab(jira, workspace.tabs[0].rootKey.toLowerCase(), { id: 'old' }),
    ],
  };
}

export function githubWorkspace({
  github,
  browser,
}: Record<'github' | 'browser', Connection>): Workspace {
  const workspace = lived(
    (n) => `harbor/${n % 300 ? 'lantern' : 'meadow'}#${n}`,
    github,
    browser,
    [
      { hideDone: false, filters: { status: 'open' } },
      {
        filters: { assignee: 'me' },
        sort: { column: 'status', direction: 'desc' },
      },
      { sort: { column: 'assignee', direction: 'asc' } },
    ],
  );
  return {
    ...workspace,
    tabs: [
      ...workspace.tabs,
      tab(github, 'harbor/lantern'),
      tab(github, 'harbor/quarry#8'),
    ],
    rootViews: {
      ...workspace.rootViews,
      [viewKey(tab(github, 'harbor/quarry#9'))]: {
        ...DEFAULT_VIEW,
        hideDone: false,
      },
    },
  };
}

/** What Electron loads from an odd or hand-edited file, although no button writes it. */
export function hostileWorkspace({ jira }: { jira: Connection }): Workspace {
  const odd = (n: number, rest: object = {}) =>
    ({ ...tab(jira, `ODD-${n}`), ...rest }) as TabState;
  const half = '\ud83d';
  return {
    ...empty,
    theme: 'dark',
    tabs: [
      odd(1, { scrollTop: 1e300, expanded: ['', half, '__proto__'] }),
      odd(2, { scrollTop: -1e300, selectedKey: 7 }),
      odd(3, { selectedKey: { key: 'ODD-4' }, summary: 7 }),
      odd(4, { selectedKey: ['ODD-4'], focusKey: ['ODD-5'] }),
      odd(5, { selectedKey: null, linkedExpanded: [''] }),
      odd(6, { selectedKey: ' ', filters: { status: half } }),
      odd(7, { connectionId: '__proto__' }),
      odd(8, { connectionId: half }),
    ],
    closedTabs: [
      odd(9, { filters: { status: half, priority: '\u0001' } }),
      odd(10, { selectedKey: 0, focusKey: ['ODD-11'], scrollTop: 1e300 }),
    ],
    pinnedRoots: [{ connectionId: jira.id, rootKey: 'odd-1', summary: half }],
    recentRoots: [{ connectionId: jira.id, rootKey: 'ODD-12' }],
    savedViews: [
      '\u0001',
      '\u007f\u0000',
      half,
      '\u0001',
      '\u0085',
      '\u200b',
      `ab\u0007c${'\u{1f600}'.repeat(48)}`,
    ].map((name, n) => ({
      ...saved(name, [[jira, `ODD-${20 + n}`]], {
        filters: {
          assignee: 'any',
          statuses: ['', half, '\u0000'],
          priority: half,
          hideDone: false,
        },
      }),
      id: `odd-${n}`,
    })),
  };
}
