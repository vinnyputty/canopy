import { GithubProvider } from '../../src/main/github';
import type { Issue, Workspace } from '../../src/shared/types';

export function reviewRequest(fixture: Record<string, any>) {
  return async (value: string, init?: RequestInit) => {
    if (init?.method && init.method !== 'GET')
      throw new Error('Offline review is read-only.');
    const url = new URL(value, 'https://api.github.com');
    if (url.origin !== 'https://api.github.com')
      throw new Error('Offline review refused an external host.');
    let data = fixture[url.pathname];
    if (data === undefined) {
      for (const entry of Object.values(fixture)) {
        if (!Array.isArray(entry)) continue;
        data = entry
          .flat()
          .find(
            (issue: any) =>
              issue.html_url?.replace('https://github.com/', '/repos/') ===
              url.pathname,
          );
        if (data !== undefined) break;
      }
    }
    if (Array.isArray(data) && Array.isArray(data[0])) {
      const page = Number(url.searchParams.get('page') ?? 1);
      const perPage = Number(url.searchParams.get('per_page') ?? 30);
      if (
        !Number.isSafeInteger(page) ||
        page < 1 ||
        !Number.isSafeInteger(perPage) ||
        perPage < 1 ||
        perPage > 100
      )
        throw new Error('Offline review refused invalid pagination.');
      data = data.flat().slice((page - 1) * perPage, page * perPage);
    }
    if (data !== undefined) return structuredClone(data);
    if (/\/(sub_issues|comments|blocked_by|blocking)$/.test(url.pathname))
      return [];
    if (url.pathname.endsWith('/parent')) return null;
    throw new Error(`Offline read refused: ${url.pathname}`);
  };
}

export function reviewFixture(data: Record<string, any>) {
  const connection = {
    id: 'offline',
    name: 'Offline review',
    provider: 'github' as const,
    url: 'https://github.com',
    repositories: ['team/relay', 'team/storage'],
  };
  const provider = new GithubProvider(connection, reviewRequest(data));
  const workspace: Workspace = {
    tabs: ['relay', 'storage'].map((repo, index) => ({
      id: repo,
      connectionId: 'offline',
      rootKey: `team/${repo}#${index ? 500 : 400}`,
      expanded: Object.values(data)
        .flat(2)
        .filter((issue: any) => issue?.html_url)
        .map((issue: any) =>
          issue.html_url
            .replace('https://github.com/', '')
            .replace('/issues/', '#'),
        ),
      hideDone: false,
      scrollTop: 0,
      ...(index ? {} : { selectedKey: 'team/relay#419' }),
    })),
    activeTabId: 'relay',
    shortcuts: {},
    theme: 'system',
    sidebarCollapsed: false,
    sidebarWidth: 180,
    previewWidth: 350,
  };
  return {
    workspace,
    windowSize: { width: 1000, height: 650 },
    connection,
    disconnect: async () => {
      throw new Error('Offline review connection is fixed.');
    },
    openIssue: (): never => {
      throw new Error('External navigation is disabled in offline review.');
    },
    provider: {
      tree: provider.tree.bind(provider),
      preview: provider.preview.bind(provider),
      relationships: provider.relationships.bind(provider),
      development: provider.development.bind(provider),
      search: provider.search.bind(provider),
      priorities: provider.priorities.bind(provider),
      transitions: provider.transitions.bind(provider),
      invalidateChoices: provider.invalidateChoices.bind(provider),
      cachedUsers: provider.cachedUsers.bind(provider),
      assignees: provider.assignees.bind(provider),
      validateAssignee: provider.validateAssignee.bind(provider),
      update: async (): Promise<never> => {
        throw new Error('Offline review is read-only.');
      },
      rank: async (): Promise<never> => {
        throw new Error('Offline review is read-only.');
      },
      priorityOrder: provider.priorityOrder.bind(provider),
    },
  };
}

export type LargeReviewData = {
  rootKey: string;
  issues: Issue[];
  refresh: { key: string; title: string };
};

export function largeReviewFixture(data: LargeReviewData) {
  const fixture = reviewFixture({});
  fixture.connection.repositories = ['sample/project-0'];
  fixture.workspace.tabs = [
    {
      id: 'large',
      connectionId: 'offline',
      rootKey: data.rootKey,
      expanded: data.issues.map((issue) => issue.key),
      selectedKey: data.rootKey,
      hideDone: false,
      scrollTop: 0,
    },
  ];
  fixture.workspace.activeTabId = 'large';
  let loaded = false;
  fixture.provider.tree = async (key: string) => {
    if (key !== data.rootKey) throw new Error('Offline read refused: ' + key);
    const issues = structuredClone(data.issues);
    if (loaded) {
      const target = issues.find((issue) => issue.key === data.refresh.key);
      if (!target) throw new Error('Missing refresh issue');
      target.summary = data.refresh.title;
    }
    loaded = true;
    return {
      rootKey: data.rootKey,
      issues,
      fetchedAt: Date.now(),
      warnings: [],
    };
  };
  return fixture;
}
