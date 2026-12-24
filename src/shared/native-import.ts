import {
  DEFAULT_VIEW,
  migrateViews,
  readingStyle,
  rootView,
  viewKey,
} from '../renderer/table-view';
import { DEFAULT_SHORTCUTS, defaultShortcuts } from '../renderer/tree';
import { DEFAULT_COPY_TEMPLATE } from './copy-template';
import type {
  Connection,
  RootReference,
  RootView,
  SavedIssueView,
  TableSort,
  TabState,
  TreeFilters,
  Workspace,
} from './types';
import { recoverWorkspaceViews, validSavedViews } from './views';
import { BACKUP_LIMIT, parseBackup } from './workspace-backup';
import { validateWorkspace } from './workspace-validation';

type Choice = 'me' | 'missing' | { name: string } | { id: { id: string } };
/** How native Canopy stores filters, Hide done and sort. */
export type NativeArrangement = {
  filters: { assignee?: Choice[]; status?: Choice[]; priority?: Choice[] };
  hide_done: boolean;
  sort: {
    by: 'provider' | 'key' | 'title' | 'priority' | 'assignee' | 'status';
    descending: boolean;
  };
};
export type NativeRoot = { connection: string; root: string };
export type NativeTab = NativeRoot & {
  arrangement: NativeArrangement;
  /** Absent if the file doesn't say where the person was in the tree. */
  place?: { expanded: string[]; rows: number };
  selected?: string;
  focus?: string;
  links: boolean;
};
export type NativeView = {
  name: string;
  roots: NativeRoot[];
  connections: string[];
  arrangement: NativeArrangement;
};
export type NativeImport = {
  backup: boolean;
  connections: { id: string; name: string; url: string }[];
  tabs: NativeTab[];
  active: number | null;
  closed: NativeTab[];
  pinned: NativeRoot[];
  recent: NativeRoot[];
  views: NativeView[];
  look: { theme: string; palette: string; textSize: string; spacing: string };
  /** Accounts with a default view. */
  defaults: string[];
  /** Roots with a view of their own and no tab to keep it in. */
  arranged: NativeRoot[];
  layout: boolean;
  shortcuts: boolean;
  inbox: boolean;
  template: boolean;
  transitions: boolean;
  titles: boolean;
  /** Parts that Electron can't read either. */
  unreadable: { views: boolean; layouts: number };
};
export type NativeImportAnswer =
  | { ok: true; data: NativeImport }
  | { ok: false; error: 'damaged' | 'newer' | 'large' };

const WORKSPACE_LIMIT = 4_000_000;
const TAB_SORT: Record<TableSort['column'], NativeArrangement['sort']['by']> = {
  rank: 'provider',
  issue: 'title',
  priority: 'priority',
  assignee: 'assignee',
  status: 'status',
};
const VIEW_SORT: Record<
  SavedIssueView['sort']['column'],
  NativeArrangement['sort']['by']
> = {
  key: 'key',
  summary: 'title',
  status: 'status',
  priority: 'priority',
  assignee: 'assignee',
};
/** Stops compiling when Electron saves something this file doesn't handle. */
function handled(_: Record<string, never>) {}

/** The furthest place that is worth keeping. A larger number may not fit in the native one. */
const LAST_ROW = 1e6;
/** Electron reads `selectedKey` and `focusKey` as they are, even if they aren't text. */
const key = (value: unknown) =>
  typeof value === 'string' && value.trim() ? value : undefined;
/** The same with whole characters. Rust can't read half of one, and Electron saves them. */
const legible = <T>(value: T): T =>
  JSON.parse(
    JSON.stringify(value, (_, part) =>
      typeof part === 'string'
        ? part.replace(/\p{Surrogate}/gu, '\ufffd')
        : (part as unknown),
    ),
  );

const same = (a: unknown, b: unknown) =>
  JSON.stringify(a) === JSON.stringify(b);
const record = (value: unknown): value is Record<string, unknown> =>
  Boolean(value) && typeof value === 'object' && !Array.isArray(value);
const reference = (root: RootReference): NativeRoot => ({
  connection: root.connectionId,
  root: root.rootKey,
});

function filters(value: TreeFilters): NativeArrangement['filters'] {
  const { assignee, status, priority, ...rest } = value;
  handled(rest);
  return {
    ...(assignee
      ? { assignee: [assignee === 'me' ? 'me' : ('missing' as const)] }
      : {}),
    ...(status ? { status: [{ id: { id: status } }] } : {}),
    ...(priority
      ? {
          priority: [
            priority === '__none__'
              ? ('missing' as const)
              : { id: { id: priority } },
          ],
        }
      : {}),
  };
}

function arrangement(
  view: Pick<RootView, 'filters' | 'hideDone' | 'sort'>,
): NativeArrangement {
  const by = TAB_SORT[view.sort.column];
  return {
    filters: filters(view.filters),
    hide_done: view.hideDone,
    // Electron ignores the direction of a sort by rank too.
    sort: {
      by,
      descending: by !== 'provider' && view.sort.direction === 'desc',
    },
  };
}

function tab(
  value: TabState,
  view: RootView,
  rowHeight: number,
  backup: boolean,
): NativeTab {
  const {
    id: _id,
    connectionId,
    rootKey,
    summary: _summary,
    view: _view,
    filters: _filters,
    hideDone: _hideDone,
    expanded,
    linkedExpanded,
    focusKey,
    selectedKey,
    scrollTop,
    ...rest
  } = value;
  handled(rest);
  const selected = key(selectedKey);
  const focus = key(focusKey);
  const rows = Math.min(LAST_ROW, Math.max(0, scrollTop / rowHeight));
  return {
    connection: connectionId,
    root: rootKey,
    arrangement: arrangement(view),
    ...(backup ? {} : { place: { expanded, rows } }),
    ...(selected ? { selected } : {}),
    ...(focus && focus !== rootKey ? { focus } : {}),
    links: Boolean(linkedExpanded?.length),
  };
}

function savedView(value: SavedIssueView): NativeView {
  const {
    id: _id,
    name,
    roots,
    connectionIds,
    filters: wanted,
    sort,
    ...rest
  } = value;
  handled(rest);
  const { assignee, statuses, priority, hideDone, ...others } = wanted;
  handled(others);
  return {
    name,
    roots: roots.map(reference),
    connections: connectionIds,
    arrangement: {
      filters: {
        ...(assignee === 'any'
          ? {}
          : { assignee: [assignee === 'me' ? 'me' : ('missing' as const)] }),
        ...(statuses.length
          ? { status: statuses.map((name) => ({ name })) }
          : {}),
        ...(priority ? { priority: [{ name: priority }] } : {}),
      },
      hide_done: hideDone,
      sort: {
        by: VIEW_SORT[sort.column],
        descending: sort.direction === 'desc',
      },
    },
  };
}

function customShortcuts(shortcuts: Record<string, string>) {
  return ['Mac', 'Linux'].every((platform) => {
    const usual = defaultShortcuts(platform);
    return Object.keys(DEFAULT_SHORTCUTS).some(
      (command) => (shortcuts[command] ?? usual[command]) !== usual[command],
    );
  });
}

function describe(
  saved: Workspace,
  connections: Pick<Connection, 'id' | 'name' | 'url'>[],
  backup: boolean,
  unreadable: NativeImport['unreadable'],
): NativeImport {
  const {
    tabs,
    activeTabId,
    closedTabs = [],
    pinnedRoots = [],
    recentRoots = [],
    savedViews = [],
    rootViews = {},
    viewDefaults = {},
    theme,
    palette = 'default',
    reading,
    shortcuts,
    copyTemplate,
    triage,
    seenRoots,
    sidebarCollapsed,
    sidebarWidth = 220,
    previewWidth = 420,
    activeSavedViewId: _active,
    ...rest
  } = migrateViews(saved);
  handled(rest);
  const workspace = { ...saved, rootViews, viewDefaults };
  const row = parseFloat(readingStyle(reading)['--row-height']);
  const views = [
    ...Object.values(rootViews),
    ...Object.values(viewDefaults),
    ...closedTabs.flatMap(({ view }) => view ?? []),
  ];
  const kept = new Set([...tabs, ...closedTabs].map(viewKey));
  const arranged = Object.entries(rootViews).flatMap(([key, view]) => {
    if (kept.has(key)) return [];
    try {
      const [connection, root] = JSON.parse(key);
      const usual = viewDefaults[connection] ?? DEFAULT_VIEW;
      return typeof connection === 'string' &&
        typeof root === 'string' &&
        !same(arrangement(view), arrangement(usual))
        ? [{ connection, root }]
        : [];
    } catch {
      return [];
    }
  });
  const active = tabs.findIndex(({ id }) => id === activeTabId);
  const { theme: _theme, ...look } = { theme, ...reading! };
  return legible({
    backup,
    connections: connections.map(({ id, name, url }) => ({ id, name, url })),
    tabs: tabs.map((item) => tab(item, item.view!, row, backup)),
    active: active < 0 ? null : active,
    closed: closedTabs.map((item) =>
      tab(
        item,
        // The view that Electron shows when it reopens the tab.
        item.view ?? {
          ...rootView(workspace, item),
          hideDone: item.hideDone,
          filters: item.filters ?? {},
        },
        row,
        backup,
      ),
    ),
    pinned: pinnedRoots.map(reference),
    recent: recentRoots.map(reference),
    views: savedViews.map(savedView),
    look: { theme, palette, ...look },
    defaults: Object.keys(viewDefaults),
    arranged,
    layout:
      sidebarCollapsed ||
      sidebarWidth !== 220 ||
      previewWidth !== 420 ||
      views.some(
        ({ columns, widths }) =>
          !same(columns, DEFAULT_VIEW.columns) ||
          Object.entries(DEFAULT_VIEW.widths).some(
            ([column, width]) =>
              widths[column as keyof typeof widths] !== width,
          ),
      ),
    shortcuts: customShortcuts(shortcuts),
    inbox: Boolean(
      triage?.items.length ||
      Object.keys(triage?.reviewStatuses ?? {}).length ||
      Object.keys(seenRoots ?? {}).length,
    ),
    template:
      copyTemplate !== undefined && copyTemplate !== DEFAULT_COPY_TEMPLATE,
    transitions: views.some((view) => !view.assumeMatchingStatusTransitions),
    titles: [...tabs, ...closedTabs, ...pinnedRoots, ...recentRoots].some(
      ({ summary }) => Boolean(summary),
    ),
    unreadable,
  });
}

/** Counts the views that Electron leaves out because it can't read them. */
function lost(saved: Record<string, unknown>, recovered: Workspace) {
  const missing = (name: 'rootViews' | 'viewDefaults') =>
    record(saved[name])
      ? Object.keys(saved[name]).length -
        Object.keys(recovered[name] ?? {}).length
      : Number(saved[name] !== undefined);
  return {
    views: saved.savedViews !== undefined && !validSavedViews(saved.savedViews),
    layouts: missing('rootViews') + missing('viewDefaults'),
  };
}

/** Reads an Electron `workspace.json`, or a backup that Electron exported, by Electron's own rules. */
export function readForNative(contents: string): NativeImportAnswer {
  if (contents.length > WORKSPACE_LIMIT) return { ok: false, error: 'large' };
  let saved: unknown;
  try {
    saved = JSON.parse(contents);
  } catch {
    return { ok: false, error: 'damaged' };
  }
  if (!record(saved)) return { ok: false, error: 'damaged' };
  try {
    if (Object.hasOwn(saved, 'format')) {
      if (
        saved.format === 'canopy-workspace' &&
        typeof saved.version === 'number' &&
        saved.version > 1
      )
        return { ok: false, error: 'newer' };
      if (new TextEncoder().encode(contents).length > BACKUP_LIMIT)
        return { ok: false, error: 'large' };
      const { workspace, connections } = parseBackup(contents);
      return {
        ok: true,
        data: describe(workspace, connections, true, {
          views: false,
          layouts: 0,
        }),
      };
    }
    const recovered = recoverWorkspaceViews({
      activeTabId: null,
      shortcuts: {},
      theme: 'system',
      sidebarCollapsed: false,
      ...saved,
    } as unknown as Workspace);
    return {
      ok: true,
      data: describe(
        validateWorkspace(recovered),
        [],
        false,
        lost(saved, recovered),
      ),
    };
  } catch {
    return { ok: false, error: 'damaged' };
  }
}
