import { showDemoTour } from './demo-tour';
import {
  WorkspaceTransferReloadError,
  workspaceError,
} from './workspace-error';
import { flushSync } from 'react-dom';
import { WorkspaceClose } from './workspace-close';
import { inboxStamp, InboxInspection, type InboxGraph } from './inbox';
import { recoverTriage } from '../shared/triage';
import { InboxPanel } from './InboxPanel';
import { WindowedRows, type RowWindow } from './WindowedRows';
import {
  handoffNavigation,
  useWorkHandoff,
  HANDOFF_REJECTION,
} from './work-handoff';
import {
  relationshipChangedKeys,
  relationshipDestination,
} from './relationships';
import { relationshipKinds } from '../shared/relationships';
import { paletteReturn } from './palette-return';
import {
  paletteIndex,
  paletteIssueTab,
  searchPalette,
  paletteSelection,
  movePaletteSelection,
  type PaletteEntry,
} from './navigation-palette';
import {
  runSetupVerification,
  verifiedSetupConnection,
} from './connection-setup';
import { SetupHelp, TokenPermissions } from './SetupHelp';
import { openIssueError } from './open-issue-error';
import { providerLabel } from './provider-label';
import { supportLinks, type SupportLink } from '../shared/support';
import { withScrollPositions } from './scroll-position';
import { WorkspaceBackupPanel } from './WorkspaceBackupPanel';
import {
  DEFAULT_COPY_TEMPLATE,
  COPY_PLACEHOLDERS,
  validateCopyTemplate,
  renderCopyTemplate,
} from '../shared/copy-template';
import { IssueSearch, type SearchState } from './issue-search';
import {
  Pickers,
  type PickerOptions,
  type PickerField,
  type FieldLoad,
} from './pickers';
import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  AlertCircle,
  Info,
  ArrowLeft,
  ArrowRight,
  Pin,
  Check,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  CircleDot,
  Copy,
  ExternalLink,
  GripVertical,
  Keyboard,
  Link2,
  Loader2,
  LogIn,
  LogOut,
  Menu,
  MoreHorizontal,
  Plus,
  RefreshCw,
  Search,
  Settings2,
  X,
} from 'lucide-react';
import type {
  Choice,
  Connection,
  EditOptions,
  Issue,
  IssuePreview as IssuePreviewData,
  IssueRelationships,
  IssuePatch,
  RootReference,
  RootView,
  SavedIssueView,
  SeenIssue,
  TableColumn,
  TabState,
  TreeSnapshot,
  Workspace,
} from '../shared/types';
import {
  buildIssueTree,
  defaultShortcuts,
  eventShortcut,
  flattenVisible,
  matchesShortcut,
  parseIssueKey,
  parseGithubRepository,
  SHORTCUT_LABELS,
  shortcutCollisions,
  filterTree,
  findNode,
  ancestorPath,
  expansionKeys,
  childCounts,
  treeCounts,
  visibleRows,
  indexTree,
  type IssueNode,
} from './tree';
import { IssuePreview } from './IssuePreview';
import { previewTarget, type PreviewOverride } from './preview-navigation';
import { nextTasks, type NextTaskCriterion } from './next-tasks';
import {
  boundRoots,
  markIssueSeen,
  markRootSeen,
  reconcileOwnEdit,
  seedOrExtend,
  seenRootKey,
  unseenChanges,
} from './seen';
import { RowMenu } from './RowMenu';
import { issueKeyAndSummary, issueWorkBrief } from './copy-issue';
import { BulkTriage, type BulkOperation } from './BulkTriage';
import { copySelectedIssues } from './bulk-triage';
import { CreateChildDialog } from './CreateChildDialog';
import { StatusColors } from './status-colors';
import type { StatusPath, StatusRoutes } from './status-paths';
import {
  activateTab,
  closeTabs,
  removeConnection,
  reorderTab,
  reopenTab,
  sameRoot,
  travel,
  visit,
  type Navigation,
} from './workspace';
import { Settings } from './Settings';
import { UpdateSettings, UpdateNotice, useUpdates } from './Updates';
import { SidebarWork } from './SidebarWork';
import {
  emptySidebarSession,
  forgetSidebarConnections,
  organizeSidebar,
  type OrganizationAction,
} from './sidebar-organization';
import { DEFAULT_READING } from '../shared/views';
import { TableHeader, ViewSettings } from './TableView';
import {
  canRank,
  defaultRootView,
  DEFAULT_VIEW,
  migrateViews,
  priorityRepresentatives,
  resetRootView,
  rootView,
  setRootView,
  sortIssueTree,
  tableStyle,
  readingStyle,
} from './table-view';
import { Mutations } from './mutations';
import {
  refreshDestination,
  treeRefreshError,
  RefreshAnnouncements,
  type RefreshAnnouncement,
  RefreshSchedule,
  RootRefreshGate,
} from './refresh';
import { RefreshStatus } from './RefreshStatus';
import {
  configuredRoots,
  sourceTabId,
  starterViews,
  viewResults,
  viewSources,
} from './saved-views';
import { SavedViewsPanel } from './SavedViewsPanel';
import {
  nextEditableCell,
  retainEditingOrder,
  type EditField,
} from './edit-navigation';

const PLATFORM_SHORTCUTS = defaultShortcuts();
const EMPTY_WORKSPACE: Workspace = {
  tabs: [],
  activeTabId: null,
  shortcuts: PLATFORM_SHORTCUTS,
  theme: 'system',
  palette: 'default',
  sidebarCollapsed: false,
  sidebarWidth: 220,
  previewWidth: 420,
};

type Editor = {
  tabId: string;
  connectionId: string;
  key: string;
  field: EditField;
} | null;

function cx(...names: Array<string | false | null | undefined>) {
  return names.filter(Boolean).join(' ');
}
function initials(value?: string) {
  return (value ?? '?')
    .split(/\s+/)
    .slice(0, 2)
    .map((part) => part[0])
    .join('')
    .toUpperCase();
}
const ASSIGNEE_COLORS = [
  '#2563a6',
  '#087f5b',
  '#8749a8',
  '#b45309',
  '#be3a52',
  '#4f46a5',
  '#0e7490',
  '#6b6617',
];

function AssigneeAvatar({ assignee }: { assignee: Choice | null }) {
  let hash = 0;
  for (const character of assignee?.id ?? '')
    hash = (Math.imul(hash, 31) + character.charCodeAt(0)) >>> 0;
  return (
    <span
      className="avatar"
      aria-hidden="true"
      style={
        assignee
          ? { backgroundColor: ASSIGNEE_COLORS[hash % ASSIGNEE_COLORS.length] }
          : undefined
      }
    >
      {assignee ? initials(assignee.name) : '—'}
    </span>
  );
}
function priorityTone(name?: string) {
  const value = name?.toLowerCase() ?? '';
  if (/highest|critical|blocker/.test(value)) return 'critical';
  if (/high/.test(value)) return 'high';
  if (/low|lowest/.test(value)) return 'low';
  return 'medium';
}
function refreshRootKey(tab: Pick<TabState, 'connectionId' | 'rootKey'>) {
  return JSON.stringify([tab.connectionId, tab.rootKey.toLowerCase()]);
}
export function App() {
  const updates = useUpdates();
  const [workspace, storeWorkspace] = useState<Workspace>(EMPTY_WORKSPACE);
  const workspaceClose = useRef(new WorkspaceClose());
  const [workspaceLoadError, setWorkspaceLoadError] = useState<string | null>(
    null,
  );
  const scrollPositions = useRef(new Map<string, number>());
  const scrollSaveTimer = useRef<ReturnType<typeof setTimeout> | undefined>(
    undefined,
  );
  const setWorkspace = useCallback(
    (update: React.SetStateAction<Workspace>) => {
      if (workspaceClose.current.blocked) return;
      storeWorkspace((current) => {
        if (typeof update !== 'function') return update;
        const overlaid = withScrollPositions(current, scrollPositions.current);
        const next = update(overlaid);
        return next === overlaid ? current : next;
      });
    },
    [],
  );
  useEffect(() => {
    const retained = new Set(
      [...workspace.tabs, ...(workspace.closedTabs ?? [])].map((tab) => tab.id),
    );
    for (const id of scrollPositions.current.keys())
      if (!retained.has(id)) scrollPositions.current.delete(id);
  }, [workspace.tabs, workspace.closedTabs]);
  useEffect(() => () => clearTimeout(scrollSaveTimer.current), []);
  const [selectedViewIssue, setSelectedViewIssue] = useState<string | null>(
    null,
  );
  const [connections, storeConnections] = useState<Connection[]>([]);
  const [snapshotEvictions, setSnapshotEvictions] = useState(new Set<string>());
  const [snapshots, setSnapshots] = useState<Record<string, TreeSnapshot>>({});
  const [confirmedSnapshots, setConfirmedSnapshots] = useState<
    Record<string, TreeSnapshot>
  >({});
  const [loading, setLoading] = useState<Set<string>>(new Set());
  const [refreshing, setRefreshing] = useState<Set<string>>(new Set());
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [ready, setReady] = useState(false);
  const [handoffHydrated, setHandoffHydrated] = useState(false);
  const [handoffEnabled, setHandoffEnabled] = useState(false);
  const [demoMode, setDemoMode] = useState(false);
  const guidedDemo = showDemoTour(demoMode, connections);
  const demoTimeScale = useRef(1);
  const [tour, setTour] = useState<{
    phase: 'playing' | 'paused' | 'stopped' | 'complete' | 'failed';
    step: number;
    caption: string;
  } | null>(null);
  const tourStarted = useRef(false);
  const pendingTourFocus = useRef(false);
  const stopTourRef = useRef<(() => void) | null>(null);
  const seekTourRef = useRef<((step: number, paused?: boolean) => void) | null>(
    null,
  );
  const toggleTourPauseRef = useRef<(() => void) | null>(null);
  const tourProgressRef = useRef<HTMLProgressElement>(null);
  const tourEditor = useRef(false);
  const [dialog, setDialog] = useState<
    | 'open'
    | 'commands'
    | 'shortcuts'
    | 'appearance'
    | 'settings'
    | 'backup'
    | 'connect'
    | 'setup'
    | 'support'
    | 'recovery'
    | null
  >(null);
  const settingsTrigger = useRef<HTMLButtonElement>(null);
  const settingsFlow = useRef(false);
  useLayoutEffect(() => {
    if (dialog === null && settingsFlow.current) {
      settingsFlow.current = false;
      settingsTrigger.current?.focus();
    }
  }, [dialog]);
  const [setupConnectionId, setSetupConnectionId] = useState<string>();
  useEffect(() => {
    if (dialog !== 'connect' && dialog !== 'setup') return;
    let current = true;
    void window.canopy
      .connections()
      .then((value) => {
        if (current) storeConnections(value);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [dialog]);
  const supportButton = useRef<HTMLButtonElement>(null);
  const supportReturnFocus = useRef<{
    trigger: HTMLElement | null;
    fallback: HTMLElement | null;
  } | null>(null);
  const showSupport = useCallback((trigger?: HTMLElement) => {
    if (!supportReturnFocus.current) {
      supportReturnFocus.current = {
        fallback: settingsFlow.current
          ? settingsTrigger.current
          : supportButton.current,
        trigger:
          trigger ??
          (document.activeElement instanceof HTMLElement
            ? document.activeElement
            : null),
      };
    }
    setDialog('support');
  }, []);
  useLayoutEffect(() => {
    if (dialog === null && supportReturnFocus.current) {
      const { trigger, fallback } = supportReturnFocus.current;
      supportReturnFocus.current = null;
      const target =
        trigger?.isConnected && trigger !== document.body
          ? trigger
          : fallback?.isConnected
            ? fallback
            : supportButton.current;
      target?.focus({ preventScroll: true });
    }
  }, [dialog]);
  useEffect(() => {
    const unsubscribe = window.canopy.onShowSupport(() => showSupport());
    // Acknowledge only after the authoritative renderer installs its listener.
    void window.canopy
      .supportReady()
      .catch((error) =>
        console.error('Could not subscribe to About requests:', error),
      );
    return unsubscribe;
  }, [showSupport]);
  const [appearancePreview, setAppearancePreview] = useState<{
    theme: Workspace['theme'];
    palette: NonNullable<Workspace['palette']>;
  } | null>(null);
  useLayoutEffect(() => {
    if (dialog !== 'appearance') setAppearancePreview(null);
  }, [dialog]);
  const [workBrief, setWorkBrief] = useState<{
    connectionId: string;
    issueKey: string;
    provider: Connection['provider'];
    knownIssues: Issue[];
    preview?: IssuePreviewData;
    relationships?: IssueRelationships;
  } | null>(null);
  const [editor, setEditor] = useState<Editor>(null);
  const [options, setOptions] = useState<Record<string, PickerOptions>>({});
  const [saving, setSaving] = useState<Set<string>>(new Set());
  const [dragKey, setDragKey] = useState<string | null>(null);
  const [tabMenu, setTabMenu] = useState<{
    id: string;
    x: number;
    y: number;
  } | null>(null);
  const [history, setHistory] = useState<Navigation>({ back: [], forward: [] });
  const historyRef = useRef(history);
  const workspaceRef = useRef(workspace);
  const workspaceTransferBusy = useRef(false);
  const workspaceTransferCommitted = useRef(false);
  const workspaceTransferReload = useRef<Promise<void> | undefined>(undefined);
  const [workspaceTransferActive, setWorkspaceTransferActive] = useState(false);
  const workspaceSaveTimer = useRef<number | null>(null);
  const pendingWorkspaceSave = useRef<Promise<void>>(Promise.resolve());
  const demoResetting = useRef(false);
  const appearanceSaving = useRef(false);
  const workspaceLoaded = useRef(false);
  const connectionsRef = useRef(connections);
  const draggedTab = useRef<string | null>(null);
  if (!workspaceClose.current.paused)
    workspaceRef.current = withScrollPositions(
      workspace,
      scrollPositions.current,
    );
  connectionsRef.current = connections;
  historyRef.current = history;
  const [sidebarSession, setSidebarSession] = useState(emptySidebarSession);
  const sidebarSessionRef = useRef(sidebarSession);
  sidebarSessionRef.current = sidebarSession;
  const organize = (action: OrganizationAction) => {
    if (workspaceClose.current.blocked) return;
    const next = organizeSidebar(
      workspaceRef.current,
      sidebarSessionRef.current,
      action,
      action.type === 'undo'
        ? undefined
        : connectionsRef.current.find(
            (connection) => connection.id === action.root.connectionId,
          )?.name,
    );
    workspaceRef.current = next.workspace;
    sidebarSessionRef.current = next.session;
    setWorkspace(next.workspace);
    setSidebarSession(next.session);
  };
  const [queries, setQueries] = useState<Record<string, string>>({});
  const [relationshipGraphs, setRelationshipGraphs] = useState<
    Record<string, IssueRelationships>
  >({});
  const [inboxGraphs, setInboxGraphs] = useState<Record<string, InboxGraph>>(
    {},
  );
  const [inboxInspectionGraphs, setInboxInspectionGraphs] = useState<
    Record<string, InboxGraph>
  >({});
  const [inboxInspectionBusy, setInboxInspectionBusy] = useState(false);
  const receiveInboxGraphs = useCallback(
    (entries: Record<string, InboxGraph>) => {
      const accepted = Object.fromEntries(
        Object.entries(entries).filter(([identity, entry]) => {
          const [connectionId, key] = JSON.parse(identity);
          const confirmed = tabsRef.current
            .filter((tab) => tab.connectionId === connectionId)
            .flatMap((tab) => {
              const snapshot = relationshipConfirmedSnapshots.current[tab.id];
              const issue = snapshot?.issues.find((issue) => issue.key === key);
              return snapshot && issue ? [{ snapshot, issue }] : [];
            })
            .sort((a, b) => b.snapshot.fetchedAt - a.snapshot.fetchedAt)[0];
          return (
            confirmed &&
            inboxInspection.current(connectionId, key, entry) &&
            entry.stamp === inboxStamp(confirmed.snapshot, confirmed.issue) &&
            (!entry.graph || entry.graph.key === key)
          );
        }),
      );
      setInboxGraphs((current) => ({ ...current, ...accepted }));
      updateRelationshipGraphs((current) => ({
        ...current,
        ...Object.fromEntries(
          Object.entries(accepted).flatMap(([id, entry]) =>
            entry.graph ? [[id, entry.graph]] : [],
          ),
        ),
      }));
    },
    [],
  );
  const [inboxInspection] = useState(
    () =>
      new InboxInspection(window.canopy, (entries, busy) => {
        setInboxInspectionGraphs(entries);
        setInboxInspectionBusy(busy);
        receiveInboxGraphs(entries);
      }),
  );
  const [relationshipLoading, setRelationshipLoading] = useState<
    Record<string, boolean>
  >({});
  const relationshipRequests = useRef(new Map<string, string>());
  const relationshipRequestChanges = useRef(new Map<string, Set<string>>());
  const relationshipGraphsRef = useRef(relationshipGraphs);
  const relationshipConfirmedSnapshots = useRef<Record<string, TreeSnapshot>>(
    {},
  );
  const updateRelationshipGraphs = (
    update: (
      current: Record<string, IssueRelationships>,
    ) => Record<string, IssueRelationships>,
  ) => {
    relationshipGraphsRef.current = update(relationshipGraphsRef.current);
    setRelationshipGraphs(relationshipGraphsRef.current);
  };
  const relationshipGeneration = useRef(0);
  const relationshipIdentity = (connectionId: string, key: string) =>
    JSON.stringify([connectionId, key]);
  const inspectRelationships = async (connectionId: string, key: string) => {
    const identity = relationshipIdentity(connectionId, key);
    if (relationshipRequests.current.has(identity)) return;
    const requestId = crypto.randomUUID();
    const generation = relationshipGeneration.current;
    const confirmed = tabsRef.current
      .filter((tab) => tab.connectionId === connectionId)
      .flatMap((tab) => {
        const snapshot = relationshipConfirmedSnapshots.current[tab.id];
        const issue = snapshot?.issues.find((issue) => issue.key === key);
        return snapshot && issue ? [{ snapshot, issue }] : [];
      })
      .sort((a, b) => b.snapshot.fetchedAt - a.snapshot.fetchedAt)[0];
    relationshipRequests.current.set(identity, requestId);
    relationshipRequestChanges.current.set(identity, new Set());
    setRelationshipLoading((current) => ({ ...current, [identity]: true }));
    try {
      const graph = await window.canopy.relationships(
        connectionId,
        key,
        requestId,
      );
      if (
        generation === relationshipGeneration.current &&
        relationshipRequests.current.get(identity) === requestId
      ) {
        updateRelationshipGraphs((current) => ({
          ...current,
          [identity]: {
            ...graph,
            groups: graph.groups.map((group) =>
              group.items.some((link) =>
                relationshipRequestChanges.current.get(identity)?.has(link.key),
              )
                ? {
                    ...group,
                    state:
                      group.state === 'unavailable' ? 'unavailable' : 'partial',
                    problem: 'invalid',
                    reason:
                      'Target data changed while relationships were loading. Inspect again for current results.',
                    items: group.items.map((link) =>
                      relationshipRequestChanges.current
                        .get(identity)
                        ?.has(link.key)
                        ? {
                            ...link,
                            statusCategory: undefined,
                            access:
                              link.access === 'outside-connection'
                                ? 'outside-connection'
                                : 'unknown',
                          }
                        : link,
                    ),
                  }
                : group,
            ),
          },
        }));
        if (confirmed && graph.key === key)
          setInboxGraphs((current) => ({
            ...current,
            [identity]: {
              revision: inboxInspection.revision,
              stamp: inboxStamp(confirmed.snapshot, confirmed.issue),
              graph: relationshipGraphsRef.current[identity],
            },
          }));
      }
    } catch {
      if (
        generation === relationshipGeneration.current &&
        relationshipRequests.current.get(identity) === requestId
      )
        updateRelationshipGraphs((current) => ({
          ...current,
          [identity]: {
            key,
            groups: relationshipKinds.map((kind) => ({
              kind,
              state: 'unavailable',
              problem: 'error',
              reason:
                'Relationships could not be loaded. Retry to inspect this graph.',
              items: [],
            })),
          },
        }));
    } finally {
      if (relationshipRequests.current.get(identity) === requestId) {
        relationshipRequests.current.delete(identity);
        relationshipRequestChanges.current.delete(identity);
        setRelationshipLoading((current) => ({
          ...current,
          [identity]: false,
        }));
      }
    }
  };
  const invalidateRelationships = useCallback(
    (
      connectionId: string,
      keys: string[],
      changed: Set<string> = new Set(keys),
    ) => {
      if (!keys.length && !changed.size) return;
      inboxInspection.invalidate(connectionId, keys, changed);
      const affected = new Set(
        keys.map((key) => relationshipIdentity(connectionId, key)),
      );
      for (const [identity, graph] of Object.entries(
        relationshipGraphsRef.current,
      )) {
        if (
          JSON.parse(identity)[0] === connectionId &&
          graph.groups.some((group) =>
            group.items.some((link) => changed.has(link.key)),
          )
        )
          affected.add(identity);
      }
      for (const [identity, changes] of relationshipRequestChanges.current) {
        if (JSON.parse(identity)[0] === connectionId)
          for (const key of changed) changes.add(key);
      }
      for (const identity of affected) {
        const requestId = relationshipRequests.current.get(identity);
        if (requestId) {
          relationshipRequests.current.delete(identity);
          relationshipRequestChanges.current.delete(identity);
          void window.canopy
            .cancelRelationships(connectionId, requestId)
            .catch(() => {});
        }
      }
      updateRelationshipGraphs((current) =>
        Object.fromEntries(
          Object.entries(current).filter(
            ([identity]) => !affected.has(identity),
          ),
        ),
      );
      setInboxGraphs((current) =>
        Object.fromEntries(
          Object.entries(current).filter(
            ([identity]) => !affected.has(identity),
          ),
        ),
      );
      setRelationshipLoading((current) =>
        Object.fromEntries(
          Object.entries(current).filter(
            ([identity]) => !affected.has(identity),
          ),
        ),
      );
    },
    [],
  );
  const [nextTaskViews, setNextTaskViews] = useState<Record<string, boolean>>(
    {},
  );
  const [nextTaskCriteria, setNextTaskCriteria] = useState<
    Record<string, NextTaskCriterion>
  >({});
  const [nextTaskMine, setNextTaskMine] = useState<Record<string, boolean>>({});
  const [reveal, setReveal] = useState<{
    tabId: string;
    key: string;
    preserveScroll?: boolean;
  } | null>(null);
  const focusedReveal = useRef<typeof reveal>(null);
  const navigationReveal = useRef<{ tabId: string; key: string } | null>(null);
  const [currentUsers, setCurrentUsers] = useState<Record<string, Choice>>({});
  const [identityErrors, setIdentityErrors] = useState<Record<string, string>>(
    {},
  );
  const [identityRetry, setIdentityRetry] = useState(0);
  const identityGeneration = useRef(0);
  const setConnections = (value: Connection[]) => {
    identityGeneration.current += 1;
    setCurrentUsers({});
    setIdentityErrors({});
    setIdentityRetry((retry) => retry + 1);
    storeConnections(value);
  };
  const searchRef = useRef<HTMLInputElement>(null);
  const refreshButtonRef = useRef<HTMLButtonElement>(null);
  const pendingTabFocus = useRef<{
    tabId: string;
    origin: Element | null;
  } | null>(null);
  const [previewOpen, setPreviewOpen] = useState(false);
  const [previewOverride, setPreviewOverride] =
    useState<PreviewOverride | null>(null);
  const [rowMenu, setRowMenu] = useState<{
    issue: Issue;
    x: number;
    y: number;
    trigger?: boolean;
  } | null>(null);
  const [multiSelection, setMultiSelection] = useState<{
    tabId: string;
    keys: string[];
    anchor: string;
  } | null>(null);
  const [bulkOperations, setBulkOperations] = useState<
    Record<string, BulkOperation>
  >({});
  const suppressTreeFocus = useRef(false);
  const [childParent, setChildParent] = useState<{
    issue: Issue;
    connectionId: string;
    tabId: string;
  } | null>(null);
  const restoreTreeFocus = useCallback((key?: string) => {
    const row = key
      ? document.querySelector<HTMLElement>(`[data-tree-key="${key}"]`)
      : null;
    row?.focus({ preventScroll: true });
    return Boolean(row);
  }, []);
  const closeRowMenu = useCallback(
    (restore = true) => {
      if (restore) {
        const key = rowMenu?.issue.key;
        const trigger = key
          ? document.querySelector<HTMLElement>(
              `[data-tree-key="${key}"] [data-row-menu-trigger]`,
            )
          : null;
        if (rowMenu?.trigger && trigger) trigger.focus({ preventScroll: true });
        else restoreTreeFocus(key);
      }
      setRowMenu(null);
    },
    [restoreTreeFocus, rowMenu],
  );
  const scrollRef = useRef<HTMLDivElement>(null);
  const displayedTrees = useRef(new Map<string, IssueNode | null>());
  const attemptedLoads = useRef(new Set<string>());
  const previousVirtualTabs = useRef(new Map<string, TabState>());
  const [refreshAnnouncement, setRefreshAnnouncement] =
    useState<RefreshAnnouncement | null>(null);
  const [refreshAnnouncements] = useState(
    () => new RefreshAnnouncements(setRefreshAnnouncement),
  );
  const refreshSchedule = useRef(new RefreshSchedule());
  const rootRefreshes = useRef(new RootRefreshGate<TreeSnapshot>());
  const snapshotsRef = useRef(snapshots);
  snapshotsRef.current = snapshots;
  const workflowReturn = useRef<{
    tabId: string;
    connectionId: string;
    key: string;
    left: boolean;
    returned: boolean;
    opened: boolean;
  } | null>(null);
  const cooldowns = useRef<Record<string, number>>({});
  const [cooldownTimes, setCooldownTimes] = useState<Record<string, number>>(
    {},
  );
  const [syncNow, setSyncNow] = useState(Date.now());
  useEffect(() => {
    setWorkspace((current) => {
      if (!current.triage) return current;
      const triage = recoverTriage(current.triage, syncNow);
      return JSON.stringify(triage) === JSON.stringify(current.triage)
        ? current
        : { ...current, triage };
    });
  }, [syncNow]);
  const deferredRefreshes = useRef(new Set<string>());
  const forcedRefreshes = useRef(new Set<string>());
  const manualRelationshipRefreshes = useRef(new Set<string>());
  const runningExplicitRefreshes = useRef(new Map<string, number>());
  const refreshBlocked = useRef<(connectionId: string) => boolean>(() => false);
  const [online, setOnline] = useState(navigator.onLine);
  const [foreground, setForeground] = useState(
    document.visibilityState === 'visible' && document.hasFocus(),
  );
  const [connectionErrors, setConnectionErrors] = useState<Set<string>>(
    new Set(),
  );
  const refreshSequences = useRef<Record<string, number>>({});
  const [undoState, setUndoState] = useState<{ label?: string; busy: boolean }>(
    { busy: false },
  );
  const [undoFocusRequest, setUndoFocusRequest] = useState<{
    trigger: HTMLButtonElement;
    tabId: string;
    key: string;
  } | null>(null);
  const [mutations] = useState(
    () =>
      new Mutations(
        window.canopy,
        (view) => {
          for (const tab of tabsRef.current) {
            const previous = relationshipConfirmedSnapshots.current[tab.id];
            const next = view.confirmedSnapshots[tab.id];
            if (previous && next && next !== previous) {
              const changed = relationshipChangedKeys(previous, next);
              invalidateRelationships(tab.connectionId, [...changed]);
            }
          }
          relationshipConfirmedSnapshots.current = view.confirmedSnapshots;
          setSnapshotEvictions(view.evicted);
          for (const id of view.evicted) {
            const tab = tabsRef.current.find((tab) => tab.id === id);
            if (tab) rootRefreshes.current.releaseSnapshot(refreshRootKey(tab));
            displayedTrees.current.delete(id);
          }
          setSnapshots(view.snapshots);
          setConfirmedSnapshots(view.confirmedSnapshots);
          setSaving(view.saving);
          setUndoState({ label: view.undoLabel, busy: view.undoBusy });
        },
        (message) => setErrors((current) => ({ ...current, edit: message })),
        (connectionId, issue, fields) => {
          const reconcile = (current: Workspace) => ({
            ...current,
            seenRoots: reconcileOwnEdit(
              current.seenRoots ?? {},
              connectionId,
              issue,
              fields.map((field) => field[0].toUpperCase() + field.slice(1)),
            ),
          });
          workspaceRef.current = reconcile(workspaceRef.current);
          storeWorkspace(reconcile);
        },
        undefined,
        (tab) => [rootRefreshes.current.snapshot(refreshRootKey(tab))],
        function* (tab) {
          const root = displayedTrees.current.get(tab.id);
          const pending = root ? [root] : [];
          while (pending.length) {
            const node = pending.pop()!;
            yield node.issue;
            pending.push(...node.children);
          }
        },
        (operation) =>
          workspaceClose.current.track(() =>
            window.canopy.withIssueMutations(operation),
          ),
      ),
  );
  const editSession = useRef(0);
  const editorRef = useRef(editor);
  editorRef.current = editor;
  const [pickers] = useState(() => new Pickers(window.canopy, setOptions));
  useEffect(() => {
    pickers.clear();
    setEditor(null);
  }, [connections, pickers]);
  useEffect(() => {
    for (const tab of workspace.tabs) {
      const tree = snapshots[tab.id];
      if (tree) pickers.observe(tab.connectionId, tree.issues);
    }
  }, [snapshots, workspace.tabs, pickers]);
  useEffect(
    () => () => {
      if (editor && editor.field !== 'summary')
        pickers.close(editor.connectionId, editor.key, editor.field);
    },
    [editor, pickers],
  );
  const tabsRef = useRef<TabState[]>([]);
  const pendingScrollRestore = useRef<string | null>(null);
  const activeIdRef = useRef<string | null>(null);
  const activeViewSourceIdsRef = useRef<string[]>([]);
  refreshBlocked.current = (connectionId) =>
    editorRef.current?.connectionId === connectionId ||
    mutations.pending(connectionId);
  const activeTab =
    workspace.tabs.find((tab) => tab.id === workspace.activeTabId) ?? null;
  const tabSummary = (tab: TabState) =>
    tab.summary ??
    (errors[tab.id] && !loading.has(tab.id) && !refreshing.has(tab.id)
      ? 'Couldn’t load issue tree'
      : 'Loading…');
  const [inboxOpen, setInboxOpen] = useState(false);
  const [inboxRootLimit, setInboxRootLimit] = useState(10);
  const inboxView = useMemo<SavedIssueView>(
    () => ({
      id: 'triage-inbox',
      name: 'Triage inbox',
      roots: [],
      connectionIds: connections.map((connection) => connection.id),
      filters: { assignee: 'me', statuses: [], priority: '', hideDone: false },
      sort: { column: 'key', direction: 'asc' },
    }),
    [connections],
  );
  const activeSavedView = inboxOpen
    ? inboxView
    : workspace.savedViews?.find(
        (item) => item.id === workspace.activeSavedViewId,
      );
  const tabOrder = workspace.tabs.map((tab) => tab.id).join('\0');
  useLayoutEffect(() => {
    const request = pendingTabFocus.current;
    pendingTabFocus.current = null;
    if (activeSavedView) return;
    const tab = document.querySelector<HTMLElement>('.top-tab.active');
    const strip = tab?.parentElement;
    if (!tab || !strip) return;
    if (
      request &&
      request.tabId === activeTab?.id &&
      (document.activeElement === request.origin ||
        document.activeElement === document.body)
    )
      tab.focus({ preventScroll: true });
    const left = tab.offsetLeft;
    if (left < strip.scrollLeft) strip.scrollLeft = left;
    else if (left + tab.offsetWidth > strip.scrollLeft + strip.clientWidth)
      strip.scrollLeft = left + tab.offsetWidth - strip.clientWidth;
  }, [activeTab?.id, tabOrder, activeSavedView?.id, dialog]);
  const availableRoots = useMemo(
    () => configuredRoots(workspace, connections),
    [
      workspace.tabs,
      workspace.closedTabs,
      workspace.pinnedRoots,
      workspace.recentRoots,
      workspace.rootViews,
      workspace.savedViews,
      connections,
    ],
  );
  const savedSources = useMemo(
    () =>
      activeSavedView
        ? viewSources(
            inboxOpen
              ? { ...activeSavedView, roots: availableRoots, connectionIds: [] }
              : activeSavedView,
            availableRoots,
          ).slice(0, inboxOpen ? inboxRootLimit : undefined)
        : [],
    [activeSavedView, availableRoots, inboxOpen, inboxRootLimit],
  );
  const sourceTabs = useMemo<TabState[]>(
    () =>
      savedSources.map((source) => ({
        ...source,
        expanded: [source.rootKey],
        hideDone: false,
        scrollTop: 0,
      })),
    [savedSources],
  );
  const sourceTabsRef = useRef(sourceTabs);
  sourceTabsRef.current = sourceTabs;
  activeIdRef.current = activeSavedView
    ? (sourceTabs[0]?.id ?? null)
    : workspace.activeTabId;
  const allRefreshTabs = useMemo(
    () => [
      ...workspace.tabs,
      ...sourceTabs.filter(
        (source) => !workspace.tabs.some((tab) => sameRoot(source, tab)),
      ),
    ],
    [workspace.tabs, sourceTabs],
  );
  activeViewSourceIdsRef.current = activeSavedView
    ? allRefreshTabs
        .filter((tab) => savedSources.some((source) => sameRoot(source, tab)))
        .map((tab) => tab.id)
    : [];
  const refreshOwner = refreshDestination(
    workspace.activeTabId,
    activeSavedView?.id,
  );
  refreshAnnouncements.activate(
    refreshOwner,
    activeSavedView
      ? {
          name: activeSavedView.name,
          roots: savedSources.map((source) => ({
            id: refreshRootKey(source),
            label: `${connections.find((connection) => connection.id === source.connectionId)?.name ?? source.connectionId} · ${source.rootKey}`,
            tabIds: allRefreshTabs
              .filter((tab) => sameRoot(source, tab))
              .map((tab) => tab.id),
          })),
        }
      : undefined,
  );
  const sourceTabKeys = JSON.stringify(
    workspace.tabs.map(({ id, connectionId, rootKey }) => [
      id,
      connectionId,
      rootKey,
    ]),
  );
  const viewSnapshots = useMemo(
    () =>
      Object.fromEntries(
        savedSources.map((source) => [
          source.id,
          snapshots[sourceTabId(source, workspace.tabs)],
        ]),
      ),
    [savedSources, snapshots, sourceTabKeys],
  );
  const inboxSnapshots = useMemo(
    () =>
      Object.fromEntries(
        savedSources.flatMap((source) => {
          const confirmed =
            confirmedSnapshots[sourceTabId(source, workspace.tabs)];
          return confirmed ? [[source.id, confirmed]] : [];
        }),
      ),
    [savedSources, confirmedSnapshots, sourceTabKeys],
  );
  const savedResults = useMemo(
    () =>
      activeSavedView
        ? viewResults(
            activeSavedView,
            savedSources,
            viewSnapshots,
            currentUsers,
          )
        : [],
    [activeSavedView, savedSources, viewSnapshots, currentUsers],
  );
  const snapshot = activeTab ? snapshots[activeTab.id] : undefined;
  const savingKeys =
    snapshot?.issues
      .filter((issue) => saving.has(`${activeTab?.connectionId}:${issue.key}`))
      .map((issue) => issue.key) ?? [];
  const nextTaskOpen = activeTab ? Boolean(nextTaskViews[activeTab.id]) : false;
  const nextTaskCriterion = activeTab
    ? (nextTaskCriteria[activeTab.id] ?? 'rank')
    : 'rank';
  const confirmedSnapshot = activeTab
    ? confirmedSnapshots[activeTab.id]
    : undefined;
  const activeSeenRoot = activeTab
    ? workspace.seenRoots?.[
        seenRootKey(activeTab.connectionId, activeTab.rootKey)
      ]
    : undefined;
  const unreadCount =
    confirmedSnapshot?.issues.filter((issue) => {
      const changes = unseenChanges(activeSeenRoot?.issues[issue.key], issue);
      return changes.fields.length > 0 || changes.comments > 0;
    }).length ?? 0;
  const markSeen = (issue: Issue, source: RootReference | null = activeTab) => {
    if (!source) return;
    const rootKey = seenRootKey(source.connectionId, source.rootKey);
    setWorkspace((current) => {
      const root = current.seenRoots?.[rootKey];
      if (!root) return current;
      return {
        ...current,
        seenRoots: boundRoots(
          {
            ...current.seenRoots,
            [rootKey]: markIssueSeen(root, issue, Date.now()),
          },
          current.seenRoots ?? {},
        ),
      };
    });
  };
  const query = activeTab ? (queries[activeTab.id] ?? '') : '';
  const filtering = Boolean(
    query.trim() || Object.values(activeTab?.filters ?? {}).some(Boolean),
  );
  useEffect(() => {
    const id = activeTab?.connectionId;
    if (!id || currentUsers[id]) return;
    let live = true;
    const generation = identityGeneration.current;
    window.canopy
      .currentUser(id)
      .then((user) => {
        if (live && generation === identityGeneration.current) {
          setCurrentUsers((current) => ({ ...current, [id]: user }));
          setIdentityErrors((current) => {
            const next = { ...current };
            delete next[id];
            return next;
          });
        }
      })
      .catch((error) => {
        if (live && generation === identityGeneration.current)
          setIdentityErrors((current) => ({
            ...current,
            [id]: `Couldn’t identify your account: ${String(error)}. Check your connection, then retry.`,
          }));
      });
    return () => {
      live = false;
    };
  }, [activeTab?.connectionId, identityRetry]);
  useEffect(() => {
    const requested = navigationReveal.current;
    navigationReveal.current = null;
    setReveal((current) => {
      const preserve =
        current &&
        current.tabId === activeTab?.id &&
        current.key === activeTab?.selectedKey &&
        requested?.tabId === current.tabId &&
        requested.key === current.key;
      return preserve ? current : null;
    });
  }, [activeTab?.id, query, activeTab?.filters, activeTab?.hideDone]);
  useEffect(() => {
    setReveal((current) =>
      current?.key === activeTab?.selectedKey ? current : null,
    );
  }, [activeTab?.selectedKey]);
  const activeConnection = connections.find(
    (item) => item.id === activeTab?.connectionId,
  );
  const storedView = activeTab ? rootView(workspace, activeTab) : DEFAULT_VIEW;
  const view =
    activeConnection?.provider === 'github'
      ? {
          ...storedView,
          columns: storedView.columns.filter((column) => column !== 'priority'),
          sort:
            storedView.sort.column === 'priority'
              ? { column: 'rank' as const, direction: 'asc' as const }
              : storedView.sort,
        }
      : storedView;
  const [priorityOrders, setPriorityOrders] = useState<
    Record<string, string[]>
  >({});
  const [priorityErrors, setPriorityErrors] = useState<Record<string, string>>(
    {},
  );
  const representatives = useMemo(
    () => priorityRepresentatives(snapshot?.issues ?? []),
    [snapshot],
  );
  const priorityCacheKey = JSON.stringify([
    activeTab?.connectionId,
    representatives.map(([id]) => id),
  ]);
  const priorityOrder = priorityOrders[priorityCacheKey];
  const priorityError = priorityErrors[priorityCacheKey];
  const retryPriorityOrder = () =>
    setPriorityErrors((current) => {
      const next = { ...current };
      delete next[priorityCacheKey];
      return next;
    });
  useEffect(() => {
    if (
      !activeTab ||
      !snapshot ||
      (view.sort.column !== 'priority' &&
        !(nextTaskOpen && nextTaskCriterion === 'priority')) ||
      priorityOrder ||
      priorityError
    )
      return;
    let live = true;
    window.canopy
      .priorityOrder(
        activeTab.connectionId,
        representatives.map(([, key]) => key),
      )
      .then((order) => {
        if (representatives.some(([id]) => !order.includes(id)))
          throw new Error('Priority values changed. Refresh and try again.');
        if (live)
          setPriorityOrders((current) => ({
            ...current,
            [priorityCacheKey]: order,
          }));
      })
      .catch((error) => {
        if (live)
          setPriorityErrors((current) => ({
            ...current,
            [priorityCacheKey]: String(error.message ?? error),
          }));
      });
    return () => {
      live = false;
    };
  }, [
    activeTab?.connectionId,
    Boolean(snapshot),
    view.sort.column,
    nextTaskOpen,
    nextTaskCriterion,
    priorityCacheKey,
    priorityOrder,
    priorityError,
  ]);
  const updateView = useCallback(
    (patch: Partial<RootView>) => {
      if (!activeTab) return;
      setWorkspace((current) => setRootView(current, activeTab, patch));
      if (
        patch.assumeMatchingStatusTransitions &&
        snapshot &&
        !snapshot.incomplete
      )
        void pickers.prime(
          activeTab.connectionId,
          activeTab.rootKey,
          snapshot.issues,
        );
      if (patch.assumeMatchingStatusTransitions === false && snapshot)
        pickers.clearStatusChoices(activeTab.connectionId, snapshot.issues);
      setDragKey(null);
      setEditor(null);
    },
    [activeTab, snapshot, pickers],
  );
  const statusRegistries = useRef(new Map<string, StatusColors>());
  const statusColors = useMemo(() => {
    if (!activeTab) return new Map<string, string>();
    let registry = statusRegistries.current.get(activeTab.connectionId);
    if (!registry) {
      registry = new StatusColors();
      statusRegistries.current.set(activeTab.connectionId, registry);
    }
    return registry.include(
      snapshot?.issues.map((issue) => issue.status) ?? [],
    );
  }, [activeTab?.connectionId, snapshot]);
  const scopedOptions = useMemo(() => {
    if (!activeTab) return {};
    const prefix = `${activeTab.connectionId}:`;
    return Object.fromEntries(
      Object.entries(options)
        .filter(([key]) => key.startsWith(prefix))
        .map(([key, value]) => [key.slice(prefix.length), value]),
    );
  }, [activeTab?.connectionId, options]);

  useEffect(() => {
    tabsRef.current = allRefreshTabs;
  }, [allRefreshTabs]);
  const protectedSnapshotIds = JSON.stringify([
    ...Object.keys(bulkOperations),
    ...(childParent ? [childParent.tabId] : []),
    ...(multiSelection ? [multiSelection.tabId] : []),
    ...(activeSavedView
      ? activeViewSourceIdsRef.current
      : activeTab
        ? [activeTab.id]
        : []),
    ...allRefreshTabs
      .filter((tab) => editor?.connectionId === tab.connectionId)
      .map((tab) => tab.id),
  ]);
  useEffect(() => {
    mutations.protectSnapshots(JSON.parse(protectedSnapshotIds));
  }, [mutations, protectedSnapshotIds]);
  useEffect(() => {
    if (activeSavedView?.filters.assignee !== 'me') return;
    let live = true;
    const generation = identityGeneration.current;
    for (const id of new Set(
      savedSources.map((source) => source.connectionId),
    )) {
      if (currentUsers[id]) continue;
      void window.canopy
        .currentUser(id)
        .then((user) => {
          if (live && generation === identityGeneration.current) {
            setCurrentUsers((current) => ({ ...current, [id]: user }));
            setIdentityErrors((current) => {
              const next = { ...current };
              delete next[id];
              return next;
            });
          }
        })
        .catch((error) => {
          if (live && generation === identityGeneration.current)
            setIdentityErrors((current) => ({
              ...current,
              [id]: `Couldn’t identify your account: ${String(error)}`,
            }));
        });
    }
    return () => {
      live = false;
    };
  }, [
    activeSavedView?.id,
    activeSavedView?.filters.assignee,
    savedSources,
    currentUsers,
    identityRetry,
  ]);
  useEffect(() => {
    setEditor(null);
    setDragKey(null);
    setRowMenu(null);
    pendingScrollRestore.current = activeTab?.id ?? null;
  }, [activeTab?.id]);

  const previewRoute = previewTarget(
    activeTab,
    connections,
    Boolean(activeSavedView),
    inboxOpen ? [] : savedResults,
    inboxOpen ? null : selectedViewIssue,
    inboxOpen ? null : previewOverride,
  );
  const previewKey = previewRoute?.key ?? null;
  const previewWidth = Number.isFinite(workspace.previewWidth)
    ? Math.max(300, Math.min(720, workspace.previewWidth!))
    : 420;
  const setPreviewKey = (key: string | null) => {
    setPreviewOpen(Boolean(key));
    setPreviewOverride(
      key
        ? activeSavedView
          ? {
              tabId: 'saved-view',
              selectedKey: selectedViewIssue ?? undefined,
              key,
            }
          : activeTab
            ? { tabId: activeTab.id, selectedKey: activeTab.selectedKey, key }
            : null
        : null,
    );
  };
  const closePreview = useCallback(() => {
    setPreviewOpen(false);
    setPreviewOverride(null);
    if (activeSavedView) {
      const target =
        document.querySelector<HTMLElement>(
          '.saved-view-choice[aria-current="true"]',
        ) ??
        document.querySelector<HTMLElement>(
          '[aria-label="Saved views"] .side-tab.active',
        );
      target?.focus({ preventScroll: true });
    } else restoreTreeFocus(activeTab?.selectedKey ?? activeTab?.rootKey);
  }, [
    activeSavedView?.id,
    activeTab?.selectedKey,
    activeTab?.rootKey,
    restoreTreeFocus,
  ]);
  useLayoutEffect(() => {
    setPreviewOverride(null);
  }, [
    activeTab?.id,
    activeSavedView?.id,
    activeTab?.selectedKey,
    selectedViewIssue,
  ]);
  useEffect(() => {
    if (!activeTab && !activeSavedView) setPreviewOpen(false);
  }, [activeTab?.id, activeSavedView?.id]);
  useEffect(() => {
    if (
      !previewOpen ||
      dialog ||
      workBrief ||
      childParent ||
      editor ||
      rowMenu ||
      tabMenu
    )
      return;
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented) {
        event.preventDefault();
        closePreview();
      }
    };
    window.addEventListener('keydown', escape);
    return () => window.removeEventListener('keydown', escape);
  }, [
    previewOpen,
    dialog,
    workBrief,
    childParent,
    editor,
    rowMenu,
    tabMenu,
    closePreview,
  ]);

  useEffect(() => {
    const dismiss = (event: PointerEvent) => {
      document
        .querySelectorAll<HTMLDetailsElement>(
          '.view-settings[open], .tree-view-menu[open]',
        )
        .forEach((menu) => {
          if (!menu.contains(event.target as Node)) menu.open = false;
        });
    };
    document.addEventListener('pointerdown', dismiss);
    return () => document.removeEventListener('pointerdown', dismiss);
  }, []);

  useEffect(() => {
    let live = true;
    workspaceLoaded.current = false;
    Promise.all([
      window.canopy.connections(),
      window.canopy.loadWorkspace(),
      window.canopy.demoMode(),
      window.canopy.demoTimeScale(),
    ])
      .then(async ([nextConnections, saved, isDemo, timeScale]) => {
        if (!live) return;
        demoTimeScale.current = timeScale;
        setDemoMode(isDemo);
        document.title = isDemo ? 'Canopy Electron — Demo' : 'Canopy Electron';
        setConnections(nextConnections);
        // Remove the retired demo without dropping Jira tabs if a keyring is locked.
        const hasDemo = nextConnections.some(
          (connection) => connection.id === 'demo',
        );
        const tabs = (saved?.tabs ?? []).filter(
          (tab) => tab.connectionId !== 'demo' || hasDemo,
        );
        setWorkspace(
          migrateViews(
            saved
              ? {
                  ...EMPTY_WORKSPACE,
                  ...saved,
                  savedViews:
                    saved.savedViews ??
                    starterViews().map((view) => ({
                      ...view,
                      connectionIds: nextConnections.map(
                        (connection) => connection.id,
                      ),
                    })),
                  tabs,
                  pinnedRoots: saved.pinnedRoots?.filter(
                    (root) => root.connectionId !== 'demo' || hasDemo,
                  ),
                  recentRoots: saved.recentRoots?.filter(
                    (root) => root.connectionId !== 'demo' || hasDemo,
                  ),
                  closedTabs: saved.closedTabs?.filter(
                    (root) => root.connectionId !== 'demo' || hasDemo,
                  ),
                  activeTabId: tabs.some((tab) => tab.id === saved.activeTabId)
                    ? saved.activeTabId
                    : (tabs[0]?.id ?? null),
                  shortcuts: { ...PLATFORM_SHORTCUTS, ...saved.shortcuts },
                }
              : {
                  ...EMPTY_WORKSPACE,
                  reading: { ...DEFAULT_READING },
                  savedViews: starterViews().map((view) => ({
                    ...view,
                    connectionIds: nextConnections.map(
                      (connection) => connection.id,
                    ),
                  })),
                },
          ),
        );
        await window.canopy.workspaceInitialized(null);
        if (!live) return;
        workspaceLoaded.current = true;
        setWorkspaceLoadError(null);
        setHandoffHydrated(true);
      })
      .catch((error) => {
        if (!live) return;
        workspaceLoaded.current = false;
        const message =
          workspaceError(error).trim() || 'The workspace could not load.';
        setDialog('recovery');
        setWorkspaceLoadError(message);
        setErrors((value) => ({ ...value, app: message }));
        void window.canopy.workspaceInitialized(message).catch(() => {});
      })
      .finally(() => live && setReady(true));
    return () => {
      live = false;
    };
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme =
      appearancePreview?.theme ?? workspace.theme;
    document.documentElement.dataset.palette =
      appearancePreview?.palette ?? workspace.palette ?? 'default';
  }, [workspace.theme, workspace.palette, appearancePreview]);

  const saveWorkspace = useCallback(
    (
      value: Workspace,
      transferFlush = false,
      closeAttempt?: number,
      explicitFlush = false,
    ) => {
      if (demoResetting.current) return Promise.resolve();
      const allowed = () => {
        if (!workspaceLoaded.current)
          throw new Error(
            'Workspace has not loaded; the existing workspace was preserved.',
          );
        if (workspaceTransferBusy.current && !transferFlush)
          throw new Error(
            'Workspace transfer is in progress; wait for reload.',
          );
      };
      try {
        if (
          workspaceClose.current.paused &&
          closeAttempt !== workspaceClose.current.owner
        )
          workspaceClose.current.assertWritable();
        allowed();
      } catch (error) {
        return Promise.reject(error);
      }
      const save = pendingWorkspaceSave.current
        .catch(() => {})
        .then(() => {
          allowed();
          if (closeAttempt !== undefined)
            workspaceClose.current.assertOwner(closeAttempt);
          if (!demoResetting.current)
            return window.canopy.saveWorkspace(
              withScrollPositions(value, scrollPositions.current),
              closeAttempt ?? workspaceClose.current.owner,
              explicitFlush,
              transferFlush,
            );
        });
      pendingWorkspaceSave.current = save;
      return save;
    },
    [],
  );

  useEffect(() => {
    if (!ready || !workspaceLoaded.current || workspaceClose.current.paused)
      return;
    const timer = window.setTimeout(() => {
      workspaceSaveTimer.current = null;
      if (workspaceTransferBusy.current || workspaceClose.current.paused)
        return;
      void saveWorkspace(workspace).catch((error) => {
        setErrors((value) => ({
          ...value,
          workspace: `Couldn’t save workspace: ${workspaceError(error)}`,
        }));
      });
    }, 180);
    workspaceSaveTimer.current = timer;
    return () => {
      window.clearTimeout(timer);
      if (workspaceSaveTimer.current === timer)
        workspaceSaveTimer.current = null;
    };
  }, [workspace, ready, saveWorkspace]);

  const reloadTransferredWorkspace = useCallback(() => {
    if (workspaceClose.current.paused) return Promise.resolve();
    return (workspaceTransferReload.current ??= Promise.resolve()
      .then(() => {
        if (workspaceClose.current.paused) {
          workspaceTransferReload.current = undefined;
          return;
        }
        return window.canopy.reloadWorkspace();
      })
      .catch(async (error) => {
        await window.canopy.workspaceReloadFailed().catch(() => {});
        workspaceTransferReload.current = undefined;
        throw new WorkspaceTransferReloadError(
          'Workspace transferred, but reload failed. Restart Canopy Electron before editing.',
          { cause: error },
        );
      }));
  }, []);

  useLayoutEffect(() => {
    if (!ready) return;
    const unsubscribe = window.canopy.onWorkspaceFlush(
      async (closeAttempt) => {
        try {
          if (closeAttempt !== undefined) {
            workspaceClose.current.pause(closeAttempt, document, () => {
              flushSync(() => storeWorkspace((current) => ({ ...current })));
            });
            clearTimeout(scrollSaveTimer.current);
            await workspaceClose.current.drain();
            workspaceClose.current.assertOwner(closeAttempt);
          }
          if (!workspaceLoaded.current) {
            setErrors((value) => ({
              ...value,
              workspace:
                'Couldn’t save workspace: Workspace has not loaded; the existing workspace was preserved.',
            }));
            return {
              initializationError: `Workspace could not load: ${workspaceLoadError ?? 'Initialization did not finish.'}`,
            };
          }
          // A change made while an earlier write is in flight must also persist.
          let saved: Workspace;
          do {
            if (workspaceTransferBusy.current) {
              if (workspaceTransferCommitted.current) return;
              throw new Error(
                'Workspace transfer is in progress; wait for reload.',
              );
            }
            if (workspaceSaveTimer.current !== null) {
              window.clearTimeout(workspaceSaveTimer.current);
              workspaceSaveTimer.current = null;
            }
            if (closeAttempt !== undefined)
              workspaceClose.current.assertOwner(closeAttempt);
            saved = workspaceRef.current;
            await saveWorkspace(saved, false, closeAttempt, true);
            if (closeAttempt !== undefined)
              workspaceClose.current.assertOwner(closeAttempt);
          } while (
            workspaceTransferBusy.current ||
            workspaceRef.current !== saved
          );
        } catch (error) {
          if (
            closeAttempt === undefined ||
            workspaceClose.current.owner === closeAttempt
          )
            setErrors((value) => ({
              ...value,
              workspace: `Couldn’t save workspace: ${workspaceError(error)}`,
            }));
          throw error;
        }
      },
      (closeAttempt) => {
        if (workspaceClose.current.owner !== closeAttempt) return;
        workspaceClose.current.release(closeAttempt);
        storeWorkspace((current) => ({ ...current }));
        if (workspaceTransferCommitted.current)
          void reloadTransferredWorkspace().catch((error) =>
            setErrors((value) => ({
              ...value,
              workspace: workspaceError(error),
            })),
          );
      },
    );
    return () => {
      unsubscribe();
      if (workspaceClose.current.owner !== undefined)
        workspaceClose.current.release(workspaceClose.current.owner);
    };
  }, [ready, saveWorkspace, reloadTransferredWorkspace]);

  const cancelledTrees = useRef(new Set<string>());
  const treeRequests = useRef(new Map<string, { id: string; epoch: number }>());
  const treeMounted = useRef(true);
  useEffect(() => {
    treeMounted.current = true;
    const unsubscribe = window.canopy.onTreeProgress((requestId, next) => {
      for (const [root, request] of treeRequests.current) {
        if (request.id !== requestId) continue;
        for (const target of tabsRef.current.filter(
          (tab) => refreshRootKey(tab) === root,
        )) {
          if (refreshBlocked.current(target.connectionId)) continue;
          // Refreshes retain the last cached tree until the final response.
          if (
            !snapshotsRef.current[target.id] ||
            snapshotsRef.current[target.id].incomplete?.reason ===
              'Loading more issues…'
          )
            mutations.receive(target, next, request.epoch);
        }
      }
    });
    const dispose = () => {
      if (!treeMounted.current) return;
      treeMounted.current = false;
      unsubscribe();
      rootRefreshes.current.clear();
      for (const [root, request] of treeRequests.current) {
        const [connectionId] = JSON.parse(root);
        void window.canopy.cancelTree(connectionId, request.id);
      }
      treeRequests.current.clear();
    };
    window.addEventListener('beforeunload', dispose);
    return () => {
      window.removeEventListener('beforeunload', dispose);
      dispose();
    };
  }, [mutations]);
  const cancelTree = useCallback((tab: TabState) => {
    const root = refreshRootKey(tab);
    cancelledTrees.current.add(root);
    rootRefreshes.current.invalidateQueued(root);
    const request = treeRequests.current.get(root);
    if (request) void window.canopy.cancelTree(tab.connectionId, request.id);
  }, []);

  const refreshTab = useCallback(
    async (
      tab: TabState,
      quiet = false,
      explicit = false,
      userRequested = false,
      retryCancelled = false,
    ) => {
      if (!tabsRef.current.some((item) => item.id === tab.id)) return;
      if (userRequested) manualRelationshipRefreshes.current.add(tab.id);
      const userQueued = userRequested && refreshAnnouncements.request(tab.id);
      explicit ||= forcedRefreshes.current.has(tab.id);
      if (retryCancelled) cancelledTrees.current.delete(refreshRootKey(tab));
      if (cancelledTrees.current.has(refreshRootKey(tab))) return;
      if (
        mutations.isEvicted(tab.id) &&
        !explicit &&
        activeIdRef.current !== tab.id &&
        !activeViewSourceIdsRef.current.includes(tab.id)
      )
        return;
      if (
        (!navigator.onLine && !demoMode) ||
        refreshBlocked.current(tab.connectionId)
      ) {
        if (explicit) forcedRefreshes.current.add(tab.id);
        deferredRefreshes.current.add(tab.id);
        return;
      }
      if ((cooldowns.current[tab.connectionId] ?? 0) > Date.now()) return;
      if (!refreshSchedule.current.begin(tab.id, Date.now(), explicit)) {
        if (
          userQueued ||
          (explicit && !runningExplicitRefreshes.current.has(tab.id))
        ) {
          forcedRefreshes.current.add(tab.id);
          deferredRefreshes.current.add(tab.id);
        }
        return;
      }
      const epoch = mutations.beginRefresh();
      const rootKey = refreshRootKey(tab);
      const load = rootRefreshes.current.load(
        rootKey,
        explicit,
        !snapshotsRef.current[tab.id],
        () => {
          if (
            !treeMounted.current ||
            cancelledTrees.current.has(rootKey) ||
            !tabsRef.current.some((item) => refreshRootKey(item) === rootKey)
          )
            throw new Error('Tree request cancelled before dispatch.');
          const id = crypto.randomUUID();
          treeRequests.current.set(rootKey, { id, epoch });
          return window.canopy
            .tree(tab.connectionId, tab.rootKey, id)
            .finally(() => {
              if (treeRequests.current.get(rootKey)?.id === id)
                treeRequests.current.delete(rootKey);
            });
        },
      );
      if ('due' in load) {
        mutations.endRefresh(epoch);
        refreshSchedule.current.defer(tab.id, load.due);
        return;
      }
      const manualRelationships = manualRelationshipRefreshes.current.delete(
        tab.id,
      );
      deferredRefreshes.current.delete(tab.id);
      forcedRefreshes.current.delete(tab.id);
      const sequence = (refreshSequences.current[tab.id] ?? 0) + 1;
      refreshSequences.current[tab.id] = sequence;
      if (explicit) runningExplicitRefreshes.current.set(tab.id, sequence);
      const announcement = refreshAnnouncements.begin(
        tab.id,
        tab.rootKey,
        mutations.confirmedSnapshot(tab.id) ?? snapshotsRef.current[tab.id],
      );
      if (
        workspaceRef.current.activeTabId === tab.id &&
        !workspaceRef.current.activeSavedViewId &&
        document.activeElement
          ?.closest('[data-tree-recovery]')
          ?.getAttribute('data-tree-recovery') === tab.id
      )
        refreshButtonRef.current?.focus({ preventScroll: true });
      const setter = quiet ? setRefreshing : setLoading;
      setter((current) => new Set(current).add(tab.id));
      try {
        const next = await load.promise;
        if (next.incomplete) {
          const status = await window.canopy
            .syncStatus(tab.connectionId)
            .catch(() => null);
          if (status?.retryAt) {
            cooldowns.current[tab.connectionId] = status.retryAt;
            setCooldownTimes({ ...cooldowns.current });
          }
        }
        const targets = load.started
          ? tabsRef.current.filter((item) => refreshRootKey(item) === rootKey)
          : [tab];
        if (
          rootRefreshes.current.isCurrent(rootKey, load.generation) &&
          !refreshBlocked.current(tab.connectionId) &&
          !next.incomplete &&
          connectionsRef.current.find((item) => item.id === tab.connectionId)
            ?.provider === 'jira' &&
          targets.some(
            (target) =>
              !target.id.startsWith('saved-view:') &&
              rootView(workspaceRef.current, target)
                .assumeMatchingStatusTransitions,
          )
        )
          await pickers.prime(tab.connectionId, tab.rootKey, next.issues);
        const delivered = new Set<string>();
        if (
          rootRefreshes.current.isCurrent(rootKey, load.generation) &&
          !refreshBlocked.current(tab.connectionId)
        ) {
          for (const target of targets) {
            if (
              !tabsRef.current.some((item) => item.id === target.id) ||
              (target.id === tab.id &&
                refreshSequences.current[tab.id] !== sequence)
            )
              continue;
            const previous =
              mutations.confirmedSnapshot(target.id) ??
              snapshotsRef.current[target.id];
            mutations.receive(target, next, epoch);
            const confirmed = mutations.confirmedSnapshot(target.id) ?? next;
            if (manualRelationships)
              invalidateRelationships(
                target.connectionId,
                [
                  ...new Set(
                    [...confirmed.issues, ...(previous?.issues ?? [])].map(
                      (issue) => issue.key,
                    ),
                  ),
                ],
                new Set(),
              );
            if (target.id !== tab.id)
              refreshAnnouncements.receive(
                target.id,
                mutations.confirmedSnapshot(target.id) ?? next,
                previous,
                announcement.scope,
              );
            delivered.add(target.id);
          }
          if (delivered.size) {
            const confirmed =
              mutations.confirmedSnapshot(delivered.values().next().value!) ??
              next;
            if (mutations.confirmedSnapshot(delivered.values().next().value!))
              rootRefreshes.current.replaceSnapshot(rootKey, confirmed);
            setWorkspace((current) => {
              const seenKey = seenRootKey(tab.connectionId, tab.rootKey);
              return {
                ...current,
                seenRoots: boundRoots(
                  {
                    ...current.seenRoots,
                    [seenKey]: seedOrExtend(
                      current.seenRoots?.[seenKey],
                      confirmed,
                    ),
                  },
                  current.seenRoots ?? {},
                ),
              };
            });
          }
        } else if (refreshSequences.current[tab.id] === sequence) {
          if (
            manualRelationships &&
            rootRefreshes.current.isCurrent(rootKey, load.generation) &&
            refreshBlocked.current(tab.connectionId) &&
            tabsRef.current.some(
              (item) => item.id === tab.id && refreshRootKey(item) === rootKey,
            )
          )
            manualRelationshipRefreshes.current.add(tab.id);
          deferredRefreshes.current.add(tab.id);
          if (rootRefreshes.current.isCurrent(rootKey, load.generation))
            rootRefreshes.current.releaseSnapshot(rootKey);
        } else {
          if (rootRefreshes.current.isCurrent(rootKey, load.generation))
            rootRefreshes.current.releaseSnapshot(rootKey);
        }
        if (!delivered.size) return;
        if (delivered.has(tab.id))
          refreshAnnouncements.complete(
            announcement,
            mutations.confirmedSnapshot(tab.id) ?? next,
          );
        setConnectionErrors((current) => {
          const copy = new Set(current);
          for (const id of delivered) copy.delete(id);
          return copy;
        });
        setErrors((current) => {
          const copy = { ...current };
          for (const id of delivered) delete copy[id];
          return copy;
        });
      } catch (error) {
        if (
          refreshSequences.current[tab.id] !== sequence ||
          !rootRefreshes.current.isCurrent(rootKey, load.generation)
        )
          return;
        const status = await window.canopy
          .syncStatus(tab.connectionId)
          .catch(() => null);
        if (
          refreshSequences.current[tab.id] !== sequence ||
          !rootRefreshes.current.isCurrent(rootKey, load.generation) ||
          !tabsRef.current.some((item) => item.id === tab.id) ||
          refreshBlocked.current(tab.connectionId)
        )
          return;
        if (status?.retryAt) {
          cooldowns.current[tab.connectionId] = status.retryAt;
          setCooldownTimes({ ...cooldowns.current });
        }
        const message = treeRefreshError(error);
        refreshAnnouncements.fail(announcement, tab.rootKey, message);
        setConnectionErrors((current) => new Set(current).add(tab.id));
        setErrors((current) => ({
          ...current,
          [tab.id]: message,
        }));
      } finally {
        refreshAnnouncements.end(announcement);
        mutations.endRefresh(epoch);
        if (runningExplicitRefreshes.current.get(tab.id) === sequence)
          runningExplicitRefreshes.current.delete(tab.id);
        if (refreshSequences.current[tab.id] === sequence) {
          refreshSchedule.current.finish(tab.id, Date.now());
          setter((current) => {
            const copy = new Set(current);
            copy.delete(tab.id);
            return copy;
          });
        }
      }
    },
    [demoMode, invalidateRelationships],
  );

  const finishWorkflowReturn = useCallback(() => {
    const pending = workflowReturn.current;
    if (!pending?.opened || !pending.returned) return false;
    workflowReturn.current = null;
    const tab = tabsRef.current.find(
      (tab) =>
        tab.id === pending.tabId && tab.connectionId === pending.connectionId,
    );
    if (!tab) return false;
    pickers.revalidateStatus(pending.connectionId, pending.key);
    void window.canopy
      .invalidateChoices(pending.connectionId, pending.key)
      .catch((error) => {
        if (
          !tabsRef.current.some(
            (item) =>
              item.id === tab.id && item.connectionId === tab.connectionId,
          )
        )
          return;
        setErrors((current) => ({
          ...current,
          app: `Couldn’t refresh issue choices: ${String(error)}`,
        }));
      });
    // Enqueue before attempting: an older in-flight response cannot consume this return.
    deferredRefreshes.current.add(tab.id);
    forcedRefreshes.current.add(tab.id);
    void refreshTab(tab, true, true);
    return true;
  }, [pickers, refreshTab]);

  useEffect(() => {
    if (!ready) return;
    rootRefreshes.current.retain(allRefreshTabs.map(refreshRootKey));
    const activated = refreshSchedule.current.sync(
      allRefreshTabs.map((tab) => tab.id),
      foreground
        ? activeSavedView
          ? allRefreshTabs
              .filter((tab) =>
                savedSources.some((source) => sameRoot(source, tab)),
              )
              .map((tab) => tab.id)
          : workspace.activeTabId
        : null,
      Date.now(),
    );
    for (const tab of [...allRefreshTabs].sort(
      (a, b) =>
        Number(b.id === workspace.activeTabId) -
        Number(a.id === workspace.activeTabId),
    )) {
      if (!snapshots[tab.id] && !attemptedLoads.current.has(tab.id)) {
        attemptedLoads.current.add(tab.id);
        void refreshTab(tab);
      } else if (activated.includes(tab.id)) {
        void refreshTab(tab, true);
      }
    }
  }, [
    ready,
    workspace.tabs,
    workspace.activeTabId,
    allRefreshTabs,
    activeSavedView?.id,
    savedSources,
    foreground,
    snapshots,
    refreshTab,
  ]);

  useEffect(() => {
    if (!ready) return;
    const tick = () => {
      const now = Date.now();
      const recovered = new Set<string>();
      for (const [id, retryAt] of Object.entries(cooldowns.current)) {
        if (retryAt <= now) {
          delete cooldowns.current[id];
          recovered.add(id);
        }
      }
      if (
        Object.keys(cooldowns.current).length ||
        recovered.size ||
        workspaceRef.current.triage?.items.some(
          (item) => item.snoozedUntil !== undefined && item.snoozedUntil <= now,
        ) ||
        workspaceRef.current.triage?.history.some(
          (item) => item.at < now - 90 * 24 * 60 * 60 * 1000,
        )
      )
        setSyncNow(now);
      if (recovered.size) setCooldownTimes({ ...cooldowns.current });
      if (!navigator.onLine && !demoMode) return;
      const due = new Set(refreshSchedule.current.due(Date.now()));
      for (const tab of [...tabsRef.current].sort(
        (a, b) =>
          Number(b.id === activeIdRef.current) -
          Number(a.id === activeIdRef.current),
      )) {
        const activeRecovery =
          tab.id === activeIdRef.current && recovered.has(tab.connectionId);
        if (
          due.has(tab.id) ||
          deferredRefreshes.current.has(tab.id) ||
          activeRecovery
        )
          void refreshTab(tab, true, activeRecovery);
      }
    };
    const timer = window.setInterval(tick, 1000);
    const refreshActive = () => {
      for (const tab of tabsRef.current.filter((item) =>
        activeViewSourceIdsRef.current.length
          ? activeViewSourceIdsRef.current.includes(item.id)
          : item.id === activeIdRef.current,
      ))
        void refreshTab(tab, true);
    };
    const visibility = () => {
      const visible =
        document.visibilityState === 'visible' && document.hasFocus();
      setForeground(visible);
      const pending = workflowReturn.current;
      if (pending) {
        if (!visible) pending.left = true;
        else if (pending.left) pending.returned = true;
      }
      if (visible && !finishWorkflowReturn()) refreshActive();
    };
    const blur = () => {
      if (workflowReturn.current) workflowReturn.current.left = true;
      setForeground(false);
    };
    const connectivity = () => {
      setOnline(navigator.onLine);
      if (navigator.onLine) refreshActive();
    };
    window.addEventListener('focus', visibility);
    window.addEventListener('blur', blur);
    document.addEventListener('visibilitychange', visibility);
    window.addEventListener('online', connectivity);
    window.addEventListener('offline', connectivity);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener('focus', visibility);
      window.removeEventListener('blur', blur);
      document.removeEventListener('visibilitychange', visibility);
      window.removeEventListener('online', connectivity);
      window.removeEventListener('offline', connectivity);
    };
  }, [ready, refreshTab, finishWorkflowReturn, demoMode]);

  useEffect(() => {
    for (const tab of allRefreshTabs) {
      if (deferredRefreshes.current.has(tab.id)) void refreshTab(tab, true);
    }
  }, [editor, saving, online, allRefreshTabs, refreshTab]);

  const restoreScroll = useCallback((tab: TabState) => {
    if (workspaceClose.current.blocked) return false;
    const element = scrollRef.current;
    if (!element) return false;
    const savedTop = scrollPositions.current.get(tab.id) ?? tab.scrollTop;
    element.scrollTop = savedTop;
    const scrollTop = element.scrollTop;
    if (scrollTop === savedTop) return true;
    scrollPositions.current.set(tab.id, scrollTop);
    // Chromium can clamp without emitting another scroll event after a layout
    // restoration. Save the actual offset even while native events are guarded.
    setWorkspace((current) => {
      if (
        current.activeTabId !== tab.id ||
        current.tabs.find((item) => item.id === tab.id)?.scrollTop !==
          tab.scrollTop
      )
        return current;
      return {
        ...current,
        tabs: current.tabs.map((item) =>
          item.id === tab.id ? { ...item, scrollTop } : item,
        ),
      };
    });
    return true;
  }, []);

  useLayoutEffect(() => {
    if (
      activeTab &&
      snapshot &&
      !restoreScroll(activeTab) &&
      workspaceClose.current.blocked
    )
      pendingScrollRestore.current = activeTab.id;
  }, [snapshot, restoreScroll]);

  useEffect(() => {
    if (
      !activeTab ||
      !snapshot ||
      !scrollRef.current ||
      pendingScrollRestore.current !== activeTab.id
    )
      return;
    if (restoreScroll(activeTab)) pendingScrollRestore.current = null;
  }, [activeTab, Boolean(snapshot), restoreScroll, workspace]);

  const updateTab = useCallback((tabId: string, patch: Partial<TabState>) => {
    if (workspaceClose.current.blocked) return;
    if (patch.scrollTop !== undefined) scrollPositions.current.delete(tabId);
    setWorkspace((current) => {
      const tab = current.tabs.find((tab) => tab.id === tabId);
      const next =
        tab && ('hideDone' in patch || 'filters' in patch)
          ? setRootView(current, tab, {
              ...('hideDone' in patch ? { hideDone: patch.hideDone } : {}),
              ...('filters' in patch ? { filters: patch.filters ?? {} } : {}),
            })
          : current;
      return {
        ...next,
        tabs: next.tabs.map((tab) =>
          tab.id === tabId ? { ...tab, ...patch } : tab,
        ),
      };
    });
  }, []);

  const navigate = useCallback((tab: TabState, restoring = false) => {
    if (workspaceClose.current.blocked) return;
    setInboxOpen(false);
    const current = workspaceRef.current;
    const from = current.tabs.find((item) => item.id === current.activeTabId);
    if (!restoring) setHistory(visit(historyRef.current, from, tab));
    pendingScrollRestore.current =
      current.tabs.find((item) => sameRoot(item, tab))?.id ?? tab.id;
    if (restoring) scrollPositions.current.delete(pendingScrollRestore.current);
    setWorkspace((value) => ({
      ...activateTab(value, tab, restoring),
      activeSavedViewId: null,
    }));
  }, []);

  const selectTab = useCallback(
    (id: string) => {
      const tab = workspaceRef.current.tabs.find((item) => item.id === id);
      if (tab) navigate(tab);
    },
    [navigate],
  );

  const openTab = useCallback(
    (connectionId: string, rootKey: string, focus = false) => {
      const key =
        connections.find((item) => item.id === connectionId)?.provider ===
        'github'
          ? rootKey.toLowerCase()
          : rootKey.toUpperCase();
      const existing = workspaceRef.current.tabs.find(
        (tab) => tab.connectionId === connectionId && tab.rootKey === key,
      );
      const tab = existing ?? {
        id:
          globalThis.crypto?.randomUUID?.() ?? `${Date.now()}-${Math.random()}`,
        connectionId,
        rootKey: key,
        expanded: [key],
        hideDone: rootView(workspaceRef.current, {
          connectionId,
          rootKey: key,
        }).hideDone,
        filters: rootView(workspaceRef.current, {
          connectionId,
          rootKey: key,
        }).filters,
        scrollTop: 0,
      };
      if (focus)
        pendingTabFocus.current = {
          tabId: tab.id,
          origin: document.activeElement,
        };
      navigate(tab);
      setDialog(null);
    },
    [navigate, connections],
  );
  const openSavedResult = useCallback(
    (result: { issue: Issue; source: RootReference }) => {
      const current = workspaceRef.current;
      const existing = current.tabs.find((tab) => sameRoot(tab, result.source));
      const source = savedSources.find((item) => sameRoot(item, result.source));
      const snapshot = source ? viewSnapshots[source.id] : undefined;
      const expanded = snapshot
        ? ancestorPath(
            buildIssueTree(snapshot.issues, source!.rootKey),
            result.issue.key,
          ).map((node) => node.issue.key)
        : [result.source.rootKey];
      const savedRootView = rootView(current, result.source);
      const tab: TabState = existing ?? {
        id: crypto.randomUUID(),
        connectionId: result.source.connectionId,
        rootKey: result.source.rootKey,
        expanded: [],
        hideDone: savedRootView.hideDone,
        filters: savedRootView.filters,
        scrollTop: 0,
      };
      const next = {
        ...tab,
        selectedKey: result.issue.key,
        focusKey: undefined,
        expanded: [...new Set([...tab.expanded, ...expanded])],
      };
      navigate(next);
      navigationReveal.current = { tabId: next.id, key: result.issue.key };
      setReveal({ tabId: next.id, key: result.issue.key });
    },
    [navigate, savedSources, viewSnapshots],
  );

  const forgetTabs = useCallback(
    (ids: string[]) => {
      const removed = tabsRef.current.filter((tab) => ids.includes(tab.id));
      const survivors = tabsRef.current.filter((tab) => !ids.includes(tab.id));
      // A saved-view root remains owned when its real tab closes. Materialize
      // that consumer before releasing the tab or dispatching queued work.
      for (const source of sourceTabsRef.current)
        if (!survivors.some((tab) => sameRoot(tab, source)))
          survivors.push(source);
      tabsRef.current = survivors;
      for (const tab of removed) {
        const owners = survivors.filter((other) => sameRoot(other, tab));
        for (const owner of owners) mutations.adopt(owner, tab.id);
        if (!owners.length) {
          cancelTree(tab);
          rootRefreshes.current.forget(refreshRootKey(tab));
          cancelledTrees.current.delete(refreshRootKey(tab));
        }
      }
      for (const id of ids) {
        mutations.forget(id);
        displayedTrees.current.delete(id);
        attemptedLoads.current.delete(id);
        refreshSequences.current[id] = (refreshSequences.current[id] ?? 0) + 1;
        refreshSchedule.current.forget(id);
        deferredRefreshes.current.delete(id);
        forcedRefreshes.current.delete(id);
        manualRelationshipRefreshes.current.delete(id);
        runningExplicitRefreshes.current.delete(id);
        refreshAnnouncements.forget(id);
      }
      for (const setter of [setLoading, setRefreshing, setConnectionErrors])
        setter(
          (current) => new Set([...current].filter((id) => !ids.includes(id))),
        );
      setErrors((current) =>
        Object.fromEntries(
          Object.entries(current).filter(([id]) => !ids.includes(id)),
        ),
      );
    },
    [mutations, cancelTree],
  );

  useEffect(() => {
    const virtualTabs = new Map(
      allRefreshTabs
        .filter((tab) => tab.id.startsWith('saved-view:'))
        .map((tab) => [tab.id, tab] as const),
    );
    const removed = [...previousVirtualTabs.current.values()].filter(
      (tab) => !virtualTabs.has(tab.id),
    );
    previousVirtualTabs.current = virtualTabs;
    if (!removed.length) return;
    for (const tab of removed) {
      for (const owner of allRefreshTabs.filter((item) => sameRoot(item, tab)))
        mutations.adopt(owner, tab.id);
      if (
        !allRefreshTabs.some(
          (item) => refreshRootKey(item) === refreshRootKey(tab),
        )
      ) {
        cancelTree(tab);
        rootRefreshes.current.forget(refreshRootKey(tab));
      }
    }
    forgetTabs(removed.map((tab) => tab.id));
  }, [allRefreshTabs, forgetTabs, cancelTree, mutations]);

  const closeTabIds = useCallback(
    (ids: string[]) => {
      forgetTabs(ids);
      setQueries((current) =>
        Object.fromEntries(
          Object.entries(current).filter(([id]) => !ids.includes(id)),
        ),
      );
      setWorkspace((current) => closeTabs(current, ids));
      setTabMenu(null);
    },
    [forgetTabs],
  );
  const closeTab = useCallback(
    (id: string) => closeTabIds([id]),
    [closeTabIds],
  );
  const reopenClosedTab = useCallback(() => {
    const current = workspaceRef.current;
    const next = reopenTab(current);
    if (next === current) return;
    const tab = next.tabs.find((item) => item.id === next.activeTabId)!;
    setHistory(
      visit(
        historyRef.current,
        current.tabs.find((item) => item.id === current.activeTabId),
        tab,
      ),
    );
    pendingScrollRestore.current = tab.id;
    setWorkspace({ ...next, activeSavedViewId: null });
  }, []);
  const navigateHistory = useCallback(
    (direction: 'back' | 'forward') => {
      const current = workspaceRef.current;
      const result = travel(
        historyRef.current,
        current.tabs.find((item) => item.id === current.activeTabId),
        direction,
      );
      setHistory(result.history);
      if (result.tab) navigate(result.tab, true);
    },
    [navigate],
  );

  const selectRelativeTab = useCallback(
    (direction: -1 | 1) => {
      const current = workspaceRef.current;
      if (current.tabs.length < 2) return;
      const index = current.tabs.findIndex(
        (tab) => tab.id === current.activeTabId,
      );
      const tab =
        current.tabs[
          (index + direction + current.tabs.length) % current.tabs.length
        ];
      pendingTabFocus.current = {
        tabId: tab.id,
        origin: document.activeElement,
      };
      navigate(tab);
    },
    [navigate],
  );

  const selectTabAt = useCallback(
    (index: number) => {
      const tab = workspaceRef.current.tabs[index];
      if (tab) navigate(tab);
    },
    [navigate],
  );

  const undoFromButton = async (trigger: HTMLButtonElement) => {
    const tab = activeTab;
    if (!tab || undoState.busy) return;
    const ownedFocus = document.activeElement === trigger;
    try {
      await mutations.undo();
    } finally {
      if (ownedFocus)
        setUndoFocusRequest({
          trigger,
          tabId: tab.id,
          key: tab.selectedKey ?? tab.rootKey,
        });
    }
  };
  const restoreUndoFocus = () => {
    const request = undoFocusRequest;
    if (!request) return;
    setUndoFocusRequest(null);
    if (
      request.trigger.isConnected ||
      document.activeElement !== document.body ||
      dialog ||
      childParent ||
      workBrief ||
      workspaceRef.current.activeTabId !== request.tabId ||
      workspaceRef.current.activeSavedViewId
    )
      return;
    if (!restoreTreeFocus(request.key))
      refreshButtonRef.current?.focus({ preventScroll: true });
  };
  useLayoutEffect(restoreUndoFocus, [
    undoFocusRequest,
    dialog,
    childParent,
    workBrief,
  ]);

  useEffect(() => {
    if (!tabMenu) return;
    const close = () => setTabMenu(null);
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        close();
        document
          .querySelector<HTMLElement>(
            `[data-tab-id="${CSS.escape(tabMenu.id)}"]`,
          )
          ?.focus();
      }
    };
    window.addEventListener('pointerdown', close);
    window.addEventListener('keydown', escape);
    return () => {
      window.removeEventListener('pointerdown', close);
      window.removeEventListener('keydown', escape);
    };
  }, [tabMenu]);

  useEffect(() => {
    setWorkspace((current) => {
      let changed = false;
      const summaries = new Map<string, string>();
      for (const tab of current.tabs) {
        const summary = snapshots[tab.id]?.issues.find(
          (issue) => issue.key === tab.rootKey,
        )?.summary;
        if (summary !== undefined)
          summaries.set(`${tab.connectionId}:${tab.rootKey}`, summary);
      }
      const update = <T extends RootReference>(root: T): T => {
        const summary = summaries.get(`${root.connectionId}:${root.rootKey}`);
        if (summary === undefined || summary === root.summary) return root;
        changed = true;
        return { ...root, summary };
      };
      const next = {
        ...current,
        tabs: current.tabs.map(update),
        pinnedRoots: current.pinnedRoots?.map(update),
        recentRoots: current.recentRoots?.map(update),
      };
      return changed ? next : current;
    });
  }, [snapshots]);

  const openWorkflow = useCallback(
    async (key: string) => {
      if (!activeTab) return;
      const pending = {
        tabId: activeTab.id,
        connectionId: activeTab.connectionId,
        key,
        left: false,
        returned: false,
        opened: false,
      };
      workflowReturn.current = pending;
      setEditor(null);
      restoreTreeFocus(key);
      try {
        await window.canopy.openIssue(pending.connectionId, key);
        if (workflowReturn.current !== pending) return;
        if (
          !tabsRef.current.some(
            (tab) =>
              tab.id === pending.tabId &&
              tab.connectionId === pending.connectionId,
          )
        ) {
          workflowReturn.current = null;
          return;
        }
        pending.opened = true;
        setErrors((current) => {
          const copy = { ...current };
          delete copy.app;
          return copy;
        });
        finishWorkflowReturn();
      } catch (error) {
        if (workflowReturn.current !== pending) return;
        workflowReturn.current = null;
        if (
          !tabsRef.current.some(
            (tab) =>
              tab.id === pending.tabId &&
              tab.connectionId === pending.connectionId,
          )
        )
          return;
        setErrors((current) => ({
          ...current,
          app: `Couldn’t open ${key}: ${openIssueError(error)}`,
        }));
      }
    },
    [activeTab, restoreTreeFocus, finishWorkflowReturn],
  );

  const openExternal = useCallback(
    async (connectionId: string, key: string) => {
      try {
        await window.canopy.openIssue(connectionId, key);
        setErrors((current) => {
          const copy = { ...current };
          delete copy.app;
          return copy;
        });
      } catch (error) {
        setErrors((current) => ({
          ...current,
          app: `Couldn’t open ${key}: ${openIssueError(error)}`,
        }));
      }
    },
    [],
  );

  const copyIssueLink = useCallback(
    async (connectionId: string, key: string) => {
      try {
        await window.canopy.copyIssueLink(connectionId, key);
      } catch (error) {
        setErrors((current) => ({
          ...current,
          app: `Couldn’t copy link for ${key}: ${error instanceof Error ? error.message : String(error)}`,
        }));
      }
    },
    [],
  );

  const copyIssueText = useCallback(
    async (issue: Issue, action: 'key' | 'title' | 'key-summary') => {
      const value =
        action === 'key'
          ? issue.key
          : action === 'title'
            ? issue.summary
            : issueKeyAndSummary(issue);
      try {
        await window.canopy.copyText(value);
      } catch (error) {
        setErrors((current) => ({
          ...current,
          app: `Couldn’t copy ${action}: ${error instanceof Error ? error.message : String(error)}`,
        }));
      }
    },
    [],
  );

  const expandAll = useCallback(
    (expanded: boolean, includeLinks = false) => {
      if (!activeTab || !snapshot || filtering) return;
      const root = buildIssueTree(snapshot.issues, snapshot.rootKey);
      const focused = findNode(root, activeTab.focusKey) ?? root;
      const keys = expansionKeys(focused);
      const nodes = [
        ...indexTree(filterTree(focused, '', {}, activeTab.hideDone)).values(),
      ];
      const branches = nodes
        .filter((node) => node.children.length > 0)
        .map((node) => node.issue.key);
      const linked = nodes
        .filter((node) => node.issue.links.length > 0)
        .map((node) => node.issue.key);
      const scope = new Set(keys);
      const oldLinks = activeTab.linkedExpanded ?? [];
      const fullyExpanded =
        branches.every((key) => activeTab.expanded.includes(key)) &&
        linked.length > 0 &&
        linked.every((key) => oldLinks.includes(key));
      updateTab(activeTab.id, {
        expanded: expanded
          ? [...new Set([...activeTab.expanded, ...keys])]
          : fullyExpanded && !includeLinks
            ? activeTab.expanded
            : activeTab.expanded.filter((key) => !scope.has(key)),
        linkedExpanded: expanded
          ? includeLinks
            ? [...new Set([...oldLinks, ...linked])]
            : oldLinks
          : oldLinks.filter((key) => !scope.has(key)),
      });
    },
    [activeTab, snapshot, updateTab, filtering],
  );
  const expandDepth = (depth: number, branch = false) => {
    if (!activeTab || !snapshot || filtering) return;
    const root = buildIssueTree(snapshot.issues, snapshot.rootKey);
    const target =
      findNode(root, branch ? activeTab.selectedKey : activeTab.focusKey) ??
      root;
    const scope = new Set(expansionKeys(target));
    updateTab(activeTab.id, {
      expanded: [
        ...activeTab.expanded.filter((key) => !scope.has(key)),
        ...expansionKeys(target, depth),
      ],
    });
  };
  const revealSelection = () => {
    if (!activeTab?.selectedKey || !snapshot) return;
    const root = buildIssueTree(snapshot.issues, snapshot.rootKey);
    const path = ancestorPath(root, activeTab.selectedKey);
    if (!path.length) return;
    updateTab(activeTab.id, {
      focusKey: undefined,
      expanded: filtering
        ? activeTab.expanded
        : [
            ...new Set([
              ...activeTab.expanded,
              ...path.map((node) => node.issue.key),
            ]),
          ],
    });
    setReveal({ tabId: activeTab.id, key: activeTab.selectedKey });
  };

  const commands = useMemo(
    () => [
      {
        id: 'findInTree',
        label: 'Find in tree',
        icon: Search,
        run: () => {
          searchRef.current?.focus();
          searchRef.current?.select();
        },
      },
      {
        id: 'expandLinked',
        label: 'Expand hierarchy and linked issues',
        icon: ChevronsUpDown,
        run: () => expandAll(true, true),
      },
      {
        id: 'collapseLinked',
        label: 'Collapse hierarchy and linked issues',
        icon: ChevronsDownUp,
        run: () => expandAll(false, true),
      },
      {
        id: 'quickOpen',
        label: 'Open issue…',
        icon: Search,
        run: () => setDialog('open'),
      },
      {
        id: 'refresh',
        label: 'Refresh current tree',
        icon: RefreshCw,
        run: () =>
          activeTab && void refreshTab(activeTab, true, true, true, true),
      },
      {
        id: 'expandAll',
        label: 'Expand all issues',
        icon: ChevronsUpDown,
        run: () => expandAll(true),
      },
      {
        id: 'collapseAll',
        label: 'Collapse all issues',
        icon: ChevronsDownUp,
        run: () => expandAll(false),
      },
      {
        id: 'support',
        label: 'About & Support',
        icon: Info,
        run: () => showSupport(),
      },
      {
        id: 'shortcuts',
        label: 'Keyboard shortcuts',
        icon: Keyboard,
        run: () => setDialog('shortcuts'),
      },
    ],
    [activeTab, expandAll, refreshTab, showSupport],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (workspaceClose.current.paused) {
        event.preventDefault();
        return;
      }
      if (event.defaultPrevented) return;
      if (workspaceTransferBusy.current) {
        event.preventDefault();
        return;
      }
      if (workBrief || dialog === 'recovery') return;
      const command = Object.keys(workspace.shortcuts).find((id) =>
        matchesShortcut(event, workspace.shortcuts[id]),
      );
      if (
        !dialog &&
        !editor &&
        !(
          event.target instanceof Element &&
          event.target.closest(
            'input, textarea, select, [contenteditable]:not([contenteditable="false"])',
          )
        ) &&
        !event.shiftKey &&
        ((event.altKey &&
          !event.metaKey &&
          !event.ctrlKey &&
          ['ArrowLeft', 'ArrowRight'].includes(event.key)) ||
          (/mac/i.test(navigator.platform) &&
            event.metaKey &&
            !event.ctrlKey &&
            !event.altKey &&
            ['[', ']'].includes(event.key)))
      ) {
        event.preventDefault();
        navigateHistory(
          ['ArrowLeft', '['].includes(event.key) ? 'back' : 'forward',
        );
        return;
      }
      if (!command) return;
      if (appearanceSaving.current) {
        event.preventDefault();
        return;
      }
      if (command === 'commandPalette') {
        event.preventDefault();
        setDialog('commands');
      } else if (command === 'quickOpen' || command === 'newTab') {
        event.preventDefault();
        setDialog('open');
      } else if (command === 'closeTab' && activeTab) {
        event.preventDefault();
        closeTab(activeTab.id);
      } else if (command === 'reopenTab') {
        event.preventDefault();
        reopenClosedTab();
      } else if (command === 'nextTab' || command === 'previousTab') {
        event.preventDefault();
        if (!dialog && !childParent)
          selectRelativeTab(command === 'nextTab' ? 1 : -1);
      } else if (command === 'toggleSidebar') {
        event.preventDefault();
        setWorkspace((current) => ({
          ...current,
          sidebarCollapsed: !current.sidebarCollapsed,
        }));
      } else if (/^selectTab[1-9]$/.test(command)) {
        event.preventDefault();
        selectTabAt(Number(command.at(-1)) - 1);
      } else {
        const match = commands.find((item) => item.id === command);
        if (match) {
          event.preventDefault();
          match.run();
        }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [
    workspace.shortcuts,
    activeTab,
    closeTab,
    commands,
    selectRelativeTab,
    selectTabAt,
    reopenClosedTab,
    navigateHistory,
    dialog,
    workBrief,
    childParent,
    editor,
  ]);

  const loadOptions = useCallback(
    async (
      key: string,
      field: PickerField,
      query = '',
      more = false,
      refresh = false,
    ) => {
      if (activeTab)
        await pickers.load(
          activeTab.connectionId,
          key,
          field,
          query,
          more,
          refresh,
        );
    },
    [activeTab, pickers],
  );
  const beginEdit = useCallback(
    (key: string, field: EditField) => {
      if (!activeTab) return;
      editSession.current++;
      setEditor({
        tabId: activeTab.id,
        connectionId: activeTab.connectionId,
        key,
        field,
      });
      if (field !== 'summary')
        void pickers.open(
          activeTab.connectionId,
          key,
          field,
          activeTab.rootKey,
          activeConnection?.provider === 'jira' &&
            view.assumeMatchingStatusTransitions,
          snapshot?.issues.find((issue) => issue.key === key),
        );
    },
    [
      activeTab,
      activeConnection?.provider,
      view.assumeMatchingStatusTransitions,
      snapshot,
      pickers,
    ],
  );

  useEffect(() => {
    if (
      !editor ||
      editor.field === 'summary' ||
      editor.tabId !== activeTab?.id ||
      editor.connectionId !== activeTab.connectionId
    )
      return;
    const current = options[`${editor.connectionId}:${editor.key}`];
    const choices =
      editor.field === 'priority'
        ? current?.priorities
        : editor.field === 'assignee'
          ? current?.assignees
          : current?.transitions;
    if (current?.[editor.field] || choices !== undefined) return;
    void pickers.open(
      editor.connectionId,
      editor.key,
      editor.field,
      activeTab.rootKey,
      activeConnection?.provider === 'jira' &&
        view.assumeMatchingStatusTransitions,
      snapshot?.issues.find((issue) => issue.key === editor.key),
    );
  }, [
    editor,
    options,
    activeTab?.id,
    activeTab?.connectionId,
    activeTab?.rootKey,
    activeConnection?.provider,
    view.assumeMatchingStatusTransitions,
    snapshot,
    pickers,
  ]);

  useEffect(() => {
    if (!editor || editor.field === 'summary') return;
    const dismiss = (event: PointerEvent) => {
      const activeCell = document.querySelector('.field-cell.editing');
      if (activeCell && !activeCell.contains(event.target as Node))
        setEditor(null);
    };
    document.addEventListener('pointerdown', dismiss);
    return () => document.removeEventListener('pointerdown', dismiss);
  }, [editor]);

  const updateIssue = useCallback(
    async (key: string, patch: IssuePatch) => {
      if (!activeTab) return;
      const connectionId = activeTab.connectionId;
      const tabId = activeTab.id;
      const session = editSession.current;
      const field: EditField =
        patch.assigneeId !== undefined
          ? 'assignee'
          : patch.priorityId !== undefined
            ? 'priority'
            : patch.transitionId !== undefined
              ? 'status'
              : 'summary';
      if (
        patch.assigneeId &&
        !(await pickers.validate(connectionId, key, patch.assigneeId))
      )
        return;
      const updating = mutations.update(
        connectionId,
        key,
        patch,
        pickers.values[`${connectionId}:${key}`],
      );
      if (!workspaceClose.current.blocked)
        setEditor((current) =>
          current?.connectionId === connectionId && current.key === key
            ? null
            : current,
        );
      const success = await updating;
      if (success && field === 'status') pickers.invalidate(connectionId, key);
      if (!success && field !== 'summary') {
        pickers.rejected(connectionId, key, field);
        if (activeIdRef.current === tabId && editSession.current === session)
          setEditor(
            (current) => current ?? { tabId, connectionId, key, field },
          );
      }
    },
    [activeTab, mutations, pickers],
  );
  const transitionPath = useCallback(
    async (issue: Issue, path: StatusPath) => {
      if (!activeTab) return;
      const connectionId = activeTab.connectionId;
      setEditor(null);
      try {
        await mutations.transitionPath(
          connectionId,
          issue.key,
          issue.status,
          path,
        );
      } finally {
        pickers.revalidateStatus(connectionId, issue.key);
      }
    },
    [activeTab, mutations, pickers],
  );

  const rankBefore = useCallback(
    async (key: string, beforeKey: string) => {
      if (
        !activeTab ||
        !snapshot ||
        key === beforeKey ||
        !canRank(snapshot, view.sort, key)
      )
        return;
      await mutations.rank(activeTab.connectionId, key, beforeKey);
    },
    [activeTab, mutations, snapshot, view.sort],
  );

  useEffect(() => {
    const undo = (event: KeyboardEvent) => {
      if (
        event.defaultPrevented ||
        dialog ||
        workBrief ||
        childParent ||
        event.shiftKey ||
        event.altKey ||
        !(event.metaKey || event.ctrlKey) ||
        event.key.toLowerCase() !== 'z'
      )
        return;
      if (
        (event.target as HTMLElement).closest(
          'input,textarea,select,[contenteditable="true"]',
        )
      )
        return;
      if (!undoState.label) return;
      event.preventDefault();
      void mutations.undo();
    };
    window.addEventListener('keydown', undo);
    return () => window.removeEventListener('keydown', undo);
  }, [mutations, undoState.label, dialog, workBrief, childParent]);

  const keyboardRank = useCallback(
    (node: IssueNode, direction: -1 | 1) => {
      if (!snapshot || !canRank(snapshot, view.sort, node.issue.key)) return;
      const siblings = snapshot.issues.filter(
        (issue) => issue.parentKey === node.issue.parentKey,
      );
      const index = siblings.findIndex((issue) => issue.key === node.issue.key);
      if (direction < 0 && index > 0)
        void rankBefore(node.issue.key, siblings[index - 1].key);
      if (direction > 0 && index >= 0 && index < siblings.length - 1)
        void rankBefore(siblings[index + 1].key, node.issue.key);
    },
    [snapshot, rankBefore, view.sort],
  );

  const tree = useMemo(
    () => (snapshot ? buildIssueTree(snapshot.issues, snapshot.rootKey) : null),
    [snapshot],
  );
  const tasks = useMemo(
    () =>
      snapshot && nextTaskOpen
        ? nextTasks(
            snapshot,
            activeConnection?.provider ?? 'jira',
            nextTaskCriterion,
            activeTab ? currentUsers[activeTab.connectionId]?.id : undefined,
            activeTab ? Boolean(nextTaskMine[activeTab.id]) : false,
            priorityOrder,
            Object.fromEntries(
              snapshot.issues.flatMap((issue) => {
                const graph =
                  activeTab &&
                  relationshipGraphs[
                    relationshipIdentity(activeTab.connectionId, issue.key)
                  ];
                return graph ? [[issue.key, graph]] : [];
              }),
            ),
          )
        : [],
    [
      snapshot,
      nextTaskOpen,
      activeConnection?.provider,
      nextTaskCriterion,
      activeTab?.id,
      activeTab?.connectionId,
      currentUsers,
      nextTaskMine,
      priorityOrder,
      relationshipGraphs,
    ],
  );
  const jumpToTask = (key: string) => {
    if (!activeTab || !tree) return;
    const path = ancestorPath(tree, key);
    if (!path.length) return;
    updateTab(activeTab.id, {
      selectedKey: key,
      focusKey: undefined,
      expanded: [
        ...new Set([
          ...activeTab.expanded,
          ...path.map((node) => node.issue.key),
        ]),
      ],
    });
    setReveal({ tabId: activeTab.id, key });
  };
  const retainedKeys = useMemo(() => {
    const keys = new Set(
      [...saving]
        .filter(
          (key) => activeTab && key.startsWith(`${activeTab.connectionId}:`),
        )
        .map((key) => key.slice(activeTab!.connectionId.length + 1)),
    );
    if (editor?.connectionId === activeTab?.connectionId && editor)
      keys.add(editor.key);
    return keys;
  }, [saving, activeTab?.connectionId, editor?.connectionId, editor?.key]);
  const retainedPaths = useMemo(
    () =>
      new Set(
        [...retainedKeys].flatMap((key) =>
          ancestorPath(tree, key).map((node) => node.issue.key),
        ),
      ),
    [retainedKeys, tree],
  );
  const focusedTree = useMemo(
    () => findNode(tree, activeTab?.focusKey) ?? tree,
    [tree, activeTab?.focusKey],
  );
  const filteredTree = useMemo(
    () =>
      filterTree(
        focusedTree,
        query,
        activeTab?.filters ?? {},
        activeTab?.hideDone ?? false,
        activeTab ? currentUsers[activeTab.connectionId]?.id : undefined,
        reveal?.tabId === activeTab?.id ? reveal?.key : undefined,
        retainedKeys,
      ),
    [
      focusedTree,
      query,
      activeTab?.filters,
      activeTab?.hideDone,
      activeTab?.connectionId,
      activeTab?.id,
      currentUsers,
      reveal,
      retainedKeys,
    ],
  );
  const sortedTree = useMemo(
    () =>
      filteredTree
        ? sortIssueTree(filteredTree, view.sort, priorityOrder)
        : null,
    [filteredTree, view.sort, priorityOrder],
  );
  const shownTree = useMemo(
    () =>
      view.sort.column === 'rank'
        ? sortedTree
        : retainEditingOrder(
            sortedTree,
            activeTab ? displayedTrees.current.get(activeTab.id) : null,
            retainedPaths,
          ),
    [sortedTree, view.sort.column, activeTab?.id, retainedPaths],
  );
  useEffect(() => {
    if (activeTab) displayedTrees.current.set(activeTab.id, shownTree);
  });
  const expandedSet = useMemo(() => {
    const expanded = new Set(
      filtering ? expansionKeys(shownTree) : (activeTab?.expanded ?? []),
    );
    if (editor && editor.connectionId === activeTab?.connectionId)
      for (const node of ancestorPath(shownTree, editor.key))
        expanded.add(node.issue.key);
    return expanded;
  }, [
    filtering,
    shownTree,
    activeTab?.expanded,
    activeTab?.connectionId,
    editor?.connectionId,
    editor?.key,
  ]);
  const linkedSet = new Set(activeTab?.linkedExpanded ?? []);
  const counts = useMemo(() => treeCounts(tree), [tree]);
  const breadcrumb = ancestorPath(
    tree,
    activeTab?.selectedKey ?? activeTab?.focusKey,
  );
  useEffect(() => {
    if (
      !reveal ||
      reveal.tabId !== activeTab?.id ||
      reveal.key !== activeTab?.selectedKey ||
      editor ||
      reveal.preserveScroll
    )
      return;
    document
      .querySelector<HTMLElement>(
        `[data-tree-key="${reveal.key}"] > .issue-row`,
      )
      ?.scrollIntoView({ block: 'center' });
  }, [reveal, activeTab?.id, activeTab?.selectedKey, snapshot, editor]);
  useEffect(() => {
    // Only an explicit reveal request moves keyboard focus. Refresh preserves it.
    if (
      !reveal ||
      reveal === focusedReveal.current ||
      reveal.tabId !== activeTab?.id ||
      editor
    )
      return;
    const target = document.querySelector<HTMLElement>(
      `[data-tree-key="${reveal.key}"]`,
    );
    if (target) {
      target.focus({ preventScroll: true });
      focusedReveal.current = reveal;
    }
  }, [reveal, activeTab?.id, snapshot]);
  const flat = useMemo(
    () => flattenVisible(shownTree, expandedSet),
    [shownTree, expandedSet],
  );
  const visibleKeys = useMemo(
    () => new Set(flat.map((node) => node.issue.key)),
    [flat],
  );
  const selectedKeys =
    activeTab && multiSelection?.tabId === activeTab.id
      ? new Set(multiSelection.keys.filter((key) => visibleKeys.has(key)))
      : new Set<string>();
  const bulkIssues = useMemo(() => {
    if (!activeTab || !snapshot || multiSelection?.tabId !== activeTab.id)
      return [];
    const byKey = new Map(snapshot.issues.map((issue) => [issue.key, issue]));
    return multiSelection.keys
      .filter((key) => visibleKeys.has(key))
      .map((key) => byKey.get(key))
      .filter(
        (issue): issue is Issue =>
          Boolean(issue) && issue?.type !== 'Repository',
      );
  }, [activeTab?.id, snapshot, multiSelection, visibleKeys]);
  const selectMultiple = (key: string, range: boolean, toggle: boolean) => {
    if (!activeTab) return;
    const previous =
      multiSelection?.tabId === activeTab.id ? multiSelection : null;
    const anchor = previous?.anchor ?? activeTab.selectedKey ?? key;
    let keys: string[];
    if (range) {
      const start = flat.findIndex((node) => node.issue.key === anchor);
      const end = flat.findIndex((node) => node.issue.key === key);
      keys =
        start < 0 || end < 0
          ? [key]
          : flat
              .slice(Math.min(start, end), Math.max(start, end) + 1)
              .map((node) => node.issue.key);
    } else if (toggle) {
      const current = new Set(
        previous?.keys ??
          (activeTab.selectedKey ? [activeTab.selectedKey] : []),
      );
      if (current.has(key)) current.delete(key);
      else current.add(key);
      keys = [...current];
    } else keys = [key];
    setMultiSelection(
      keys.length > 1
        ? { tabId: activeTab.id, keys, anchor: range ? anchor : key }
        : null,
    );
    updateTab(activeTab.id, {
      selectedKey: keys.includes(key) ? key : keys.at(-1),
    });
  };

  const advanceEdit = (key: string, field: EditField, direction: -1 | 1) => {
    const target = nextEditableCell(flat, view.columns, key, field, direction);
    if (!target) {
      setEditor(null);
      return;
    }
    beginEdit(target.key, target.field);
    requestAnimationFrame(() =>
      document
        .querySelector<HTMLElement>(
          `[data-tree-key="${target.key}"] > .issue-row`,
        )
        ?.scrollIntoView({ block: 'nearest' }),
    );
  };

  const focusTreeNeighbor = (
    key: string,
    direction: -1 | 1,
    extend = false,
  ) => {
    const index = flat.findIndex((node) => node.issue.key === key);
    const target = flat[index + direction];
    if (target) {
      if (extend) {
        suppressTreeFocus.current = true;
        selectMultiple(target.issue.key, true, false);
      } else setMultiSelection(null);
      document
        .querySelector<HTMLElement>(`[data-tree-key="${target.issue.key}"]`)
        ?.focus();
      suppressTreeFocus.current = false;
    }
  };

  const launchDemo = () =>
    void window.canopy.launchDemo().catch((error: unknown) =>
      setErrors((current) => ({
        ...current,
        app: `Couldn’t open demo: ${error instanceof Error ? error.message : String(error)}`,
      })),
    );

  useEffect(() => {
    if (
      !pendingTourFocus.current ||
      (tour?.phase !== 'playing' && tour?.phase !== 'paused')
    )
      return;
    const frame = window.requestAnimationFrame(() => {
      pendingTourFocus.current = false;
      if (document.activeElement === document.body)
        document.querySelector<HTMLElement>('[data-tour-playback]')?.focus();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [tour?.phase, tour?.step]);

  useEffect(() => {
    if (
      !guidedDemo ||
      !ready ||
      !snapshots['demo-can-100'] ||
      tourStarted.current
    )
      return;
    tourStarted.current = true;
    pendingTourFocus.current =
      sessionStorage.getItem('canopy-demo-step') !== null;
    const requestedStep = Number(
      sessionStorage.getItem('canopy-demo-step') ?? 0,
    );
    const startStep = Number.isInteger(requestedStep)
      ? Math.max(0, Math.min(7, requestedStep))
      : 0;
    const startPaused = sessionStorage.getItem('canopy-demo-paused') === 'true';
    sessionStorage.removeItem('canopy-demo-step');
    sessionStorage.removeItem('canopy-demo-paused');
    const controller = new AbortController();
    const signal = controller.signal;
    let finished = false;
    let currentStep = 0;
    let navigating = false;
    let restoreWork: Promise<void> | null = null;
    const priorityToken = Symbol('demo priority edit');
    let priorityWork: Promise<unknown> = Promise.resolve();
    let priorityEditStarted = false;
    const restorePriority = async () => {
      if (!priorityEditStarted) return;
      await priorityWork;
      mutations.discardHistory(priorityToken);
      await mutations.update(
        'demo',
        'CAN-111',
        { priorityId: '2' },
        undefined,
        false,
        undefined,
        (issue) => issue?.priority?.id === '1',
      );
    };
    signal.addEventListener('abort', () => {
      restoreWork = restorePriority().catch((error) =>
        console.error('Could not restore demo priority:', error),
      );
    });
    let paused = false;
    let pausedAt = 0;
    let totalPaused = 0;
    let resume: (() => void) | null = null;
    let resumeGate: Promise<void> | null = null;
    let stepElapsed = 0;
    let stepDuration = 1;
    let highlighted: HTMLElement | null = null;
    const activeNow = () =>
      performance.now() -
      totalPaused -
      (paused ? performance.now() - pausedAt : 0);
    const waitUntilPlaying = async () => {
      if (resumeGate) await resumeGate;
      signal.throwIfAborted();
    };
    const setProgress = (elapsed: number) => {
      if (tourProgressRef.current)
        tourProgressRef.current.value = Math.min(
          100,
          (100 * elapsed) / stepDuration,
        );
    };
    const delay = async (ms: number, count = true) => {
      if (currentStep < startStep && count) return;
      // Scale presentation delays only; element readiness keeps its real timeout.
      if (count) ms *= demoTimeScale.current;
      const start = activeNow();
      const before = stepElapsed;
      while (activeNow() - start < ms) {
        await waitUntilPlaying();
        if (count) setProgress(before + activeNow() - start);
        await new Promise<void>((resolve) => window.setTimeout(resolve, 50));
      }
      await waitUntilPlaying();
      if (count) {
        stepElapsed = before + ms;
        setProgress(stepElapsed);
      }
    };
    const clearHighlight = () => {
      highlighted?.classList.remove('demo-target-highlight');
      highlighted = null;
    };
    const highlight = (target: HTMLElement | null, label: string) => {
      clearHighlight();
      if (currentStep < startStep) return;
      if (!target) throw new Error(`${label} did not appear.`);
      target.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      target.classList.add('demo-target-highlight');
      highlighted = target;
    };
    const togglePause = () => {
      if (finished || signal.aborted) return;
      if (paused) {
        paused = false;
        totalPaused += performance.now() - pausedAt;
        resume?.();
        resume = null;
        resumeGate = null;
        setTour((current) =>
          current?.phase === 'paused'
            ? { ...current, phase: 'playing' }
            : current,
        );
      } else {
        paused = true;
        pausedAt = performance.now();
        resumeGate = new Promise<void>((resolve) => {
          resume = resolve;
        });
        setTour((current) =>
          current?.phase === 'playing'
            ? { ...current, phase: 'paused' }
            : current,
        );
      }
    };
    toggleTourPauseRef.current = togglePause;
    signal.addEventListener('abort', () => resume?.());
    const waitFor = async (check: () => boolean, label: string) => {
      const deadline = activeNow() + 8000;
      while (!check()) {
        await waitUntilPlaying();
        if (activeNow() > deadline) throw new Error(`${label} did not appear.`);
        await delay(100, false);
      }
      await waitUntilPlaying();
    };
    const row = (key: string) =>
      document.querySelector<HTMLElement>(`[data-tree-key="${key}"]`);
    const show = (step: number, caption: string, duration: number) => {
      currentStep = step;
      clearHighlight();
      stepElapsed = 0;
      stepDuration = duration * demoTimeScale.current;
      setProgress(0);
      if (step < startStep) return;
      if (step === startStep && startPaused) {
        paused = true;
        pausedAt = performance.now();
        resumeGate = new Promise<void>((resolve) => {
          resume = resolve;
        });
      }
      setTour({ phase: paused ? 'paused' : 'playing', step, caption });
    };
    const stop = (manual = false, target?: EventTarget | null) => {
      if (finished || signal.aborted) return;
      controller.abort(new Error('Demo stopped.'));
      finished = true;
      clearHighlight();
      if (
        tourEditor.current &&
        !(target instanceof Element && target.closest('.priority-editor'))
      ) {
        setEditor(null);
        tourEditor.current = false;
      }
      setTour({
        phase: 'stopped',
        step: 0,
        caption: manual
          ? 'Playback stopped because you took control. Explore the sample workspace freely.'
          : 'Playback stopped. Explore the sample workspace freely.',
      });
    };
    stopTourRef.current = () => stop();
    const seek = async (step: number, keepPaused = paused) => {
      if (navigating || step < 0 || step > 7) return;
      navigating = true;
      demoResetting.current = true;
      if (workspaceSaveTimer.current !== null) {
        window.clearTimeout(workspaceSaveTimer.current);
        workspaceSaveTimer.current = null;
      }
      try {
        stop();
        if (restoreWork) await restoreWork;
        // Finish any dispatched old-document save before installing reset data.
        // Later autosaves remain blocked until the new document takes over.
        await pendingWorkspaceSave.current.catch(() => {});
        sessionStorage.setItem('canopy-demo-step', String(step));
        sessionStorage.setItem('canopy-demo-paused', String(keepPaused));
        await window.canopy.resetDemo();
      } catch (error) {
        demoResetting.current = false;
        if (workspaceSaveTimer.current !== null) {
          window.clearTimeout(workspaceSaveTimer.current);
          workspaceSaveTimer.current = null;
        }
        sessionStorage.removeItem('canopy-demo-step');
        sessionStorage.removeItem('canopy-demo-paused');
        try {
          await saveWorkspace(workspaceRef.current);
        } catch (saveError) {
          setErrors((value) => ({
            ...value,
            workspace: `Couldn’t save workspace: ${saveError instanceof Error ? saveError.message : String(saveError)}`,
          }));
        } finally {
          navigating = false;
        }
        throw error;
      }
    };
    seekTourRef.current = (step, keepPaused) => {
      void seek(step, keepPaused).catch((error: unknown) =>
        setTour({
          phase: 'failed',
          step: 0,
          caption: `Couldn’t reset the demo: ${error instanceof Error ? error.message : String(error)}`,
        }),
      );
    };
    const manual = (event: Event) => {
      if (
        signal.aborted ||
        finished ||
        !event.isTrusted ||
        !(event.target instanceof Element)
      )
        return;
      if (
        event instanceof KeyboardEvent &&
        (event.key === 'ArrowLeft' || event.key === 'ArrowRight') &&
        !event.altKey &&
        !event.ctrlKey &&
        !event.metaKey &&
        !['INPUT', 'TEXTAREA', 'SELECT'].includes(event.target.tagName) &&
        !event.target.closest('[contenteditable="true"]')
      ) {
        event.preventDefault();
        event.stopImmediatePropagation();
        seekTourRef.current?.(
          currentStep + (event.key === 'ArrowRight' ? 1 : -1),
        );
        return;
      }
      if (event.target.closest('.demo-tour')) return;
      stop(true, event.target);
    };
    for (const name of ['pointerdown', 'keydown', 'wheel', 'touchstart'])
      document.addEventListener(name, manual, true);
    const run = async () => {
      try {
        show(
          0,
          'Explore a local sample with no account needed. Pause anytime to try an action; Resume continues the tour.',
          6000,
        );
        highlight(
          document.querySelector('[aria-label="CAN-100 issue tree"]'),
          'Sample tree',
        );
        await delay(6000);
        show(
          1,
          'Expand CAN-100 to see stories, tasks, and an unfinished descendant.',
          6000,
        );
        highlight(
          document.querySelector('[aria-label="Expand CAN-100"]'),
          'Expand CAN-100',
        );
        await delay(2000);
        updateTab('demo-can-100', {
          expanded: ['CAN-100', 'CAN-106', 'CAN-107'],
        });
        await waitFor(() => Boolean(row('CAN-108')), 'CAN-108');
        row('CAN-108')?.scrollIntoView({ block: 'center' });
        highlight(row('CAN-108'), 'Expanded issue');
        await delay(4000);

        show(
          2,
          'Hide done narrows the tree. Turning it off restores the full hierarchy.',
          8000,
        );
        highlight(document.querySelector('.toolbar .checkbox'), 'Hide done');
        await delay(2000);
        updateTab('demo-can-100', { hideDone: true });
        await waitFor(() => !row('CAN-113'), 'Filtered tree');
        highlight(
          document.querySelector('[aria-label="CAN-100 issue tree"]'),
          'Filtered tree',
        );
        await delay(2000);
        highlight(document.querySelector('.toolbar .checkbox'), 'Hide done');
        await delay(2000);
        updateTab('demo-can-100', { hideDone: false });
        await waitFor(() => Boolean(row('CAN-113')), 'Restored tree');
        highlight(row('CAN-113'), 'Restored issue');
        await delay(2000);

        show(
          3,
          'Preview CAN-108 for its description, comment, and related work.',
          6000,
        );
        highlight(row('CAN-108'), 'CAN-108');
        await delay(2000);
        setPreviewKey('CAN-108');
        await waitFor(
          () =>
            Boolean(
              document.querySelector('[aria-label="Preview CAN-108"] h2'),
            ),
          'CAN-108 preview',
        );
        highlight(
          document.querySelector('[aria-label="Preview CAN-108"]'),
          'CAN-108 preview',
        );
        await delay(4000);

        show(4, 'The linked CAN-200 issue opens in a separate tab.', 6000);
        await inspectRelationships('demo', 'CAN-108');
        await waitFor(
          () =>
            Boolean(
              document.querySelector(
                '[aria-label="Preview CAN-108"] [aria-label="Related links"] .preview-link button.tool-button',
              ),
            ),
          'Inspected related work',
        );
        highlight(
          Array.from(document.querySelectorAll<HTMLElement>('.preview-link'))
            .find((link) => link.textContent?.includes('CAN-200'))
            ?.querySelector<HTMLElement>('button.tool-button') ?? null,
          'Open CAN-200',
        );
        await delay(2000);
        openTab('demo', 'CAN-200');
        await waitFor(
          () =>
            Boolean(
              document.querySelector(
                '[role="tree"][aria-label="CAN-200 issue tree"]',
              ),
            ),
          'CAN-200 tree',
        );
        highlight(
          Array.from(
            document.querySelectorAll<HTMLElement>('[role="tab"]'),
          ).find((tab) => tab.textContent?.includes('CAN-200')) ?? null,
          'CAN-200 tab',
        );
        await delay(4000);

        show(5, 'Return to CAN-100 without losing its place.', 6000);
        highlight(
          document.querySelector('[data-tab-id="demo-can-100"]'),
          'CAN-100 tab',
        );
        await delay(2000);
        selectTab('demo-can-100');
        await waitFor(() => Boolean(row('CAN-108')), 'CAN-100 tree');
        updateTab('demo-can-100', { expanded: ['CAN-100', 'CAN-110'] });
        await waitFor(() => Boolean(row('CAN-111')), 'CAN-111');
        row('CAN-111')?.scrollIntoView({ block: 'center' });
        highlight(row('CAN-111'), 'CAN-111 issue');
        await delay(4000);

        show(6, 'Raise CAN-111’s priority, then use Undo to restore it.', 9000);
        highlight(
          document.querySelector('[aria-label="Edit priority for CAN-111"]'),
          'CAN-111 priority',
        );
        await delay(2000);
        setEditor({
          tabId: 'demo-can-100',
          connectionId: 'demo',
          key: 'CAN-111',
          field: 'priority',
        });
        tourEditor.current = true;
        await pickers.open('demo', 'CAN-111', 'priority');
        await waitFor(
          () =>
            Boolean(row('CAN-111')?.querySelector('.priority-editor select')),
          'Priority editor',
        );
        highlight(
          row('CAN-111')?.querySelector('.priority-editor select') ?? null,
          'Priority editor',
        );
        await delay(1500);
        setEditor(null);
        tourEditor.current = false;
        highlight(row('CAN-111'), 'CAN-111 priority');
        const choices = await window.canopy.priorities('demo', 'CAN-111');
        signal.throwIfAborted();
        priorityEditStarted = true;
        priorityWork = mutations.update(
          'demo',
          'CAN-111',
          { priorityId: '1' },
          { priorities: choices },
          true,
          priorityToken,
        );
        if (!(await priorityWork)) throw new Error('The priority edit failed.');
        await waitFor(
          () =>
            row('CAN-111')?.querySelector('.priority')?.textContent ===
            'Highest',
          'Updated priority',
        );
        await delay(2000);
        highlight(
          document.querySelector('.undo-banner button'),
          'Undo priority edit',
        );
        await delay(1500);
        priorityWork = mutations.undo();
        await priorityWork;
        signal.throwIfAborted();
        await waitFor(
          () =>
            row('CAN-111')?.querySelector('.priority')?.textContent === 'High',
          'Restored priority',
        );
        highlight(row('CAN-111'), 'Restored priority');
        await delay(2000);

        show(
          7,
          'Move CAN-112 above its sibling CAN-111. You can keep editing after the tour.',
          6000,
        );
        highlight(
          document.querySelector('[aria-label^="Reorder CAN-112"]'),
          'Reorder CAN-112',
        );
        await delay(2000);
        if (!(await mutations.rank('demo', 'CAN-112', 'CAN-111')))
          throw new Error('The sibling reorder failed.');
        signal.throwIfAborted();
        await waitFor(() => {
          const first = row('CAN-112')?.getBoundingClientRect().top;
          const second = row('CAN-111')?.getBoundingClientRect().top;
          return first !== undefined && second !== undefined && first < second;
        }, 'Reordered siblings');
        highlight(row('CAN-112'), 'Reordered issue');
        await delay(4000);
        signal.throwIfAborted();
        clearHighlight();
        setPreviewKey(null);
        setEditor(null);
        setDialog(null);
        finished = true;
        setTour({
          phase: 'complete',
          step: 7,
          caption:
            'Tour complete. Explore the sample, open Settings for reading and shortcuts, or Close demo to return to your workspace.',
        });
      } catch (error) {
        if (signal.aborted) return;
        finished = true;
        setEditor(null);
        setDialog(null);
        setTour({
          phase: 'failed',
          step: 0,
          caption: `The tour stopped: ${error instanceof Error ? error.message : String(error)} The sample workspace is still available.`,
        });
      }
    };
    void run();
    return () => {
      controller.abort();
      pendingTourFocus.current = false;
      stopTourRef.current = null;
      seekTourRef.current = null;
      toggleTourPauseRef.current = null;
      clearHighlight();
      for (const name of ['pointerdown', 'keydown', 'wheel', 'touchstart'])
        document.removeEventListener(name, manual, true);
    };
  }, [guidedDemo, ready, Boolean(snapshots['demo-can-100'])]);

  useEffect(() => {
    return () => {
      relationshipGeneration.current++;
      for (const [identity, requestId] of relationshipRequests.current) {
        const [id] = JSON.parse(identity) as [string, string];
        void window.canopy.cancelRelationships(id, requestId).catch(() => {});
      }
      relationshipRequests.current.clear();
      relationshipRequestChanges.current.clear();
      setRelationshipLoading({});
    };
  }, [activeTab?.id, previewRoute?.connectionId, previewKey]);

  const jumpToRelationship = (connectionId: string, key: string) => {
    const current = workspaceRef.current;
    const existing = relationshipDestination(
      connectionId,
      key,
      current.tabs,
      snapshots,
      current.activeTabId,
    );
    const selectedView = rootView(current, { connectionId, rootKey: key });
    const tab = existing ?? {
      id: crypto.randomUUID(),
      connectionId,
      rootKey: key,
      selectedKey: key,
      expanded: [key],
      hideDone: selectedView.hideDone,
      filters: selectedView.filters,
      scrollTop: 0,
    };
    navigate(tab);
    setNextTaskViews((value) => ({ ...value, [tab.id]: false }));
    navigationReveal.current = { tabId: tab.id, key };
    setReveal({ tabId: tab.id, key });
  };

  useEffect(() => {
    if (
      handoffHydrated &&
      ready &&
      (allRefreshTabs.every((tab) =>
        refreshSchedule.current.hasSettled(tab.id),
      ) ||
        !online)
    )
      setHandoffEnabled(true);
  }, [handoffHydrated, ready, allRefreshTabs, loading, refreshing, online]);
  useWorkHandoff(
    handoffEnabled,
    (intent) => {
      if (workspaceClose.current.blocked) return false;
      const data = allRefreshTabs.flatMap((tab) =>
        confirmedSnapshots[tab.id]
          ? [
              {
                connectionId: tab.connectionId,
                snapshot: confirmedSnapshots[tab.id],
              },
            ]
          : [],
      );
      const target = handoffNavigation(
        intent,
        connectionsRef.current,
        workspaceRef.current,
        data,
        () => crypto.randomUUID(),
      );
      if (target.kind === 'view') {
        setInboxOpen(false);
        setSelectedViewIssue(null);
        setPreviewOpen(false);
        setWorkspace((current) => ({
          ...current,
          activeSavedViewId: target.viewId,
        }));
      } else {
        navigate(target.tab);
        setNextTaskViews((current) => ({ ...current, [target.tab.id]: false }));
        navigationReveal.current = {
          tabId: target.tab.id,
          key: target.tab.selectedKey!,
        };
        setReveal({ tabId: target.tab.id, key: target.tab.selectedKey! });
      }
    },
    () => setErrors((current) => ({ ...current, app: HANDOFF_REJECTION })),
    workspaceClose.current.blocked,
  );

  const previewPane = previewOpen ? (
    previewRoute && previewKey ? (
      <IssuePreview
        trackMutation={(operation) => workspaceClose.current.track(operation)}
        key={JSON.stringify([previewRoute.connectionId, previewKey])}
        provider={previewRoute.provider}
        connectionName={
          connections.find((item) => item.id === previewRoute.connectionId)
            ?.name ?? previewRoute.connectionId
        }
        relationships={
          relationshipGraphs[
            relationshipIdentity(previewRoute.connectionId, previewKey)
          ]
        }
        relationshipsLoading={Boolean(
          relationshipLoading[
            relationshipIdentity(previewRoute.connectionId, previewKey)
          ],
        )}
        onRelationships={() =>
          void inspectRelationships(previewRoute.connectionId, previewKey)
        }
        connectionId={previewRoute.connectionId}
        issueKey={previewKey}
        observedIssue={confirmedSnapshots[
          sourceTabId(previewRoute, workspace.tabs)
        ]?.issues.find((issue) => issue.key === previewKey)}
        baseline={
          workspace.seenRoots?.[
            seenRootKey(previewRoute.connectionId, previewRoute.rootKey)
          ]?.issues[previewKey]
        }
        onMarkSeen={(previewIssue) => {
          const issue = confirmedSnapshots[
            sourceTabId(previewRoute, workspace.tabs)
          ]?.issues.find((value) => value.key === previewKey);
          if (issue)
            markSeen(
              {
                ...issue,
                commentCount: Math.max(
                  issue.commentCount ?? 0,
                  previewIssue.commentCount ?? 0,
                ),
              },
              previewRoute,
            );
        }}
        width={previewWidth}
        onWidth={(previewWidth) =>
          setWorkspace((current) => ({ ...current, previewWidth }))
        }
        onClose={closePreview}
        onAuthoringChanged={() => {
          for (const tab of allRefreshTabs.filter(
            (tab) => tab.connectionId === previewRoute.connectionId,
          ))
            void refreshTab(tab);
        }}
        subscribeLabels={(connectionId, key, listener) =>
          mutations.subscribeLabels(connectionId, key, listener)
        }
        editLabels={(connectionId, key, name, selected, initial) =>
          mutations.editLabels(connectionId, key, name, selected, initial)
        }
        onChanged={(issue) => {
          for (const tab of allRefreshTabs.filter((tab) =>
            sameRoot(tab, previewRoute),
          ))
            void refreshTab(tab);
        }}
        onPreview={setPreviewKey}
        onJump={(key) => jumpToRelationship(previewRoute.connectionId, key)}
        onOpenExternal={(key) =>
          void openExternal(previewRoute.connectionId, key)
        }
        onCopyKeySummary={(issue) => void copyIssueText(issue, 'key-summary')}
        onWorkBrief={(preview) => {
          if (preview.issue.key !== previewRoute.key) {
            setErrors((current) => ({
              ...current,
              app: 'The returned issue does not match the requested issue.',
            }));
            return;
          }
          setWorkBrief({
            connectionId: previewRoute.connectionId,
            issueKey: previewRoute.key,
            provider: previewRoute.provider,
            knownIssues:
              confirmedSnapshots[sourceTabId(previewRoute, workspace.tabs)]
                ?.issues ?? [],
            preview,
            relationships:
              relationshipGraphs[
                relationshipIdentity(
                  previewRoute.connectionId,
                  preview.issue.key,
                )
              ],
          });
        }}
        onOpenComment={(commentId) => {
          void window.canopy
            .openComment(previewRoute.connectionId, previewKey, commentId)
            .catch((error: unknown) =>
              setErrors((current) => ({
                ...current,
                app: `Couldn’t open comment: ${error instanceof Error ? error.message : String(error)}`,
              })),
            );
        }}
      />
    ) : (
      <aside
        className="issue-preview"
        aria-label="Issue preview"
        style={{ width: previewWidth }}
      >
        <header>
          <strong>Issue preview</strong>
          <button
            className="icon-button"
            aria-label="Close issue preview"
            onClick={closePreview}
          >
            <X size={16} />
          </button>
        </header>
        <div className="preview-content">
          <p role="status">Select an issue to preview.</p>
          <p>
            Choose a row in the tree to read its description and comments here.
          </p>
        </div>
      </aside>
    )
  ) : null;
  if (!ready)
    return (
      <div className="boot">
        <Loader2 className="spin" />
        <span>Opening Canopy Electron…</span>
      </div>
    );

  return (
    <div
      style={
        {
          ...readingStyle(workspace.reading),
          '--sidebar-width': `${workspace.sidebarWidth ?? 220}px`,
        } as React.CSSProperties
      }
      className={cx(
        'app',
        workspace.sidebarCollapsed && 'sidebar-is-collapsed',
      )}
    >
      <aside className="sidebar" aria-label="Canopy Electron sidebar">
        <div className="brand">
          <img className="brand-mark" src="icon.svg" alt="" />
          <span>Canopy Electron</span>
        </div>
        <button
          className="icon-button sidebar-toggle"
          aria-label={
            workspace.sidebarCollapsed ? 'Show sidebar' : 'Hide sidebar'
          }
          onClick={() =>
            setWorkspace((value) => ({
              ...value,
              sidebarCollapsed: !value.sidebarCollapsed,
            }))
          }
        >
          <Menu size={17} />
        </button>
        <div className="sidebar-body">
          <button
            className="saved-view-choice"
            aria-current={inboxOpen ? 'page' : undefined}
            onClick={() => {
              setInboxOpen(true);
              setWorkspace((current) => ({
                ...current,
                activeSavedViewId: null,
              }));
            }}
          >
            Triage inbox
          </button>
          <SidebarWork
            workspace={workspace}
            connections={connections}
            inactive={inboxOpen}
            session={sidebarSession}
            onOrganize={organize}
            onOpen={(root) => void openTab(root.connectionId, root.rootKey)}
            onSelectTab={selectTab}
            onSelectView={(id) => {
              setInboxOpen(false);
              setSelectedViewIssue(null);
              setWorkspace((current) => ({
                ...current,
                activeSavedViewId: id,
              }));
            }}
            onOpenPicker={() => setDialog('open')}
            onCreateView={() => {
              setInboxOpen(false);
              const id = crypto.randomUUID();
              const view: SavedIssueView = {
                id,
                name: 'New view',
                roots: [],
                connectionIds: [],
                filters: {
                  assignee: 'any',
                  statuses: [],
                  priority: '',
                  hideDone: true,
                },
                sort: { column: 'key', direction: 'asc' },
              };
              setWorkspace((current) => ({
                ...current,
                savedViews: [...(current.savedViews ?? []), view],
                activeSavedViewId: id,
              }));
            }}
          />
          <Connections
            connections={connections}
            demoMode={demoMode}
            disconnect={(id, complete) =>
              workspaceClose.current
                .track(async () => {
                  try {
                    await window.canopy.disconnect(id);
                  } catch (error) {
                    return { error };
                  }
                  complete();
                })
                .then((failure) => {
                  if (failure) throw failure.error;
                })
            }
            setConnections={(nextConnections) => {
              setConnections(nextConnections);
              const removed = connections.filter(
                (item) => !nextConnections.some((next) => next.id === item.id),
              );
              if (removed.length) {
                const clean = forgetSidebarConnections(
                  sidebarSessionRef.current,
                  removed.map((item) => item.id),
                );
                sidebarSessionRef.current = clean;
                setSidebarSession(clean);
              }
              for (const connection of removed)
                delete cooldowns.current[connection.id];
              setCooldownTimes({ ...cooldowns.current });
              forgetTabs(
                workspace.tabs
                  .filter((tab) =>
                    removed.some((item) => item.id === tab.connectionId),
                  )
                  .map((tab) => tab.id),
              );
              workspaceRef.current = removed.reduce(
                (value, item) => removeConnection(value, item.id),
                workspaceRef.current,
              );
              storeWorkspace((current) =>
                removed.reduce(
                  (value, item) => removeConnection(value, item.id),
                  current,
                ),
              );
              setHistory((current) => ({
                back: current.back.filter(
                  (tab) =>
                    !removed.some((item) => item.id === tab.connectionId),
                ),
                forward: current.forward.filter(
                  (tab) =>
                    !removed.some((item) => item.id === tab.connectionId),
                ),
              }));
            }}
            onConnect={() => setDialog('connect')}
            onError={(message) =>
              setErrors((value) => ({ ...value, app: message }))
            }
          />
        </div>
        <button
          className="sidebar-settings"
          ref={settingsTrigger}
          disabled={workspaceTransferActive}
          onClick={() => {
            if (workspaceTransferBusy.current) return;
            settingsFlow.current = true;
            setDialog('settings');
          }}
        >
          <Settings2 size={16} />
          <span>Settings</span>
        </button>
        <button
          className="sidebar-settings"
          ref={supportButton}
          onClick={(event) => showSupport(event.currentTarget)}
        >
          <Info size={16} />
          <span>About &amp; Support</span>
        </button>
        {!demoMode && (
          <button
            className="sidebar-settings"
            onClick={() => setDialog('setup')}
          >
            <LogIn size={16} />
            <span>Setup help</span>
          </button>
        )}
        {!demoMode && (
          <button className="sidebar-settings" onClick={launchDemo}>
            <CircleDot size={16} />
            <span>Try demo</span>
          </button>
        )}
        <div
          className="sidebar-resizer"
          role="separator"
          aria-label="Sidebar width"
          aria-orientation="vertical"
          tabIndex={0}
          aria-valuemin={180}
          aria-valuemax={400}
          aria-valuenow={workspace.sidebarWidth ?? 220}
          onKeyDown={(event) => {
            if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key))
              return;
            event.preventDefault();
            setWorkspace((current) => ({
              ...current,
              sidebarWidth:
                event.key === 'Home'
                  ? 180
                  : event.key === 'End'
                    ? 400
                    : Math.max(
                        180,
                        Math.min(
                          400,
                          (current.sidebarWidth ?? 220) +
                            (event.key === 'ArrowLeft' ? -10 : 10),
                        ),
                      ),
            }));
          }}
          onPointerDown={(event) => {
            event.currentTarget.setPointerCapture(event.pointerId);
            event.preventDefault();
          }}
          onPointerMove={(event) => {
            if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
            const width = Math.max(180, Math.min(400, event.clientX));
            setWorkspace((current) => ({ ...current, sidebarWidth: width }));
          }}
          onPointerUp={(event) =>
            event.currentTarget.releasePointerCapture(event.pointerId)
          }
        />
      </aside>

      <main className="main">
        {workspaceLoadError !== null && (
          <WorkspaceLoadRecovery
            error={workspaceLoadError}
            open={dialog === 'recovery'}
            onOpenChange={(open) => setDialog(open ? 'recovery' : null)}
          />
        )}
        <RefreshStatus
          message={refreshAnnouncement}
          owner={refreshOwner}
          scope={refreshAnnouncements.scope}
        />
        <div className="tabstrip">
          <button
            className="icon-button sidebar-reveal"
            aria-label="Show sidebar"
            onClick={() =>
              setWorkspace((value) => ({ ...value, sidebarCollapsed: false }))
            }
          >
            <Menu size={17} />
          </button>
          <div
            className="tabstrip-scroll"
            role="tablist"
            aria-label="Open issue trees"
          >
            {workspace.tabs.map((tab) => (
              <div
                key={tab.id}
                role="tab"
                data-tab-id={tab.id}
                title={`${tab.rootKey}: ${tabSummary(tab)} · ${connections.find((item) => item.id === tab.connectionId)?.name ?? 'Unavailable connection'}`}
                aria-label={`${tab.rootKey}: ${tabSummary(tab)} · ${connections.find((item) => item.id === tab.connectionId)?.name ?? 'Unavailable connection'}`}
                draggable
                onDragStart={(event) => {
                  draggedTab.current = tab.id;
                  event.dataTransfer.setData(
                    'application/x-canopy-tab',
                    tab.id,
                  );
                  event.dataTransfer.effectAllowed = 'move';
                }}
                onDragEnd={() => {
                  draggedTab.current = null;
                }}
                onDragOver={(event) => {
                  if (draggedTab.current) {
                    event.preventDefault();
                    event.dataTransfer.dropEffect = 'move';
                  }
                }}
                onDrop={(event) => {
                  event.preventDefault();
                  const source = draggedTab.current;
                  if (source)
                    setWorkspace((current) =>
                      reorderTab(current, source, tab.id),
                    );
                  draggedTab.current = null;
                }}
                onAuxClick={(event) => {
                  if (event.button === 1) {
                    event.preventDefault();
                    closeTab(tab.id);
                  }
                }}
                onContextMenu={(event) => {
                  event.preventDefault();
                  setTabMenu({
                    id: tab.id,
                    x: Math.min(event.clientX, window.innerWidth - 220),
                    y: Math.min(event.clientY, window.innerHeight - 245),
                  });
                }}
                aria-selected={!activeSavedView && tab.id === activeTab?.id}
                tabIndex={tab.id === activeTab?.id ? 0 : -1}
                className={cx(
                  'top-tab',
                  !activeSavedView && tab.id === activeTab?.id && 'active',
                )}
                onClick={() => selectTab(tab.id)}
                onKeyDown={(event) => {
                  if (event.target !== event.currentTarget) return;
                  if (
                    event.key === 'ContextMenu' ||
                    (event.shiftKey && event.key === 'F10')
                  ) {
                    event.preventDefault();
                    const rect = event.currentTarget.getBoundingClientRect();
                    setTabMenu({
                      id: tab.id,
                      x: Math.min(rect.left, window.innerWidth - 220),
                      y: rect.bottom,
                    });
                    return;
                  }
                  if (
                    event.altKey &&
                    event.shiftKey &&
                    ['ArrowLeft', 'ArrowRight'].includes(event.key)
                  ) {
                    event.preventDefault();
                    const index = workspace.tabs.findIndex(
                      (item) => item.id === tab.id,
                    );
                    const target =
                      workspace.tabs[
                        index + (event.key === 'ArrowLeft' ? -1 : 1)
                      ];
                    if (target)
                      setWorkspace((current) =>
                        reorderTab(current, tab.id, target.id),
                      );
                    return;
                  }
                  if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault();
                    selectTab(tab.id);
                  }
                  if (event.key === 'Home' || event.key === 'End') {
                    event.preventDefault();
                    const tabs = [
                      ...event.currentTarget.parentElement!.querySelectorAll<HTMLElement>(
                        '[role="tab"]',
                      ),
                    ];
                    const target =
                      tabs[event.key === 'Home' ? 0 : tabs.length - 1];
                    if (target) {
                      selectTab(target.dataset.tabId!);
                      target.focus();
                    }
                  }
                  if (
                    (event.key === 'ArrowLeft' || event.key === 'ArrowRight') &&
                    !event.altKey &&
                    !event.ctrlKey &&
                    !event.metaKey &&
                    !event.shiftKey
                  ) {
                    event.preventDefault();
                    const direction = event.key === 'ArrowLeft' ? -1 : 1;
                    const tabs = [
                      ...event.currentTarget.parentElement!.querySelectorAll<HTMLElement>(
                        '[role="tab"]',
                      ),
                    ];
                    const index = tabs.indexOf(event.currentTarget);
                    const target =
                      tabs[(index + direction + tabs.length) % tabs.length];
                    if (target) {
                      selectTab(target.dataset.tabId!);
                      target.focus();
                    }
                  }
                }}
              >
                <CircleDot size={14} />
                <span className="tab-label">
                  <span className="tab-identity">
                    <b>{tab.rootKey}</b>
                    <span className="tab-connection">
                      {connections.find((item) => item.id === tab.connectionId)
                        ?.name ?? 'Unavailable connection'}
                    </span>
                  </span>
                  <small>{tabSummary(tab)}</small>
                </span>
                {refreshing.has(tab.id) && (
                  <Loader2 className="spin" size={12} />
                )}
                <button
                  aria-label={`Close ${tab.rootKey}`}
                  onClick={(event) => {
                    event.stopPropagation();
                    closeTab(tab.id);
                  }}
                >
                  <X size={13} />
                </button>
              </div>
            ))}
          </div>
          <button
            className="new-tab"
            aria-label="Open issue"
            onClick={() => setDialog('open')}
          >
            <Plus size={16} />
          </button>
          <div className="window-drag" />
        </div>

        {activeSavedView && (
          <div className="tree-with-preview">
            <div className="tree-content">
              {inboxOpen ? (
                <InboxPanel
                  workspace={workspace}
                  seedGraphs={inboxGraphs}
                  inspection={inboxInspection}
                  graphs={inboxInspectionGraphs}
                  busy={inboxInspectionBusy}
                  connections={connections}
                  sources={savedSources}
                  totalRoots={availableRoots.length}
                  snapshots={inboxSnapshots}
                  users={currentUsers}
                  identityErrors={identityErrors}
                  now={syncNow}
                  errors={{
                    ...Object.fromEntries(
                      savedSources.flatMap((source) => {
                        const error =
                          errors[sourceTabId(source, workspace.tabs)];
                        return error ? [[source.id, error]] : [];
                      }),
                    ),
                    ...(errors.workspace
                      ? { workspace: errors.workspace }
                      : {}),
                  }}
                  loading={
                    new Set(
                      savedSources
                        .filter(
                          (source) =>
                            loading.has(sourceTabId(source, workspace.tabs)) ||
                            refreshing.has(sourceTabId(source, workspace.tabs)),
                        )
                        .map((source) => source.id),
                    )
                  }
                  onChange={setWorkspace}
                  onSeen={markSeen}
                  onOpen={(result) => {
                    const snapshot = inboxSnapshots[result.source.id];
                    if (
                      snapshot &&
                      !ancestorPath(
                        buildIssueTree(snapshot.issues, snapshot.rootKey),
                        result.issue.key,
                      ).length
                    )
                      jumpToRelationship(
                        result.source.connectionId,
                        result.issue.key,
                      );
                    else openSavedResult(result);
                  }}
                  onMoreRoots={() => setInboxRootLimit((limit) => limit + 10)}
                  onRefresh={() => {
                    if (!refreshAnnouncements.requestView()) return;
                    setIdentityRetry((value) => value + 1);
                    for (const source of savedSources) {
                      const tab = allRefreshTabs.find((tab) =>
                        sameRoot(tab, source),
                      );
                      if (tab) void refreshTab(tab, true, true, true, true);
                    }
                  }}
                />
              ) : (
                <SavedViewsPanel
                  view={activeSavedView}
                  refreshStatusId="refresh-status"
                  connections={connections}
                  availableRoots={availableRoots}
                  sources={savedSources}
                  results={savedResults}
                  selected={selectedViewIssue}
                  errors={Object.fromEntries(
                    savedSources
                      .map((source) => [
                        source.id,
                        errors[sourceTabId(source, workspace.tabs)] ??
                          (snapshotEvictions.has(
                            sourceTabId(source, workspace.tabs),
                          )
                            ? 'Snapshot released to keep memory bounded. Reload when online; unread baselines are retained.'
                            : undefined) ??
                          (viewSnapshots[source.id]?.incomplete
                            ? `Incomplete results: ${viewSnapshots[source.id].incomplete!.reason}`
                            : undefined),
                      ])
                      .filter(([, error]) => error),
                  )}
                  workspaceError={errors.workspace}
                  appError={errors.app}
                  identityErrors={identityErrors}
                  loading={
                    new Set(
                      savedSources
                        .filter(
                          (source) =>
                            loading.has(sourceTabId(source, workspace.tabs)) ||
                            refreshing.has(sourceTabId(source, workspace.tabs)),
                        )
                        .map((source) => source.id),
                    )
                  }
                  onCancel={() => {
                    for (const tab of allRefreshTabs.filter((tab) =>
                      savedSources.some((source) => sameRoot(source, tab)),
                    ))
                      cancelTree(tab);
                  }}
                  onSelect={setSelectedViewIssue}
                  onOpen={openSavedResult}
                  onChange={(view) =>
                    setWorkspace((current) => ({
                      ...current,
                      savedViews: current.savedViews?.map((item) =>
                        item.id === view.id ? view : item,
                      ),
                    }))
                  }
                  onDelete={() =>
                    setWorkspace((current) => ({
                      ...current,
                      savedViews: current.savedViews?.filter(
                        (item) => item.id !== activeSavedView.id,
                      ),
                      activeSavedViewId: null,
                    }))
                  }
                  onRefresh={() => {
                    if (!refreshAnnouncements.requestView()) return;
                    setIdentityRetry((value) => value + 1);
                    for (const source of savedSources) {
                      const tab = allRefreshTabs.find((item) =>
                        sameRoot(item, source),
                      );
                      if (tab) void refreshTab(tab, true, true, true, true);
                    }
                  }}
                />
              )}
            </div>
            {!inboxOpen && previewPane}
          </div>
        )}
        {activeTab && !activeSavedView && (
          <>
            <header className="toolbar workspace-toolbar">
              <div
                className="toolbar-location"
                role="group"
                aria-label="Tree navigation"
              >
                <button
                  className="icon-button"
                  aria-label="Back"
                  title="Back (Alt+←)"
                  disabled={!history.back.length}
                  onClick={() => navigateHistory('back')}
                >
                  <ArrowLeft size={16} />
                </button>
                <button
                  className="icon-button"
                  aria-label="Forward"
                  title="Forward (Alt+→)"
                  disabled={!history.forward.length}
                  onClick={() => navigateHistory('forward')}
                >
                  <ArrowRight size={16} />
                </button>
                <div className="crumb">
                  <span>
                    {
                      connections.find(
                        (item) => item.id === activeTab.connectionId,
                      )?.name
                    }
                  </span>
                  <ChevronRight size={14} />
                  <strong>{activeTab.rootKey}</strong>
                </div>
              </div>
              <div className="toolbar-actions">
                <div
                  className="toolbar-group"
                  role="group"
                  aria-label="View options"
                >
                  <button
                    className={cx('tool-button', nextTaskOpen && 'active')}
                    aria-pressed={nextTaskOpen}
                    onClick={() =>
                      setNextTaskViews((current) => ({
                        ...current,
                        [activeTab.id]: !current[activeTab.id],
                      }))
                    }
                  >
                    Next tasks
                  </button>
                  <ViewSettings
                    view={view}
                    provider={activeConnection?.provider}
                    update={updateView}
                    useDefault={() =>
                      setWorkspace((current) =>
                        defaultRootView(current, activeTab),
                      )
                    }
                    reset={() => {
                      setEditor(null);
                      setDragKey(null);
                      setWorkspace((current) =>
                        resetRootView(current, activeTab),
                      );
                    }}
                  />
                  <label className="checkbox">
                    <input
                      type="checkbox"
                      checked={activeTab.hideDone}
                      onChange={(event) =>
                        updateTab(activeTab.id, {
                          hideDone: event.target.checked,
                        })
                      }
                    />
                    <span>
                      {activeConnection?.provider === 'github'
                        ? 'Hide closed'
                        : 'Hide done'}
                    </span>
                  </label>
                </div>
                <div
                  className="toolbar-group"
                  role="group"
                  aria-label="Tree expansion"
                >
                  <button
                    className="tool-button"
                    disabled={filtering}
                    onClick={(event) =>
                      expandAll(false, event.altKey || event.detail > 1)
                    }
                    onDoubleClick={() => expandAll(false, true)}
                    title="Collapse all; double-click or Alt-click to include linked issues"
                  >
                    <ChevronsDownUp size={15} />
                    <span>Collapse</span>
                  </button>
                  <button
                    className="tool-button"
                    disabled={filtering}
                    onClick={(event) =>
                      expandAll(true, event.altKey || event.detail > 1)
                    }
                    onDoubleClick={() => expandAll(true, true)}
                    title="Expand all; double-click or Alt-click to include linked issues"
                  >
                    <ChevronsUpDown size={15} />
                    <span>Expand</span>
                  </button>
                </div>
                <div
                  className="toolbar-group"
                  role="group"
                  aria-label="Sync and commands"
                >
                  <button
                    ref={refreshButtonRef}
                    className="tool-button"
                    aria-label="Refresh"
                    aria-disabled={
                      refreshing.has(activeTab.id) ||
                      (cooldownTimes[activeTab.connectionId] ?? 0) > syncNow
                    }
                    onClick={() => {
                      if (
                        refreshing.has(activeTab.id) ||
                        (cooldownTimes[activeTab.connectionId] ?? 0) > syncNow
                      )
                        return;
                      void refreshTab(activeTab, true, true, true, true);
                    }}
                    title="Refresh"
                  >
                    <RefreshCw
                      className={cx(refreshing.has(activeTab.id) && 'spin')}
                      size={16}
                    />
                    <span>Refresh</span>
                  </button>
                  {unreadCount > 0 && confirmedSnapshot && (
                    <button
                      className="tool-button"
                      onClick={() => {
                        const rootKey = seenRootKey(
                          activeTab.connectionId,
                          activeTab.rootKey,
                        );
                        setWorkspace((current) => ({
                          ...current,
                          seenRoots: boundRoots(
                            {
                              ...current.seenRoots,
                              [rootKey]: markRootSeen(
                                confirmedSnapshot,
                                current.seenRoots?.[rootKey],
                              ),
                            },
                            current.seenRoots ?? {},
                          ),
                        }));
                      }}
                    >
                      Mark root seen ({unreadCount})
                    </button>
                  )}
                  <button
                    className="tool-button"
                    onClick={() => setDialog('commands')}
                    title="Command palette"
                    aria-label="More commands"
                  >
                    <MoreHorizontal size={17} />
                    <span>Commands</span>
                  </button>
                </div>
              </div>
            </header>
            <div className="tree-navigation">
              <label className="tree-search">
                <Search size={14} />
                <input
                  ref={searchRef}
                  aria-label="Find in tree"
                  placeholder="Find key or title…"
                  value={query}
                  onChange={(event) =>
                    setQueries((current) => ({
                      ...current,
                      [activeTab.id]: event.target.value,
                    }))
                  }
                  onKeyDown={(event) => {
                    if (event.key === 'Escape') {
                      event.preventDefault();
                      event.stopPropagation();
                      const search = event.currentTarget;
                      setQueries((current) => ({
                        ...current,
                        [activeTab.id]: '',
                      }));
                      requestAnimationFrame(() => {
                        if (
                          workspaceRef.current.activeTabId === activeTab.id &&
                          document.activeElement === search
                        )
                          restoreTreeFocus(
                            activeTab.selectedKey ?? activeTab.rootKey,
                          );
                      });
                    }
                  }}
                />
                {query && (
                  <button
                    aria-label="Clear tree search"
                    onClick={() =>
                      setQueries((current) => ({
                        ...current,
                        [activeTab.id]: '',
                      }))
                    }
                  >
                    <X size={12} />
                  </button>
                )}
              </label>
              <select
                aria-label="Filter assignee"
                value={activeTab.filters?.assignee ?? ''}
                title={identityErrors[activeTab.connectionId]}
                onChange={(event) =>
                  updateTab(activeTab.id, {
                    filters: {
                      ...activeTab.filters,
                      assignee:
                        (event.target.value as 'me' | 'unassigned') ||
                        undefined,
                    },
                  })
                }
              >
                <option value="">All assignees</option>
                <option
                  value="me"
                  disabled={!currentUsers[activeTab.connectionId]}
                >
                  Assigned to me
                </option>
                <option value="unassigned">Unassigned</option>
              </select>
              <select
                aria-label="Filter status"
                value={activeTab.filters?.status ?? ''}
                onChange={(event) =>
                  updateTab(activeTab.id, {
                    filters: {
                      ...activeTab.filters,
                      status: event.target.value || undefined,
                    },
                  })
                }
              >
                <option value="">All statuses</option>
                {activeTab.filters?.status &&
                  !snapshot?.issues.some(
                    (issue) => issue.status.id === activeTab.filters?.status,
                  ) && (
                    <option value={activeTab.filters.status}>
                      Status {activeTab.filters.status} (not in this tree)
                    </option>
                  )}
                {[
                  ...new Map(
                    snapshot?.issues.map((issue) => [
                      issue.status.id,
                      issue.status,
                    ]),
                  ).values(),
                ].map((status) => (
                  <option key={status.id} value={status.id}>
                    {status.name}
                  </option>
                ))}
              </select>
              {activeConnection?.provider !== 'github' && (
                <select
                  aria-label="Filter priority"
                  value={activeTab.filters?.priority ?? ''}
                  onChange={(event) =>
                    updateTab(activeTab.id, {
                      filters: {
                        ...activeTab.filters,
                        priority: event.target.value || undefined,
                      },
                    })
                  }
                >
                  <option value="">All priorities</option>
                  <option value="__none__">No priority</option>
                  {activeTab.filters?.priority &&
                    activeTab.filters.priority !== '__none__' &&
                    !snapshot?.issues.some(
                      (issue) =>
                        issue.priority?.id === activeTab.filters?.priority,
                    ) && (
                      <option value={activeTab.filters.priority}>
                        Priority {activeTab.filters.priority} (not in this tree)
                      </option>
                    )}
                  {[
                    ...new Map(
                      snapshot?.issues
                        .filter((issue) => issue.priority)
                        .map((issue) => [issue.priority!.id, issue.priority!]),
                    ).values(),
                  ].map((priority) => (
                    <option key={priority.id} value={priority.id}>
                      {priority.name}
                    </option>
                  ))}
                </select>
              )}
              <details
                className="tree-view-menu"
                onKeyDown={(event) => {
                  if (event.key !== 'Escape') return;
                  event.preventDefault();
                  event.stopPropagation();
                  event.currentTarget.open = false;
                  event.currentTarget.querySelector('summary')?.focus();
                }}
              >
                <summary>Tree actions</summary>
                <div>
                  <button disabled={filtering} onClick={() => expandDepth(1)}>
                    Expand immediate children
                  </button>
                  <button disabled={filtering} onClick={() => expandDepth(2)}>
                    Expand two levels
                  </button>
                  <button disabled={filtering} onClick={() => expandAll(true)}>
                    Expand all descendants
                  </button>
                  <button
                    disabled={filtering}
                    onClick={() => expandAll(true, true)}
                  >
                    Expand hierarchy and linked issues
                  </button>
                  <button
                    disabled={filtering}
                    onClick={() => expandAll(false, true)}
                  >
                    Collapse hierarchy and linked issues
                  </button>
                  <button
                    disabled={filtering || !activeTab.selectedKey}
                    onClick={() => expandDepth(Infinity, true)}
                  >
                    Expand selected branch
                  </button>
                  <button
                    disabled={filtering || !activeTab.selectedKey}
                    onClick={() => expandDepth(0, true)}
                  >
                    Collapse selected branch
                  </button>
                  <button
                    disabled={!activeTab.selectedKey}
                    onClick={() =>
                      updateTab(activeTab.id, {
                        focusKey: activeTab.selectedKey,
                      })
                    }
                  >
                    Focus selected subtree
                  </button>
                  <button
                    disabled={!activeTab.selectedKey}
                    onClick={revealSelection}
                  >
                    Reveal selection
                  </button>
                  <button
                    onClick={() => {
                      updateTab(activeTab.id, {
                        focusKey: undefined,
                        selectedKey: activeTab.rootKey,
                      });
                      scrollRef.current?.scrollTo({ top: 0 });
                    }}
                  >
                    Back to root
                  </button>
                </div>
              </details>
            </div>
            {identityErrors[activeTab.connectionId] && (
              <div className="identity-hint" role="status">
                {identityErrors[activeTab.connectionId]}{' '}
                <button onClick={() => setIdentityRetry((value) => value + 1)}>
                  Retry account lookup
                </button>
              </div>
            )}
            {(filtering || activeTab.hideDone) && (
              <div className="tree-filter-state">
                <span>
                  {filtering
                    ? 'Search or filters active · Matching paths expanded'
                    : activeConnection?.provider === 'github'
                      ? 'Closed issues hidden'
                      : 'Done issues hidden'}
                </span>
                <button
                  className="tool-button"
                  onClick={() => {
                    setQueries((current) => ({
                      ...current,
                      [activeTab.id]: '',
                    }));
                    updateTab(activeTab.id, { filters: {}, hideDone: false });
                    searchRef.current?.focus({ preventScroll: true });
                  }}
                >
                  Reset filters
                </button>
              </div>
            )}
            {
              <nav className="tree-breadcrumb" aria-label="Issue ancestry">
                <span className="breadcrumb-label">Location</span>
                <button
                  aria-current={!activeTab.focusKey ? 'location' : undefined}
                  onClick={() => {
                    updateTab(activeTab.id, { focusKey: undefined });
                    scrollRef.current?.scrollTo({ top: 0 });
                  }}
                >
                  {activeTab.rootKey}
                </button>
                {breadcrumb.slice(1).map((node) => (
                  <React.Fragment key={node.issue.key}>
                    <ChevronRight size={12} />
                    <button
                      title={node.issue.summary}
                      aria-current={
                        node.issue.key === activeTab.focusKey
                          ? 'location'
                          : undefined
                      }
                      onClick={() =>
                        updateTab(activeTab.id, {
                          focusKey: node.issue.key,
                          selectedKey: node.issue.key,
                        })
                      }
                    >
                      {node.issue.key}
                    </button>
                  </React.Fragment>
                ))}
                {activeTab.focusKey && <span>Focused subtree</span>}
              </nav>
            }
            {errors.workspace && (
              <div className="error-banner" role="alert">
                <AlertCircle size={15} />
                <span>{errors.workspace}</span>
                <button
                  aria-label="Dismiss workspace save error"
                  onClick={() =>
                    setErrors((value) => {
                      const copy = { ...value };
                      delete copy.workspace;
                      return copy;
                    })
                  }
                >
                  <X size={14} />
                </button>
              </div>
            )}
            {(errors[activeTab.id] ||
              errors.edit ||
              errors.app ||
              (cooldownTimes[activeTab.connectionId] ?? 0) > syncNow) && (
              <div
                className="error-banner"
                role="alert"
                data-tree-recovery={
                  errors[activeTab.id] ? activeTab.id : undefined
                }
              >
                <AlertCircle size={15} />
                <span>
                  {(cooldownTimes[activeTab.connectionId] ?? 0) > syncNow
                    ? `${activeConnection?.provider === 'github' ? 'GitHub' : 'Jira'} rate limit reached. Refresh resumes after ${new Date(cooldownTimes[activeTab.connectionId]).toLocaleTimeString()}.`
                    : (errors.edit ?? errors[activeTab.id] ?? errors.app)}
                </span>
                {!demoMode && (
                  <button onClick={() => setDialog('setup')}>Setup help</button>
                )}
                {errors[activeTab.id] && (
                  <button
                    onClick={() => {
                      refreshButtonRef.current?.focus({ preventScroll: true });
                      void refreshTab(activeTab, true, true, true, true);
                    }}
                    disabled={
                      (!online && !demoMode) ||
                      (cooldownTimes[activeTab.connectionId] ?? 0) > syncNow ||
                      refreshing.has(activeTab.id) ||
                      loading.has(activeTab.id)
                    }
                  >
                    Retry
                  </button>
                )}
                <button
                  aria-label="Dismiss error"
                  onClick={() =>
                    setErrors((value) => {
                      const copy = { ...value };
                      delete copy.edit;
                      delete copy[activeTab.id];
                      delete copy.app;
                      return copy;
                    })
                  }
                >
                  <X size={14} />
                </button>
              </div>
            )}
            {undoState.label && (
              <div className="undo-banner" role="status">
                <span>Change saved</span>
                <button
                  aria-disabled={undoState.busy}
                  onClick={(event) => void undoFromButton(event.currentTarget)}
                >
                  {undoState.label}
                </button>
                <small>
                  {/mac/i.test(navigator.platform) ? '⌘Z' : 'Ctrl+Z'}
                </small>
              </div>
            )}
            {snapshot &&
              snapshot.issues.some(
                (issue) => !activeSeenRoot?.issues[issue.key],
              ) && (
                <div className="error-banner" role="status">
                  Unread tracking covers only retained baselines (up to 12
                  roots, 1,000 issues per root and 2 MB). Existing unread
                  baselines are kept; other issues have no change baseline. Once
                  a limit is reached, new roots or issues cannot be tracked.
                  Closing tabs or marking issues seen does not release space.
                </div>
              )}
            {((!snapshot &&
              (loading.has(activeTab.id) || refreshing.has(activeTab.id))) ||
              snapshot?.incomplete) && (
              <div
                className="error-banner"
                role="status"
                data-tree-recovery={activeTab.id}
              >
                <span>
                  {snapshot?.incomplete
                    ? `Incomplete results: ${snapshot.incomplete.reason}`
                    : 'Loading issues… Cached issues remain readable.'}
                </span>
                {loading.has(activeTab.id) || refreshing.has(activeTab.id) ? (
                  <button onClick={() => cancelTree(activeTab)}>
                    Cancel load
                  </button>
                ) : (
                  <button
                    disabled={
                      !online ||
                      (cooldownTimes[activeTab.connectionId] ?? 0) > syncNow
                    }
                    onClick={() =>
                      void refreshTab(activeTab, true, true, true, true)
                    }
                  >
                    Retry load
                  </button>
                )}
              </div>
            )}
            {snapshot?.warnings.map((warning) => (
              <div className="warning-banner" key={warning} role="status">
                <AlertCircle size={14} />
                {warning}
              </div>
            ))}
            {activeTab &&
              activeConnection &&
              (bulkIssues.length > 1 || bulkOperations[activeTab.id]) && (
                <BulkTriage
                  api={window.canopy}
                  connection={activeConnection}
                  issues={bulkIssues}
                  operation={bulkOperations[activeTab.id] ?? null}
                  onOperation={(change) => {
                    const tabId = activeTab.id;
                    setBulkOperations((current) => {
                      const next = change(current[tabId] ?? null);
                      if (next) return { ...current, [tabId]: next };
                      const copy = { ...current };
                      delete copy[tabId];
                      return copy;
                    });
                  }}
                  currentUser={currentUsers[activeConnection.id]}
                  onClear={() => setMultiSelection(null)}
                  copy={async (issues) => {
                    const result = await copySelectedIssues(
                      window.canopy,
                      issues,
                    );
                    if (!result.ok)
                      setErrors((current) => ({
                        ...current,
                        app: `Couldn’t copy selected issues: ${result.error}`,
                      }));
                    return result.ok;
                  }}
                  canUndo={(key, token) =>
                    mutations.canUndo(activeConnection.id, key, token)
                  }
                  undo={(key, token) =>
                    mutations.undo(activeConnection.id, key, token)
                  }
                  update={async (key, patch, choice, token) => {
                    const options = patch.priorityId
                      ? { priorities: choice ? [choice] : [] }
                      : patch.assigneeId
                        ? { assignees: choice ? [choice] : [] }
                        : patch.transitionId
                          ? {
                              transitions: [
                                {
                                  id: patch.transitionId,
                                  name: choice?.name ?? '',
                                  requiresFields: false,
                                  to: choice?.category
                                    ? {
                                        id: choice.id,
                                        name: choice.name,
                                        category: choice.category,
                                      }
                                    : undefined,
                                },
                              ],
                            }
                          : undefined;
                    const success = await mutations.update(
                      activeConnection.id,
                      key,
                      patch,
                      options,
                      true,
                      token,
                    );
                    if (success && patch.transitionId)
                      pickers.invalidate(activeConnection.id, key);
                    return success;
                  }}
                />
              )}
            {snapshot && activeConnection?.provider !== 'github' && (
              <div className="ranking-note" role="status">
                {view.sort.column !== 'rank'
                  ? 'Ranking is disabled while a column sort is active. Select Jira rank in View to reorder.'
                  : snapshot.ranking?.state !== 'supported'
                    ? (snapshot.ranking?.reason ??
                      'Ranking availability has not been verified. Refresh to try again.')
                    : null}
                {view.sort.column === 'priority' && !priorityOrder && (
                  <span>
                    {priorityError
                      ? ` Priority order could not be loaded: ${priorityError}`
                      : ' Loading Jira priority order…'}
                    {' Showing Jira rank until priority order is available.'}
                    {priorityError && (
                      <button onClick={retryPriorityOrder}>
                        Retry priority sort
                      </button>
                    )}
                  </span>
                )}
              </div>
            )}
            <div className="tree-with-preview">
              <div className="tree-content">
                {nextTaskOpen && snapshot && (
                  <section className="next-tasks" aria-label="Next tasks">
                    <div className="next-tasks-controls">
                      <strong>Next tasks in {activeTab.rootKey}</strong>
                      <label>
                        Order by{' '}
                        <select
                          aria-label="Order next tasks by"
                          value={nextTaskCriterion}
                          onChange={(event) =>
                            setNextTaskCriteria((current) => ({
                              ...current,
                              [activeTab.id]: event.target
                                .value as NextTaskCriterion,
                            }))
                          }
                        >
                          <option value="rank">
                            {activeConnection?.provider === 'github'
                              ? 'Tree order'
                              : 'Sibling rank'}
                          </option>
                          {activeConnection?.provider !== 'github' && (
                            <option value="priority">Jira priority</option>
                          )}
                          <option value="status">Status</option>
                          <option value="assignment">Assignment</option>
                          <option value="blocked">Blocked state</option>
                        </select>
                      </label>
                      <label className="checkbox">
                        <input
                          type="checkbox"
                          checked={Boolean(nextTaskMine[activeTab.id])}
                          disabled={
                            !currentUsers[activeTab.connectionId] &&
                            !nextTaskMine[activeTab.id]
                          }
                          onChange={(event) =>
                            setNextTaskMine((current) => ({
                              ...current,
                              [activeTab.id]: event.target.checked,
                            }))
                          }
                        />
                        Assigned to me
                      </label>
                    </div>
                    <p className="next-tasks-explanation">
                      {nextTaskCriterion === 'priority'
                        ? priorityOrder
                          ? 'Jira priority orders issues using this site’s priority order. Missing priorities follow known values.'
                          : priorityError
                            ? `Jira priority order is unavailable: ${priorityError}. Showing tree order.`
                            : 'Loading Jira priority order. Showing tree order for now.'
                        : nextTaskCriterion === 'rank'
                          ? activeConnection?.provider === 'github'
                            ? 'Tree order follows the loaded hierarchy; GitHub has no Jira sibling rank.'
                            : snapshot.warnings.some((warning) =>
                                  warning.includes(
                                    'Rank ordering is unavailable',
                                  ),
                                )
                              ? 'Jira rank ordering is unavailable. Tree order follows issue keys.'
                              : 'Sibling rank follows Jira order within each parent. Parent branches follow tree order.'
                          : nextTaskCriterion === 'status'
                            ? 'New statuses appear before in progress statuses; tree order breaks ties.'
                            : nextTaskCriterion === 'assignment'
                              ? currentUsers[activeTab.connectionId]
                                ? 'Your issues appear first, then other assigned issues, then unassigned issues; assignee name and tree order break ties.'
                                : 'Your account is unavailable. Assigned issues appear before unassigned issues; assignee name and tree order break ties.'
                              : 'Clear issues appear first, unknown blocker state next, then confirmed blocked issues.'}{' '}
                      Blocked issues always follow clear and unknown issues.{' '}
                      {activeConnection?.provider === 'github'
                        ? 'Inspect relationships to load GitHub blockers for a task.'
                        : 'Blocker state is unknown when link data or a linked blocker status is unavailable.'}{' '}
                      Inspected blockers reflect the last inspection. Inspect
                      again to refresh; tree polling does not recheck provider
                      relationships.
                      {nextTaskCriterion === 'priority' && priorityError && (
                        <button onClick={retryPriorityOrder}>
                          Retry priority order
                        </button>
                      )}
                    </p>
                    {snapshot.warnings.length > 0 && (
                      <p className="next-tasks-explanation">
                        This tree may be incomplete:{' '}
                        {snapshot.warnings.join(' ')}
                      </p>
                    )}
                    <div className="next-tasks-list">
                      {tasks.length === 0 ? (
                        <p>
                          {nextTaskMine[activeTab.id] &&
                          !currentUsers[activeTab.connectionId]
                            ? 'Your account is unavailable. Clear Assigned to me or retry account lookup.'
                            : 'No unfinished issues match this view.'}
                        </p>
                      ) : (
                        tasks.map((task, index) => (
                          <React.Fragment key={task.issue.key}>
                            {task.blocker !== tasks[index - 1]?.blocker && (
                              <div className="next-task-group">
                                {task.blocker === 'clear'
                                  ? 'No active visible blockers found'
                                  : task.blocker === 'unknown'
                                    ? 'Blocker state unknown'
                                    : 'Blocked'}
                              </div>
                            )}
                            <div className="next-task">
                              <span className="next-task-number">
                                {index + 1}
                              </span>
                              <div className="next-task-detail">
                                <div className="next-task-title">
                                  <strong>{task.issue.key}</strong>{' '}
                                  {task.issue.summary}
                                </div>
                                <div className="next-task-context">
                                  {task.parents.length > 0
                                    ? task.parents
                                        .map((parent) => parent.key)
                                        .join(' › ')
                                    : 'Root issue'}
                                  {' · '}
                                  {task.parents.length > 0
                                    ? `${activeConnection?.provider === 'github' || snapshot.warnings.some((warning) => warning.includes('Rank ordering is unavailable')) ? 'Tree position' : 'Sibling rank'} #${task.rankPath.at(-1)! + 1}`
                                    : 'Root'}
                                  {' · '}
                                  {task.issue.priority?.name ??
                                    (activeConnection?.provider === 'github'
                                      ? 'Jira priority unavailable'
                                      : 'Priority unknown')}
                                  {' · '}
                                  {task.issue.status.name}
                                  {' · '}
                                  {task.issue.assignee?.name ?? 'Unassigned'}
                                  {' · '}
                                  {task.blocker === 'blocked'
                                    ? `Blocked by ${task.blockers.join(', ')}`
                                    : task.blocker === 'unknown'
                                      ? 'Blocker state unknown'
                                      : 'No active visible blockers found'}
                                </div>
                              </div>
                              <div className="next-task-relationships">
                                {task.blockerDetails.map(
                                  (link, index, links) => (
                                    <div
                                      key={JSON.stringify([
                                        link.key,
                                        link.relationship,
                                        link.direction,
                                        links
                                          .slice(0, index)
                                          .filter(
                                            (other) =>
                                              other.key === link.key &&
                                              other.relationship ===
                                                link.relationship &&
                                              other.direction ===
                                                link.direction,
                                          ).length,
                                      ])}
                                    >
                                      <span>
                                        {activeConnection?.provider === 'github'
                                          ? 'GitHub'
                                          : activeConnection?.provider ===
                                              'jira'
                                            ? 'Jira'
                                            : 'Demo'}{' '}
                                        · {activeConnection?.name} ·{' '}
                                        {task.issue.key} blocked by {link.key} ·{' '}
                                        {link.summary}
                                        {link.statusCategory
                                          ? ''
                                          : ' · Status unknown'}
                                        {link.crossRepository
                                          ? ' · Cross-repository'
                                          : ''}
                                      </span>{' '}
                                      {link.access === 'outside-connection' ? (
                                        <span>
                                          Outside selected repositories
                                        </span>
                                      ) : (
                                        <button
                                          className="text-button"
                                          onClick={() =>
                                            jumpToRelationship(
                                              activeTab.connectionId,
                                              link.key,
                                            )
                                          }
                                        >
                                          Show blocker in tree
                                        </button>
                                      )}
                                    </div>
                                  ),
                                )}
                                {task.blockerReason && (
                                  <span role="status">
                                    {task.blockerReason}{' '}
                                  </span>
                                )}
                                {task.incomplete && (
                                  <span>
                                    Blocker information is incomplete.{' '}
                                  </span>
                                )}
                                <button
                                  className="text-button"
                                  disabled={Boolean(
                                    relationshipLoading[
                                      relationshipIdentity(
                                        activeTab.connectionId,
                                        task.issue.key,
                                      )
                                    ],
                                  )}
                                  onClick={() =>
                                    void inspectRelationships(
                                      activeTab.connectionId,
                                      task.issue.key,
                                    )
                                  }
                                >
                                  {relationshipLoading[
                                    relationshipIdentity(
                                      activeTab.connectionId,
                                      task.issue.key,
                                    )
                                  ]
                                    ? 'Loading relationships…'
                                    : 'Inspect blockers'}
                                </button>
                              </div>
                              <button
                                className="tool-button"
                                onClick={() => jumpToTask(task.issue.key)}
                                aria-label={`Show ${task.issue.key} in tree`}
                              >
                                Show in tree
                              </button>
                            </div>
                          </React.Fragment>
                        ))
                      )}
                    </div>
                  </section>
                )}
                <div
                  className="tree-scroll"
                  style={tableStyle(view) as React.CSSProperties}
                  ref={scrollRef}
                  onScroll={(event) => {
                    if (workspaceClose.current.blocked) return;
                    // Placeholder/layout scrolling must not replace a saved position
                    // before the restored tree has been rendered and positioned.
                    if (
                      !snapshot ||
                      pendingScrollRestore.current === activeTab.id
                    )
                      return;
                    scrollPositions.current.set(
                      activeTab.id,
                      event.currentTarget.scrollTop,
                    );
                    workspaceRef.current = withScrollPositions(
                      workspaceRef.current,
                      scrollPositions.current,
                    );
                    clearTimeout(scrollSaveTimer.current);
                    scrollSaveTimer.current = setTimeout(() => {
                      if (workspaceClose.current.blocked) return;
                      void saveWorkspace(workspaceRef.current).catch(
                        (error: unknown) => {
                          setErrors((current) => ({
                            ...current,
                            workspace: `Couldn’t save workspace: ${String(error)}`,
                          }));
                        },
                      );
                    }, 180);
                  }}
                >
                  <TableHeader view={view} update={updateView} />
                  {loading.has(activeTab.id) && !snapshot ? (
                    <TreeSkeleton />
                  ) : snapshotEvictions.has(activeTab.id) && !snapshot ? (
                    <EmptyState
                      icon={AlertCircle}
                      title="Snapshot released to keep memory bounded"
                      detail="Unread baselines are retained. Reload this tree when online; open drafts and the current view are protected."
                      action="Reload tree"
                      onAction={() =>
                        void refreshTab(activeTab, false, true, true, true)
                      }
                    />
                  ) : !online && !demoMode && !snapshot ? (
                    <EmptyState
                      icon={AlertCircle}
                      title="You’re offline"
                      detail="Connect to the internet, then use Refresh to load this tree. Your saved roots and settings stay here."
                      action="Setup help"
                      onAction={() => setDialog('setup')}
                    />
                  ) : errors[activeTab.id] && !snapshot ? (
                    <EmptyState
                      icon={AlertCircle}
                      title="This tree couldn’t be loaded"
                      detail={errors[activeTab.id]}
                      action="Try again"
                      onAction={() =>
                        void refreshTab(activeTab, false, true, true, true)
                      }
                    />
                  ) : shownTree ? (
                    <div
                      role="tree"
                      data-tab-id={activeTab.id}
                      aria-label={`${activeTab.rootKey} issue tree`}
                      className="issue-tree"
                    >
                      <TreeRows
                        key={activeTab.id}
                        provider={activeConnection?.provider ?? 'jira'}
                        node={shownTree}
                        currentUser={currentUsers[activeTab.connectionId]}
                        columns={view.columns}
                        rankableKeys={
                          new Set(
                            snapshot?.ranking?.state === 'supported'
                              ? snapshot.ranking.issueKeys
                              : [],
                          )
                        }
                        rankingEnabled={view.sort.column === 'rank'}
                        statusColors={statusColors}
                        depth={0}
                        expanded={expandedSet}
                        expansionLocked={filtering}
                        linkedExpanded={linkedSet}
                        onToggleLinks={(key) =>
                          updateTab(activeTab.id, {
                            linkedExpanded: linkedSet.has(key)
                              ? [...linkedSet].filter((item) => item !== key)
                              : [...linkedSet, key],
                          })
                        }
                        counts={counts}
                        seenIssues={activeSeenRoot?.issues ?? {}}
                        confirmedIssues={
                          new Map(
                            confirmedSnapshot?.issues.map((issue) => [
                              issue.key,
                              issue,
                            ]) ?? [],
                          )
                        }
                        revealedKey={
                          reveal?.tabId === activeTab.id
                            ? reveal.key
                            : undefined
                        }
                        onToggle={(key) =>
                          updateTab(activeTab.id, {
                            expanded: expandedSet.has(key)
                              ? activeTab.expanded.filter(
                                  (item) => item !== key,
                                )
                              : [...activeTab.expanded, key],
                          })
                        }
                        selectedKey={activeTab.selectedKey}
                        selectedKeys={selectedKeys}
                        suppressFocus={suppressTreeFocus}
                        onSelect={(key) => {
                          setMultiSelection(null);
                          updateTab(activeTab.id, { selectedKey: key });
                        }}
                        onMultiSelect={selectMultiple}
                        onOpenTab={(key) =>
                          openTab(activeTab.connectionId, key)
                        }
                        onOpenExternal={(key) =>
                          void openExternal(activeTab.connectionId, key)
                        }
                        onCopyLink={(key) =>
                          void copyIssueLink(activeTab.connectionId, key)
                        }
                        onPreview={(key) =>
                          setPreviewKey(
                            previewOpen && previewKey === key ? null : key,
                          )
                        }
                        menuKey={rowMenu?.issue.key}
                        onContextMenu={(issue, x, y, toggle) => {
                          updateTab(activeTab.id, { selectedKey: issue.key });
                          setRowMenu((current) =>
                            toggle && current?.issue.key === issue.key
                              ? null
                              : { issue, x, y, trigger: toggle },
                          );
                        }}
                        editor={
                          editor?.tabId === activeTab.id &&
                          editor.connectionId === activeTab.connectionId
                            ? editor
                            : null
                        }
                        beginEdit={beginEdit}
                        onOpenWorkflow={(key) => void openWorkflow(key)}
                        cancelEdit={() => setEditor(null)}
                        options={scopedOptions}
                        loadOptions={loadOptions}
                        changeAssigneeQuery={(key, query) => {
                          if (activeTab)
                            pickers.changeQuery(
                              activeTab.connectionId,
                              key,
                              query,
                            );
                        }}
                        updateIssue={updateIssue}
                        statusPaths={(issue) =>
                          activeConnection?.provider === 'jira'
                            ? pickers.paths(
                                activeTab.connectionId,
                                activeTab.rootKey,
                                issue,
                              )
                            : { routes: [], truncated: false }
                        }
                        transitionPath={transitionPath}
                        advanceEdit={advanceEdit}
                        saving={
                          new Set(
                            [...saving]
                              .filter((key) =>
                                key.startsWith(`${activeTab.connectionId}:`),
                              )
                              .map((key) =>
                                key.slice(activeTab.connectionId.length + 1),
                              ),
                          )
                        }
                        dragKey={dragKey}
                        setDragKey={setDragKey}
                        rankBefore={rankBefore}
                        keyboardRank={keyboardRank}
                        focusNeighbor={focusTreeNeighbor}
                      />
                    </div>
                  ) : tree && filtering ? (
                    <EmptyState
                      icon={Search}
                      title="No matching issues"
                      detail="Try another search or clear the filters for this root. Other roots keep their filters."
                      action="Clear search and filters"
                      onAction={() => {
                        setQueries((current) => ({
                          ...current,
                          [activeTab.id]: '',
                        }));
                        updateTab(activeTab.id, {
                          filters: {},
                          hideDone: false,
                        });
                        searchRef.current?.focus({ preventScroll: true });
                      }}
                    />
                  ) : tree && activeTab.hideDone ? (
                    <EmptyState
                      icon={Check}
                      title={
                        activeConnection?.provider === 'github'
                          ? 'All issues are closed'
                          : 'All issues are done'
                      }
                      detail={
                        activeConnection?.provider === 'github'
                          ? 'Closed issues in this tree are currently hidden.'
                          : 'Completed issues in this tree are currently hidden.'
                      }
                      action={
                        activeConnection?.provider === 'github'
                          ? 'Show closed issues'
                          : 'Show done issues'
                      }
                      onAction={() =>
                        updateTab(activeTab.id, { hideDone: false })
                      }
                    />
                  ) : (
                    <EmptyState
                      icon={Search}
                      title="No issue tree yet"
                      detail={
                        activeConnection?.provider === 'github'
                          ? 'Open a selected repository, GitHub issue URL, or owner/repo#number.'
                          : 'Open an issue key or Jira URL to see its full hierarchy.'
                      }
                      action="Open issue"
                      onAction={() => setDialog('open')}
                    />
                  )}
                </div>
                <footer className="statusbar">
                  <span className="sr-only" role="status" aria-atomic="true">
                    {savingKeys.length > 0
                      ? `Saving ${savingKeys.join(', ')}`
                      : ''}
                  </span>
                  {snapshot ? (
                    <>
                      <span>
                        {snapshot.issues.length} issue
                        {snapshot.issues.length === 1 ? '' : 's'}
                      </span>
                      <span
                        title={new Date(snapshot.fetchedAt).toLocaleString()}
                      >
                        Last updated{' '}
                        {new Date(snapshot.fetchedAt).toLocaleTimeString([], {
                          hour: '2-digit',
                          minute: '2-digit',
                        })}
                      </span>
                    </>
                  ) : (
                    <span>Not updated yet</span>
                  )}
                  {(refreshing.has(activeTab.id) ||
                    loading.has(activeTab.id)) && (
                    <span>
                      <Loader2 className="spin" size={12} /> Checking for
                      changes
                    </span>
                  )}
                  <span className="status-spacer" />
                  <span role="status" aria-label="Connection status">
                    {demoMode
                      ? 'Local sample'
                      : !online
                        ? 'Offline'
                        : (cooldownTimes[activeTab.connectionId] ?? 0) > syncNow
                          ? 'Rate limited'
                          : connectionErrors.has(activeTab.id)
                            ? 'Load failed'
                            : snapshot
                              ? 'Connected'
                              : 'Connecting'}
                  </span>
                  <span>
                    {foreground ? 'Auto-refresh 30s' : 'Background refresh'}
                  </span>
                </footer>
              </div>
              {previewPane}
            </div>
          </>
        )}
        {!activeTab &&
          !activeSavedView &&
          (history.back.length > 0 || history.forward.length > 0) && (
            <header className="toolbar">
              <button
                className="icon-button"
                aria-label="Back"
                title="Back (Alt+←)"
                disabled={!history.back.length}
                onClick={() => navigateHistory('back')}
              >
                <ArrowLeft size={16} />
              </button>
              <button
                className="icon-button"
                aria-label="Forward"
                title="Forward (Alt+→)"
                disabled={!history.forward.length}
                onClick={() => navigateHistory('forward')}
              >
                <ArrowRight size={16} />
              </button>
            </header>
          )}
        {!activeTab && !activeSavedView && (
          <>
            {errors.workspace && (
              <div className="error-banner" role="alert">
                <AlertCircle size={15} />
                <span>{errors.workspace}</span>
                <button
                  aria-label="Dismiss workspace save error"
                  onClick={() =>
                    setErrors((value) => {
                      const copy = { ...value };
                      delete copy.workspace;
                      return copy;
                    })
                  }
                >
                  <X size={14} />
                </button>
              </div>
            )}
            <Welcome
              onOpen={() => setDialog('open')}
              onConnect={() => setDialog('connect')}
              onDemo={launchDemo}
              onHelp={() => setDialog('setup')}
              onShortcuts={() => setDialog('shortcuts')}
              loading={!ready}
              demoMode={demoMode}
              hasConnections={connections.length > 0}
              error={errors.app}
            />
          </>
        )}
      </main>

      {guidedDemo && (
        <section className="demo-tour" aria-label="Canopy Electron demo">
          <div className="demo-tour-copy">
            <strong>Canopy Electron demo</strong>
            <span role="status" aria-live="polite">
              {tour?.caption ?? 'Loading the sample workspace…'}
            </span>
            {(tour?.phase === 'playing' || tour?.phase === 'paused') && (
              <span className="demo-tour-progress">
                {tour.step === 0 ? 'Starting tour' : `Step ${tour.step} of 7`}
                {tour.phase === 'paused' ? ' · Paused' : ''}
              </span>
            )}
            {(tour?.phase === 'playing' || tour?.phase === 'paused') && (
              <progress
                ref={tourProgressRef}
                className="demo-tour-meter"
                max={100}
                value={0}
                aria-label="Step progress"
              />
            )}
          </div>
          {(tour?.phase === 'playing' ||
            tour?.phase === 'paused' ||
            tour?.phase === 'complete') && (
            <div className="demo-tour-navigation">
              <button
                className="secondary"
                disabled={tour.step === 0}
                onClick={() =>
                  seekTourRef.current?.(tour.step - 1, tour.phase === 'paused')
                }
                aria-label="Previous demo step"
                title="Previous step (Left arrow)"
              >
                <ArrowLeft size={15} />
              </button>
              <button
                className="secondary"
                disabled={tour.step === 7}
                onClick={() =>
                  seekTourRef.current?.(tour.step + 1, tour.phase === 'paused')
                }
                aria-label="Next demo step"
                title="Next step (Right arrow)"
              >
                <ArrowRight size={15} />
              </button>
            </div>
          )}
          {(tour?.phase === 'playing' || tour?.phase === 'paused') && (
            <>
              <button
                className="secondary"
                data-tour-playback
                onClick={() => toggleTourPauseRef.current?.()}
              >
                {tour.phase === 'paused' ? 'Resume demo' : 'Pause demo'}
              </button>
              <button
                className="secondary"
                onClick={() => stopTourRef.current?.()}
              >
                Stop demo
              </button>
            </>
          )}
          <button
            className="secondary"
            onClick={() => seekTourRef.current?.(0, false)}
          >
            Reset and replay
          </button>
          <button
            className="secondary"
            onClick={() => void window.canopy.closeDemo()}
          >
            Close demo
          </button>
        </section>
      )}

      {tabMenu &&
        (() => {
          const tab = workspace.tabs.find((item) => item.id === tabMenu.id);
          if (!tab) return null;
          const pinned = workspace.pinnedRoots?.some((root) =>
            sameRoot(root, tab),
          );
          const action = (run: () => void) => {
            run();
            setTabMenu(null);
          };
          return (
            <div
              className="tab-context-menu"
              role="menu"
              aria-label={`Actions for ${tab.rootKey}`}
              style={{ left: tabMenu.x, top: tabMenu.y }}
              onPointerDown={(event) => event.stopPropagation()}
              onKeyDown={(event) => {
                if (
                  !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)
                )
                  return;
                event.preventDefault();
                const items = [
                  ...event.currentTarget.querySelectorAll<HTMLButtonElement>(
                    'button',
                  ),
                ];
                const index = items.indexOf(
                  document.activeElement as HTMLButtonElement,
                );
                items[
                  event.key === 'Home'
                    ? 0
                    : event.key === 'End'
                      ? items.length - 1
                      : (index +
                          (event.key === 'ArrowDown' ? 1 : -1) +
                          items.length) %
                        items.length
                ]?.focus();
              }}
            >
              <button
                autoFocus
                role="menuitem"
                onClick={() =>
                  closeTabIds(
                    workspace.tabs
                      .filter((item) => item.id !== tab.id)
                      .map((item) => item.id),
                  )
                }
              >
                Close others
              </button>
              <button
                role="menuitem"
                onClick={() =>
                  closeTabIds(
                    workspace.tabs
                      .slice(
                        workspace.tabs.findIndex((item) => item.id === tab.id) +
                          1,
                      )
                      .map((item) => item.id),
                  )
                }
              >
                Close to the right
              </button>
              <button
                role="menuitem"
                onClick={() =>
                  action(() => organize({ type: 'pin', root: tab }))
                }
              >
                {pinned ? 'Unpin root' : 'Pin root'}
              </button>
              {!demoMode && (
                <button
                  role="menuitem"
                  onClick={() =>
                    action(
                      () => void copyIssueLink(tab.connectionId, tab.rootKey),
                    )
                  }
                >
                  Copy root link
                </button>
              )}
              {!demoMode && (
                <button
                  role="menuitem"
                  onClick={() =>
                    action(
                      () => void openExternal(tab.connectionId, tab.rootKey),
                    )
                  }
                >
                  Open in{' '}
                  {connections.find((item) => item.id === tab.connectionId)
                    ?.provider === 'github'
                    ? 'GitHub'
                    : 'Jira'}
                </button>
              )}
            </div>
          );
        })()}
      {rowMenu && activeTab && (
        <RowMenu
          provider={activeConnection?.provider ?? 'jira'}
          issue={rowMenu.issue}
          position={rowMenu}
          onClose={closeRowMenu}
          onAction={(action) => {
            if (action === 'createChild')
              setChildParent({
                issue: rowMenu.issue,
                connectionId: activeTab.connectionId,
                tabId: activeTab.id,
              });
            else if (action === 'link')
              void copyIssueLink(activeTab.connectionId, rowMenu.issue.key);
            else if (action === 'open')
              void openExternal(activeTab.connectionId, rowMenu.issue.key);
            else if (action === 'brief')
              setWorkBrief({
                connectionId: activeTab.connectionId,
                issueKey: rowMenu.issue.key,
                provider: activeConnection?.provider ?? 'jira',
                knownIssues: confirmedSnapshots[activeTab.id]?.issues ?? [],
                relationships:
                  relationshipGraphs[
                    relationshipIdentity(
                      activeTab.connectionId,
                      rowMenu.issue.key,
                    )
                  ],
              });
            else void copyIssueText(rowMenu.issue, action);
          }}
        />
      )}
      {workBrief && (
        <WorkBriefDialog
          {...workBrief}
          copyTemplate={workspace.copyTemplate}
          onTemplate={(copyTemplate) =>
            setWorkspace((value) => ({ ...value, copyTemplate }))
          }
          onClose={() => setWorkBrief(null)}
        />
      )}
      {childParent && (
        <CreateChildDialog
          trackMutation={(operation) => workspaceClose.current.track(operation)}
          key={`${childParent.connectionId}:${childParent.issue.key}`}
          connectionId={childParent.connectionId}
          parent={childParent.issue}
          onClose={() => {
            setChildParent(null);
            restoreTreeFocus(childParent.issue.key);
          }}
          onOpenJira={() =>
            void openExternal(childParent.connectionId, childParent.issue.key)
          }
          onCreated={(issue) => {
            mutations.insertCreated(childParent.connectionId, issue);
            const reconcile = (current: Workspace) => ({
              ...current,
              tabs: current.tabs.map((tab) =>
                tab.id !== childParent.tabId
                  ? tab
                  : {
                      ...tab,
                      expanded: [
                        ...new Set([...tab.expanded, childParent.issue.key]),
                      ],
                      selectedKey: issue.key,
                    },
              ),
            });
            workspaceRef.current = reconcile(workspaceRef.current);
            storeWorkspace(reconcile);
            setReveal({
              tabId: childParent.tabId,
              key: issue.key,
              preserveScroll: true,
            });
            setChildParent(null);
          }}
        />
      )}
      {dialog === 'open' && (
        <OpenIssueDialog
          connections={connections}
          recentRoots={workspace.recentRoots ?? []}
          activeRoot={activeTab ?? undefined}
          initialConnectionId={setupConnectionId}
          onClose={() => {
            setSetupConnectionId(undefined);
            setDialog(null);
          }}
          onOpen={(id, key) => {
            setSetupConnectionId(undefined);
            openTab(id, key, true);
          }}
        />
      )}
      {dialog === 'connect' && (
        <ConnectDialog
          initialFocus={settingsFlow.current}
          connections={connections}
          onOpen={(id) => {
            setSetupConnectionId(id);
            setDialog('open');
          }}
          onClose={() => setDialog(null)}
          onConnected={(value) => {
            for (const tab of allRefreshTabs)
              rootRefreshes.current.forget(refreshRootKey(tab));
            forgetTabs(allRefreshTabs.map((tab) => tab.id));
            setConnections(value);
            // Token replacement can retain a connection ID. Refresh its transport
            // deadline while preserving limits on other authenticated connections.
            for (const [id, previous] of Object.entries(cooldowns.current)) {
              void window.canopy
                .syncStatus(id)
                .then((status) => {
                  if (cooldowns.current[id] !== previous) return;
                  if (status.retryAt) cooldowns.current[id] = status.retryAt;
                  else {
                    delete cooldowns.current[id];
                    const active = tabsRef.current.find(
                      (tab) =>
                        tab.id === activeIdRef.current &&
                        tab.connectionId === id,
                    );
                    if (active) deferredRefreshes.current.add(active.id);
                  }
                  setCooldownTimes({ ...cooldowns.current });
                })
                .catch(() => {});
            }
            setErrors((current) => {
              const copy = { ...current };
              delete copy.app;
              return copy;
            });
          }}
        />
      )}
      {dialog === 'setup' && (
        <Dialog
          title="Setup help"
          onClose={() => setDialog(null)}
          wide
          initialFocus
        >
          <SetupHelp
            hasConnections={connections.length > 0}
            onConnect={() => setDialog('connect')}
            onOpen={() => {
              setSetupConnectionId(undefined);
              setDialog('open');
            }}
          />
        </Dialog>
      )}
      {dialog === 'commands' && (
        <CommandDialog
          commands={commands}
          workspace={workspace}
          connections={connections}
          snapshots={{ ...snapshots, ...viewSnapshots }}
          sources={sourceTabs}
          scrollElement={scrollRef.current}
          activeRoot={activeTab ?? undefined}
          onOpen={(id, key) => openTab(id, key, true)}
          onNavigate={(entry) => {
            const target = entry.target;
            if (target.type === 'Open root' || target.type === 'Recent root') {
              openTab(target.root.connectionId, target.root.rootKey, true);
            } else if (target.type === 'Saved view') {
              setInboxOpen(false);
              setSelectedViewIssue(null);
              setWorkspace((current) => ({
                ...current,
                activeSavedViewId: target.viewId,
              }));
              setDialog(null);
            } else if (target.type === 'Loaded issue') {
              const source = target.tab;
              const existing = workspaceRef.current.tabs.find((item) =>
                sameRoot(item, source),
              );
              const tab = paletteIssueTab(
                existing ?? {
                  ...source,
                  id: source.id.startsWith('saved-view:')
                    ? crypto.randomUUID()
                    : source.id,
                },
                target.key,
                snapshots[target.tab.id] ?? viewSnapshots[target.tab.id],
              );
              navigate(tab);
              navigationReveal.current = { tabId: tab.id, key: target.key };
              setReveal({ tabId: tab.id, key: target.key });
              setDialog(null);
            }
          }}
          shortcuts={workspace.shortcuts}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === 'shortcuts' && (
        <ShortcutsDialog
          shortcuts={workspace.shortcuts}
          onChange={(shortcuts) =>
            setWorkspace((value) => ({ ...value, shortcuts }))
          }
          onClose={() => setDialog(null)}
        />
      )}
      <UpdateNotice
        updates={updates}
        onDetails={() => {
          settingsFlow.current = true;
          setDialog('settings');
        }}
      />
      {dialog === 'settings' && (
        <Dialog title="Settings" onClose={() => setDialog(null)} initialFocus>
          <Settings
            updates={<UpdateSettings updates={updates} />}
            reading={workspace.reading ?? DEFAULT_READING}
            onReading={(reading) =>
              setWorkspace((value) => ({ ...value, reading }))
            }
            onAppearance={() => setDialog('appearance')}
            onShortcuts={() => setDialog('shortcuts')}
            onBackup={() => setDialog('backup')}
            onConnect={() => setDialog('connect')}
          />
          <div className="dialog-footer">
            <button className="primary" onClick={() => setDialog(null)}>
              Done
            </button>
          </div>
        </Dialog>
      )}
      {dialog === 'support' && (
        <SupportDialog onClose={() => setDialog(null)} />
      )}
      {dialog === 'backup' && (
        <Dialog
          title="Workspace backup and transfer"
          dismissible={!workspaceTransferActive}
          onClose={() => {
            if (!workspaceTransferBusy.current) setDialog(null);
          }}
          initialFocus
          wide
        >
          <WorkspaceBackupPanel
            connections={connections}
            flush={async () => {
              if (workspaceSaveTimer.current !== null) {
                window.clearTimeout(workspaceSaveTimer.current);
                workspaceSaveTimer.current = null;
              }
              await saveWorkspace(workspaceRef.current);
            }}
            onApply={async (operation) => {
              workspaceClose.current.assertWritable();
              if (workspaceTransferBusy.current)
                throw new Error(
                  'Workspace transfer is in progress; wait for reload.',
                );
              workspaceTransferBusy.current = true;
              workspaceTransferCommitted.current = false;
              setWorkspaceTransferActive(true);
              if (workspaceSaveTimer.current !== null) {
                window.clearTimeout(workspaceSaveTimer.current);
                workspaceSaveTimer.current = null;
              }
              const failure = await workspaceClose.current.track(async () => {
                try {
                  const admitted =
                    workspaceClose.current.beginTransfer(document);
                  await operation(
                    () =>
                      saveWorkspace(
                        workspaceRef.current,
                        true,
                        workspaceClose.current.owner,
                      ),
                    async () => {
                      await admitted;
                    },
                  );
                  workspaceTransferCommitted.current = true;
                } catch (error) {
                  workspaceTransferBusy.current = false;
                  workspaceClose.current.endTransfer();
                  setWorkspaceTransferActive(false);
                  storeWorkspace((current) => ({ ...current }));
                  return { error };
                }
              });
              if (failure) throw failure.error;
              await reloadTransferredWorkspace();
            }}
          />
        </Dialog>
      )}
      {dialog === 'appearance' && (
        <AppearanceDialog
          theme={workspace.theme}
          palette={workspace.palette ?? 'default'}
          onPreview={setAppearancePreview}
          onClose={() => {
            setAppearancePreview(null);
            setDialog(null);
          }}
          onSave={(theme, palette) =>
            workspaceClose.current.track(async () => {
              appearanceSaving.current = true;
              try {
                if (workspaceSaveTimer.current !== null) {
                  window.clearTimeout(workspaceSaveTimer.current);
                  workspaceSaveTimer.current = null;
                  void saveWorkspace(workspaceRef.current).catch(() => {});
                }
                await saveWorkspace({
                  ...workspaceRef.current,
                  theme,
                  palette,
                });
                // Closing can flush before React commits this update. Preserve
                // other workspace changes made while the appearance write waited.
                workspaceRef.current = {
                  ...workspaceRef.current,
                  theme,
                  palette,
                };
                // This save was accepted before pausing; the close snapshot awaits it.
                storeWorkspace((current) => ({ ...current, theme, palette }));
                setAppearancePreview(null);
                setDialog((current) =>
                  current === 'appearance' ? null : current,
                );
              } finally {
                appearanceSaving.current = false;
              }
            })
          }
          onShortcuts={() => {
            setAppearancePreview(null);
            setDialog('shortcuts');
          }}
        />
      )}
    </div>
  );
}

function Connections({
  connections,
  demoMode,
  setConnections,
  disconnect: disconnectConnection,
  onConnect,
  onError,
}: {
  connections: Connection[];
  demoMode: boolean;
  setConnections: (value: Connection[]) => void;
  disconnect: (id: string, complete: () => void) => Promise<void>;
  onConnect: () => void;
  onError: (value: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const disconnect = async (id: string) => {
    setBusy(true);
    try {
      await disconnectConnection(id, () =>
        setConnections(connections.filter((item) => item.id !== id)),
      );
    } catch (error) {
      onError(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="connections">
      <div className="side-heading">
        <h2>Connections</h2>
        {!demoMode && (
          <button
            className="icon-button"
            onClick={onConnect}
            disabled={busy}
            aria-label="Connect Jira or GitHub"
          >
            {busy ? <Loader2 className="spin" size={14} /> : <Plus size={15} />}
          </button>
        )}
      </div>
      {connections.map((connection) => (
        <div className="connection" key={connection.id}>
          <div className={cx('connection-dot', connection.provider)} />
          <span>
            <b>{connection.name}</b>
            <small>
              {providerLabel(connection.provider)} ·{' '}
              {connection.provider === 'github'
                ? connection.repositories?.join(', ')
                : (connection.accountName ?? connection.url)}
            </small>
          </span>
          {!demoMode && (
            <button
              className="icon-button disconnect"
              title={`Disconnect ${connection.name}`}
              onClick={() => void disconnect(connection.id)}
            >
              <LogOut size={14} />
            </button>
          )}
        </div>
      ))}
      {!demoMode && connections.length === 0 && (
        <button className="connect-quiet" onClick={onConnect}>
          <LogIn size={15} />
          Connect Jira or GitHub
        </button>
      )}
    </section>
  );
}

type RowsProps = {
  provider: Connection['provider'];
  currentUser?: Choice;
  columns: TableColumn[];
  rankableKeys: Set<string>;
  rankingEnabled: boolean;
  node: IssueNode;
  statusColors: ReadonlyMap<string, string>;
  depth: number;
  expanded: Set<string>;
  expansionLocked: boolean;
  linkedExpanded: Set<string>;
  onToggleLinks: (key: string) => void;
  counts: Map<string, ReturnType<typeof childCounts>>;
  seenIssues: Record<string, SeenIssue>;
  confirmedIssues: Map<string, Issue>;
  revealedKey?: string;
  onToggle: (key: string) => void;
  selectedKey?: string;
  selectedKeys: Set<string>;
  suppressFocus: React.RefObject<boolean>;
  onSelect: (key: string) => void;
  onMultiSelect: (key: string, range: boolean, toggle: boolean) => void;
  onOpenTab: (key: string) => void;
  onOpenExternal: (key: string) => void;
  onOpenWorkflow: (key: string) => void;
  onCopyLink: (key: string) => void;
  onPreview: (key: string) => void;
  onContextMenu: (issue: Issue, x: number, y: number, toggle?: boolean) => void;
  menuKey?: string;
  editor: Editor;
  beginEdit: (key: string, field: EditField) => void;
  cancelEdit: () => void;
  changeAssigneeQuery: (key: string, query: string) => void;
  options: Record<string, PickerOptions>;
  loadOptions: (
    key: string,
    field: PickerField,
    query?: string,
    more?: boolean,
    refresh?: boolean,
  ) => Promise<void>;
  updateIssue: (key: string, patch: IssuePatch) => Promise<void>;
  statusPaths: (issue: Issue) => StatusRoutes;
  transitionPath: (issue: Issue, path: StatusPath) => Promise<void>;
  advanceEdit: (key: string, field: EditField, direction: -1 | 1) => void;
  saving: Set<string>;
  dragKey: string | null;
  setDragKey: (key: string | null) => void;
  rankBefore: (key: string, beforeKey: string) => Promise<void>;
  keyboardRank: (node: IssueNode, direction: -1 | 1) => void;
  focusNeighbor: (key: string, direction: -1 | 1, extend?: boolean) => void;
};

export function TreeRows(props: RowsProps) {
  const api = useRef<RowWindow | null>(null);
  const expanded = useMemo(() => {
    if (!props.editor) return props.expanded;
    // An open editor owns its row even if a collapse action hides its ancestry.
    const next = new Set(props.expanded);
    for (const node of ancestorPath(props.node, props.editor.key))
      next.add(node.issue.key);
    return next;
  }, [props.node, props.expanded, props.editor?.key]);
  const rows = useMemo(
    () => visibleRows(props.node, expanded),
    [props.node, expanded],
  );
  const ids = useMemo(() => rows.map((row) => row.node.issue.key), [rows]);
  const focus = (key: string, extend = false) => {
    const element = api.current?.ensure(key);
    if (!element) return;
    props.suppressFocus.current = true;
    if (extend) {
      props.onMultiSelect(key, true, false);
    } else props.onSelect(key);
    element
      .querySelector<HTMLElement>('[data-tree-key]')
      ?.focus({ preventScroll: true });
    props.suppressFocus.current = false;
  };
  return (
    <WindowedRows
      ids={ids}
      api={api}
      scrollSelector=".tree-scroll"
      pinned={[
        props.selectedKey,
        props.editor?.key,
        props.menuKey,
        props.dragKey,
        props.revealedKey,
      ]}
      renderRow={(index) => {
        const { node, depth, position, siblings } = rows[index];
        return (
          <TreeRow
            {...props}
            node={node}
            depth={props.depth + depth}
            expanded={expanded}
            position={position}
            siblings={siblings}
            focusDestination={focus}
            edgeKeys={[ids[0], ids.at(-1)!]}
            focusNeighbor={(key, direction, extend) => {
              const target = ids[ids.indexOf(key) + direction];
              if (target) focus(target, extend);
            }}
          />
        );
      }}
    />
  );
}

function TreeRow(
  props: RowsProps & {
    position: number;
    siblings: number;
    focusDestination: (key: string, extend?: boolean) => void;
    edgeKeys: [string, string];
  },
) {
  const {
    node,
    depth,
    expanded,
    onToggle,
    selectedKey,
    onSelect,
    dragKey,
    setDragKey,
    rankBefore,
    keyboardRank,
    focusNeighbor,
  } = props;
  const { issue } = node;
  const unread = unseenChanges(
    props.seenIssues[issue.key],
    props.confirmedIssues.get(issue.key) ?? issue,
  );
  const repositoryRoot =
    props.provider === 'github' && issue.type === 'Repository';
  const open = expanded.has(issue.key);
  const hasChildren = node.children.length > 0;
  const linksOpen = props.linkedExpanded.has(issue.key);
  const count = props.counts.get(issue.key);
  const rankable = depth > 0 && props.rankableKeys.has(issue.key);
  const onTreeKey = (event: React.KeyboardEvent) => {
    if (event.altKey || event.metaKey || event.ctrlKey) return;
    if (
      (event.target as HTMLElement).closest('[data-tree-key]') !==
      event.currentTarget
    )
      return;
    if (
      (event.target as HTMLElement).closest(
        'input,button,select,[role="button"]',
      )
    )
      return;
    if (event.key === 'Escape') return;
    event.stopPropagation();
    if (
      event.key === 'ContextMenu' ||
      (event.shiftKey && event.key === 'F10')
    ) {
      event.preventDefault();
      const rect = event.currentTarget.getBoundingClientRect();
      props.onContextMenu(issue, rect.left + 30, rect.top + 30);
      return;
    }
    if (event.key === 'Home' || event.key === 'End') {
      event.preventDefault();
      props.focusDestination(
        props.edgeKeys[event.key === 'Home' ? 0 : 1],
        event.shiftKey,
      );
    }
    if (event.key === 'ArrowRight' && open && node.children.length) {
      event.preventDefault();
      props.focusDestination(node.children[0].issue.key);
    }
    if (event.key === 'ArrowLeft' && !open && issue.parentKey) {
      event.preventDefault();
      props.focusDestination(issue.parentKey);
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      focusNeighbor(issue.key, 1, event.shiftKey);
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      focusNeighbor(issue.key, -1, event.shiftKey);
    }
    if (
      event.key === 'ArrowRight' &&
      hasChildren &&
      !open &&
      !props.expansionLocked
    ) {
      event.preventDefault();
      onToggle(issue.key);
    }
    if (event.key === 'ArrowLeft' && open && !props.expansionLocked) {
      event.preventDefault();
      onToggle(issue.key);
    }
    if (event.key === 'F2' || event.key === 'Enter') {
      event.preventDefault();
      if (repositoryRoot) {
        if (hasChildren && !props.expansionLocked) onToggle(issue.key);
      } else props.beginEdit(issue.key, 'summary');
    }
    if (
      event.key === ' ' &&
      !event.shiftKey &&
      event.target === event.currentTarget
    ) {
      event.preventDefault();
      if (repositoryRoot) {
        if (hasChildren && !props.expansionLocked) onToggle(issue.key);
      } else props.onPreview(issue.key);
    }
  };
  const cells: Record<TableColumn, React.ReactNode> = {
    issue: (
      <div
        className="issue-cell"
        style={{ '--depth': depth } as React.CSSProperties}
      >
        {rankable ? (
          <button
            className="grab"
            draggable={props.rankingEnabled}
            disabled={!props.rankingEnabled}
            aria-label={`Reorder ${issue.key}. Use Alt plus arrow keys to move.`}
            title={
              !props.rankingEnabled
                ? 'Select Jira rank in View to reorder'
                : 'Drag to reorder; Alt+↑/↓ also works'
            }
            onDragStart={() => setDragKey(issue.key)}
            onDragEnd={() => setDragKey(null)}
            onKeyDown={(event) => {
              if (!props.rankingEnabled || !event.altKey) return;
              if (event.key === 'ArrowUp') {
                event.preventDefault();
                keyboardRank(node, -1);
              }
              if (event.key === 'ArrowDown') {
                event.preventDefault();
                keyboardRank(node, 1);
              }
            }}
          >
            <GripVertical size={14} />
          </button>
        ) : (
          <span className="grab-placeholder" aria-hidden="true" />
        )}
        {hasChildren ? (
          <button
            className="disclosure"
            aria-label={open ? `Collapse ${issue.key}` : `Expand ${issue.key}`}
            aria-expanded={open}
            disabled={props.expansionLocked}
            title={
              props.expansionLocked
                ? 'Matching paths expand automatically'
                : undefined
            }
            onClick={() =>
              hasChildren && !props.expansionLocked && onToggle(issue.key)
            }
          >
            {open ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
          </button>
        ) : (
          <span className="disclosure placeholder" aria-hidden="true" />
        )}
        <span
          title={issue.type}
          className={cx(
            'type-icon',
            `type-${issue.type.toLowerCase().replace(/\s/g, '-')}`,
          )}
        >
          {issue.type.slice(0, 1).toUpperCase()}
        </span>
        <div className="issue-title">
          {props.provider === 'demo' ? (
            <span className="key">{issue.key}</span>
          ) : (
            <button
              className="key"
              onClick={() => props.onOpenExternal(issue.key)}
              title={`Open in ${props.provider === 'github' ? 'GitHub' : 'Jira'}`}
            >
              {issue.key}
            </button>
          )}
          {props.provider !== 'demo' && (
            <button
              className="copy-key"
              onClick={() => props.onCopyLink(issue.key)}
              title={`Copy link to ${issue.key}`}
              aria-label={`Copy link to ${issue.key}`}
            >
              <Copy size={11} />
            </button>
          )}
          {repositoryRoot ? (
            <span className="summary">{issue.summary}</span>
          ) : props.editor?.key === issue.key &&
            props.editor.field === 'summary' ? (
            <SummaryEditor
              provider={props.provider}
              issue={issue}
              save={props.updateIssue}
              cancel={props.cancelEdit}
            />
          ) : props.provider !== 'demo' ? (
            <button
              className="summary"
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  props.beginEdit(issue.key, 'summary');
                }
              }}
              onDoubleClick={() => props.beginEdit(issue.key, 'summary')}
              onClick={(event) => {
                if (event.metaKey || event.ctrlKey || event.shiftKey)
                  props.onMultiSelect(
                    issue.key,
                    event.shiftKey,
                    event.metaKey || event.ctrlKey,
                  );
                else onSelect(issue.key);
              }}
              title={`${issue.summary} — Double-click to edit`}
              aria-label={issue.summary}
            >
              {issue.summary}
            </button>
          ) : (
            <span className="summary">{issue.summary}</span>
          )}
        </div>
        {!open && count && count.total > 0 && (
          <span
            className="child-count"
            title={`${count.open} open / ${count.total} total direct children; ${count.descendants} total descendants`}
          >
            {count.open}/{count.total} children
          </span>
        )}
        {issue.links.length > 0 && (
          <button
            className={cx('link-count', linksOpen && 'active')}
            onClick={() => props.onToggleLinks(issue.key)}
            aria-expanded={linksOpen}
            aria-label={`${linksOpen ? 'Hide' : 'Show'} ${issue.links.length} linked issue${issue.links.length === 1 ? '' : 's'} for ${issue.key}`}
            title={`${issue.links.length} linked issue${issue.links.length === 1 ? '' : 's'}`}
          >
            <Link2 size={12} />
            {issue.links.length}
          </button>
        )}
      </div>
    ),
    priority: repositoryRoot ? null : (
      <FieldCell
        label={`Edit priority for ${issue.key}`}
        active={
          props.editor?.key === issue.key && props.editor.field === 'priority'
        }
        onEdit={() => props.beginEdit(issue.key, 'priority')}
      >
        <ChoiceEditor
          active={
            props.editor?.key === issue.key && props.editor.field === 'priority'
          }
          value={issue.priority}
          choices={props.options[issue.key]?.priorities}
          state={props.options[issue.key]?.priority}
          retry={() =>
            void props.loadOptions(issue.key, 'priority', '', false, true)
          }
          className={`priority ${priorityTone(issue.priority?.name)}`}
          empty="No priority"
          onSave={(id) => void props.updateIssue(issue.key, { priorityId: id })}
          onCancel={props.cancelEdit}
        />
      </FieldCell>
    ),
    assignee: repositoryRoot ? null : (
      <FieldCell
        label={`Edit assignee for ${issue.key}`}
        active={
          props.editor?.key === issue.key && props.editor.field === 'assignee'
        }
        onEdit={() => props.beginEdit(issue.key, 'assignee')}
      >
        <AssigneeEditor
          provider={props.provider}
          currentUser={props.currentUser}
          active={
            props.editor?.key === issue.key && props.editor.field === 'assignee'
          }
          issue={issue}
          choices={props.options[issue.key]?.assignees}
          resultQuery={props.options[issue.key]?.assigneeResultQuery}
          state={props.options[issue.key]?.assignee}
          hasMore={props.options[issue.key]?.nextStartAt !== undefined}
          changeQuery={(query) => props.changeAssigneeQuery(issue.key, query)}
          search={(query, more, refresh) =>
            props.loadOptions(issue.key, 'assignee', query, more, refresh)
          }
          save={(id) => void props.updateIssue(issue.key, { assigneeId: id })}
        />
      </FieldCell>
    ),
    status: repositoryRoot ? null : (
      <FieldCell
        label={`Edit status for ${issue.key}`}
        active={
          props.editor?.key === issue.key && props.editor.field === 'status'
        }
        onEdit={() => props.beginEdit(issue.key, 'status')}
      >
        <StatusEditor
          color={props.statusColors.get(issue.status.id)}
          active={
            props.editor?.key === issue.key && props.editor.field === 'status'
          }
          issue={issue}
          openWorkflow={() => props.onOpenWorkflow(issue.key)}
          choices={props.options[issue.key]?.transitions}
          paths={
            props.editor?.key === issue.key && props.editor.field === 'status'
              ? props.statusPaths(issue)
              : { routes: [], truncated: false }
          }
          state={props.options[issue.key]?.status}
          retry={() =>
            void props.loadOptions(issue.key, 'status', '', false, true)
          }
          save={(id) => void props.updateIssue(issue.key, { transitionId: id })}
          savePath={(path) => void props.transitionPath(issue, path)}
        />
      </FieldCell>
    ),
  };
  return (
    <div
      role="treeitem"
      className={depth > 0 ? 'tree-branch' : undefined}
      style={{ '--branch-depth': depth - 1 } as React.CSSProperties}
      data-tree-parent={issue.parentKey}
      aria-level={depth + 1}
      aria-posinset={props.position}
      aria-setsize={props.siblings}
      aria-expanded={hasChildren ? open : undefined}
      aria-label={`${issue.key}: ${issue.summary}`}
      aria-selected={
        props.selectedKeys.size > 0
          ? props.selectedKeys.has(issue.key)
          : selectedKey === issue.key
      }
      data-tree-key={issue.key}
      tabIndex={
        selectedKey === issue.key || (!selectedKey && depth === 0) ? 0 : -1
      }
      onFocus={(event) => {
        event.stopPropagation();
        if (
          event.target === event.currentTarget &&
          !props.suppressFocus.current
        )
          onSelect(issue.key);
      }}
      onPointerDownCapture={(event) => {
        if (
          event.metaKey ||
          event.ctrlKey ||
          event.shiftKey ||
          (event.target as HTMLElement).closest('.disclosure')
        )
          props.suppressFocus.current = true;
      }}
      onClick={(event) => {
        event.stopPropagation();
        const target = event.target as HTMLElement;
        if (!target.closest('input,button,select,[role="button"]')) {
          if (event.metaKey || event.ctrlKey || event.shiftKey)
            props.onMultiSelect(
              issue.key,
              event.shiftKey,
              event.metaKey || event.ctrlKey,
            );
          else onSelect(issue.key);
        }
        props.suppressFocus.current = false;
      }}
      onKeyDown={onTreeKey}
      onKeyDownCapture={(event) => {
        if (
          (event.target as HTMLElement).closest('[data-tree-key]') !==
            event.currentTarget ||
          props.editor?.key !== issue.key
        )
          return;
        if (event.key === 'Escape' && props.editor.field !== 'summary') {
          event.preventDefault();
          event.stopPropagation();
          props.cancelEdit();
          (event.target as HTMLElement)
            .closest<HTMLElement>('.field-cell')
            ?.focus();
        }
        if (
          event.key === 'Tab' &&
          !event.ctrlKey &&
          !event.metaKey &&
          !event.altKey
        ) {
          event.preventDefault();
          event.stopPropagation();
          const field = props.editor.field;
          (event.target as HTMLElement).blur();
          props.advanceEdit(issue.key, field, event.shiftKey ? -1 : 1);
        }
      }}
    >
      <div
        className={cx(
          'issue-row',
          (props.selectedKeys.size > 0
            ? props.selectedKeys.has(issue.key)
            : selectedKey === issue.key) && 'selected',
          props.selectedKeys.size > 1 &&
            props.selectedKeys.has(issue.key) &&
            'multi-selected',
          props.editor?.key === issue.key && 'editing',
          props.revealedKey === issue.key && 'revealed',
          props.rankingEnabled &&
            dragKey &&
            dragKey !== issue.key &&
            'drop-ready',
        )}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
          props.onContextMenu(issue, event.clientX, event.clientY);
        }}
        onDragOver={(event) => {
          if (props.rankingEnabled && dragKey && dragKey !== issue.key)
            event.preventDefault();
        }}
        onDrop={(event) => {
          event.preventDefault();
          if (props.rankingEnabled && dragKey)
            void rankBefore(dragKey, issue.key);
          setDragKey(null);
        }}
      >
        {props.columns.map((column) => (
          <React.Fragment key={column}>{cells[column]}</React.Fragment>
        ))}
        {(unread.fields.length > 0 || unread.comments > 0) && (
          <span
            className="unread-badge"
            aria-label={`Unseen changes on ${issue.key}`}
            title="Unseen changes"
          >
            ●
          </span>
        )}
        <div className="row-actions">
          <button
            className="icon-button row-menu-trigger"
            data-row-menu-trigger
            aria-expanded={props.menuKey === issue.key}
            aria-label={`Actions for ${issue.key}`}
            aria-haspopup="menu"
            title={`Actions for ${issue.key}`}
            onClick={(event) => {
              const rect = event.currentTarget.getBoundingClientRect();
              props.onContextMenu(issue, rect.left, rect.bottom, true);
            }}
          >
            <MoreHorizontal size={14} />
          </button>
          {props.saving.has(issue.key) ? (
            <Loader2
              className="spin"
              size={14}
              aria-label={`Saving ${issue.key}`}
            />
          ) : props.provider !== 'demo' ? (
            <button
              className="icon-button"
              title={`Open in ${props.provider === 'github' ? 'GitHub' : 'Jira'}`}
              onClick={() => props.onOpenExternal(issue.key)}
            >
              <ExternalLink size={14} />
            </button>
          ) : null}
        </div>
      </div>
      {linksOpen && (
        <LinkedIssues
          issue={issue}
          depth={depth}
          openTab={props.onOpenTab}
          openExternal={props.onOpenExternal}
          provider={props.provider}
        />
      )}
    </div>
  );
}

function FieldCell({
  active,
  onEdit,
  label,
  children,
}: {
  active: boolean;
  onEdit: () => void;
  label: string;
  children: React.ReactNode;
}) {
  const element = useRef<HTMLDivElement>(null);
  const wasActive = useRef(false);
  useLayoutEffect(() => {
    if (
      active &&
      (!wasActive.current || document.activeElement === document.body) &&
      !element.current?.contains(document.activeElement)
    )
      element.current?.focus();
    wasActive.current = active;
  });
  return (
    <div
      ref={element}
      className={cx('field-cell', active && 'editing')}
      role={active ? undefined : 'button'}
      tabIndex={active ? -1 : 0}
      aria-label={active ? undefined : label}
      onClick={() => !active && onEdit()}
      onKeyDown={(event) => {
        if (
          active &&
          event.target === event.currentTarget &&
          ['Enter', ' ', 'ArrowDown', 'ArrowUp'].includes(event.key)
        ) {
          event.preventDefault();
          event.stopPropagation();
        }
        if (!active && (event.key === 'Enter' || event.key === ' ')) {
          event.preventDefault();
          onEdit();
        }
      }}
    >
      {children}
    </div>
  );
}

function SummaryEditor({
  provider,
  issue,
  save,
  cancel,
}: {
  provider: Connection['provider'];
  issue: Issue;
  save: (key: string, patch: IssuePatch) => Promise<void>;
  cancel: () => void;
}) {
  const [value, setValue] = useState(issue.summary);
  const committed = useRef(false);
  const inputRef = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    const input = inputRef.current;
    const container = input?.parentElement;
    const tree = container?.closest('[role="tree"]');
    const tabId = tree?.getAttribute('data-tab-id');
    return () => {
      if (document.activeElement !== input) return;
      requestAnimationFrame(() => {
        if (
          container?.isConnected &&
          tree?.getAttribute('data-tab-id') === tabId &&
          document.activeElement === document.body
        )
          (
            container.querySelector<HTMLButtonElement>('button.summary') ??
            container.closest<HTMLElement>('[data-tree-key]')
          )?.focus({ preventScroll: true });
      });
    };
  }, []);
  const submit = () => {
    if (committed.current) return;
    committed.current = true;
    const summary = value.trim();
    if (summary && summary !== issue.summary)
      void save(issue.key, { summary }).finally(() => {
        committed.current = false;
      });
    else cancel();
  };
  return (
    <input
      ref={inputRef}
      autoFocus
      className="summary-input"
      value={value}
      onChange={(event) => setValue(event.target.value)}
      onBlur={submit}
      onKeyDown={(event) => {
        if (event.key === 'Enter' && value.trim()) submit();
        if (event.key === 'Escape') {
          committed.current = true;
          cancel();
        }
      }}
      aria-label={`${provider === 'github' ? 'Title' : 'Summary'} for ${issue.key}`}
    />
  );
}

function PickerFeedback({
  state,
  retry,
}: {
  state?: FieldLoad;
  retry: () => void;
}) {
  return (
    <>
      {state?.loading && (
        <span className="choice-loading" role="status">
          <Loader2 className="spin" size={13} />
          {state.validating ? 'Checking assignment…' : 'Loading…'}
        </span>
      )}
      {state?.error && (
        <div className="picker-error" role="alert">
          <span>{state.error}</span>
          <button onClick={retry}>Retry</button>
        </div>
      )}
    </>
  );
}
function ChoiceEditor({
  active,
  value,
  choices,
  state,
  retry,
  className,
  empty,
  onSave,
  onCancel,
}: {
  active: boolean;
  value: Choice | null;
  choices?: Choice[];
  state?: FieldLoad;
  retry: () => void;
  className: string;
  empty: string;
  onSave: (id: string) => void;
  onCancel: () => void;
}) {
  if (!active) return <span className={className}>{value?.name ?? empty}</span>;
  return (
    <div className="priority-editor">
      <PickerFeedback state={state} retry={retry} />
      {!state?.loading && !state?.error && choices?.length === 0 && (
        <span className="no-choices">No editable priorities available</span>
      )}
      {choices && !state?.error && !state?.loading && choices.length > 0 && (
        <select
          autoFocus
          value={value?.id ?? ''}
          onChange={(event) => onSave(event.target.value)}
          onBlur={onCancel}
          aria-label="Choose value"
        >
          <option value="" disabled>
            {empty}
          </option>
          {choices.map((choice) => (
            <option value={choice.id} key={choice.id}>
              {choice.name}
            </option>
          ))}
        </select>
      )}
      {(state?.error || choices?.length === 0) && (
        <button onClick={onCancel}>Cancel</button>
      )}
    </div>
  );
}

function navigateChoices(event: React.KeyboardEvent, selector: string) {
  if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
  const choices = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(selector),
  ];
  if (!choices.length) return;
  event.preventDefault();
  event.stopPropagation();
  const current = choices.indexOf(event.target as HTMLElement);
  const next =
    current < 0
      ? event.key === 'ArrowDown'
        ? 0
        : choices.length - 1
      : (current + (event.key === 'ArrowDown' ? 1 : -1) + choices.length) %
        choices.length;
  choices[next].focus();
}

function AssigneeEditor({
  provider,
  currentUser,
  active,
  issue,
  choices,
  resultQuery,
  state,
  hasMore,
  search,
  changeQuery,
  save,
}: {
  provider: Connection['provider'];
  currentUser?: Choice;
  active: boolean;
  issue: Issue;
  choices?: Choice[];
  resultQuery?: string;
  state?: FieldLoad;
  hasMore: boolean;
  changeQuery: (query: string) => void;
  search: (query: string, more?: boolean, refresh?: boolean) => Promise<void>;
  save: (id: string | null) => void;
}) {
  const [query, setQuery] = useState('');
  const previousQuery = useRef('');
  const queryChanged = useRef(false);
  const searchTimer = useRef<number | undefined>(undefined);
  useEffect(() => {
    if (!active) {
      setQuery('');
      previousQuery.current = '';
      queryChanged.current = false;
    }
  }, [active]);
  useEffect(() => {
    if (!active || !queryChanged.current) return;
    if (query === previousQuery.current) {
      queryChanged.current = false;
      void search(query);
      return;
    }
    const timer = window.setTimeout(() => {
      queryChanged.current = false;
      previousQuery.current = query;
      void search(query);
    }, 250);
    searchTimer.current = timer;
    return () => window.clearTimeout(timer);
  }, [active, query]);
  const choose = (id: string | null) => {
    window.clearTimeout(searchTimer.current);
    queryChanged.current = false;
    save(id);
  };
  if (!active)
    return (
      <span className="assignee">
        <AssigneeAvatar assignee={issue.assignee} />
        <span>{issue.assignee?.name ?? 'Unassigned'}</span>
      </span>
    );
  const visible =
    resultQuery === query
      ? choices
      : choices?.filter((choice) =>
          choice.name.toLowerCase().includes(query.trim().toLowerCase()),
        );
  const more = () => {
    if (hasMore && !state?.loading && !state?.error) void search(query, true);
  };
  return (
    <div
      className="popover assignee-popover"
      onKeyDown={(event) =>
        navigateChoices(event, 'input, button:not(:disabled)')
      }
    >
      <input
        autoFocus
        value={query}
        onChange={(event) => {
          queryChanged.current = true;
          setQuery(event.target.value);
          changeQuery(event.target.value);
        }}
        placeholder="Search people…"
        aria-label="Search assignees"
      />
      <button
        disabled={
          !currentUser ||
          issue.assignee?.id === currentUser.id ||
          state?.validating
        }
        title={
          !currentUser
            ? 'Your account is not available yet. Retry the account lookup.'
            : undefined
        }
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => currentUser && choose(currentUser.id)}
      >
        <AssigneeAvatar assignee={currentUser ?? null} />
        {currentUser && issue.assignee?.id === currentUser.id ? (
          <>
            Assigned to me <Check size={13} />
          </>
        ) : (
          'Assign to me'
        )}
      </button>
      <div
        className="choice-list"
        onScroll={(event) => {
          const list = event.currentTarget;
          if (list.scrollTop + list.clientHeight >= list.scrollHeight - 8)
            more();
        }}
      >
        <button
          disabled={state?.validating}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => choose(null)}
        >
          <AssigneeAvatar assignee={null} />
          Unassigned
        </button>
        {visible?.map((choice) => (
          <button
            key={choice.id}
            disabled={state?.validating}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => choose(choice.id)}
          >
            <AssigneeAvatar assignee={choice} />
            {choice.name}
            {issue.assignee?.id === choice.id && <Check size={13} />}
          </button>
        ))}
        {!state?.loading && !state?.error && visible?.length === 0 && (
          <span className="no-choices">
            {provider === 'github'
              ? hasMore
                ? 'Search incomplete. Load more people to continue searching.'
                : 'No matching assignable people found.'
              : 'No people found in these results'}
          </span>
        )}
        <PickerFeedback
          state={state}
          retry={() => void search(query, false, true)}
        />
        {hasMore && (
          <button
            disabled={state?.loading || Boolean(state?.error)}
            onClick={more}
          >
            Load more people
          </button>
        )}
      </div>
      <p className="picker-note">
        {provider === 'github'
          ? 'GitHub checks assignment eligibility for this repository when selected. Search scans up to 500 people for up to five seconds at a time. Load more to continue when results are incomplete.'
          : 'Recent people are suggestions; Jira checks assignment for this issue when selected. Search covers only Jira’s first 1,000 users and may be incomplete.'}
      </p>
    </div>
  );
}

function StatusEditor({
  state,
  retry,
  color,
  active,
  issue,
  choices,
  paths,
  save,
  savePath,
  openWorkflow,
}: {
  color?: string;
  active: boolean;
  issue: Issue;
  choices?: EditOptions['transitions'];
  paths: StatusRoutes;
  state?: FieldLoad;
  retry: () => void;
  save: (id: string) => void;
  savePath: (path: StatusPath) => void;
  openWorkflow: () => void;
}) {
  const menuRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!active) return;
    const menu = menuRef.current;
    const cell = menu?.closest<HTMLElement>('.field-cell');
    const scroller = menu?.closest<HTMLElement>('.tree-scroll');
    if (!menu || !cell) return;
    const position = () => {
      const cellBounds = cell.getBoundingClientRect();
      const scrollBounds = scroller?.getBoundingClientRect();
      const top = Math.max(0, scrollBounds?.top ?? 0);
      const bottom = Math.min(
        window.innerHeight,
        scrollBounds?.bottom ?? window.innerHeight,
      );
      const above = Math.max(0, cellBounds.top - top - 4);
      const below = Math.max(0, bottom - cellBounds.bottom - 4);
      const placeAbove = menu.scrollHeight > below && above > below;
      menu.classList.toggle('above', placeAbove);
      menu.style.maxHeight = `${Math.floor(placeAbove ? above : below)}px`;
    };
    position();
    window.addEventListener('resize', position);
    scroller?.addEventListener('scroll', position);
    return () => {
      window.removeEventListener('resize', position);
      scroller?.removeEventListener('scroll', position);
    };
  }, [active, choices, paths, state]);
  if (!active)
    return (
      <span className="status" style={{ backgroundColor: color }}>
        {issue.status.name}
      </span>
    );
  return (
    <div
      ref={menuRef}
      className="popover status-popover"
      role="menu"
      onKeyDown={(event) =>
        navigateChoices(event, '[role="menuitem"]:not(:disabled)')
      }
    >
      <PickerFeedback state={state} retry={retry} />
      {!state?.loading && !state?.error && choices && choices.length > 0 && (
        <span className="status-section">Direct transitions</span>
      )}
      {!state?.loading && !state?.error && choices?.length === 0 && (
        <span className="no-choices">No transitions available</span>
      )}
      {!state?.error &&
        !state?.loading &&
        choices?.map((choice) => (
          <div className="workflow-choice" key={choice.id}>
            <button
              role="menuitem"
              autoFocus={
                choice === choices?.find((value) => !value.requiresFields)
              }
              disabled={choice.requiresFields}
              title={
                choice.requiresFields
                  ? 'This transition requires fields that Canopy Electron does not edit yet.'
                  : undefined
              }
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => save(choice.id)}
            >
              <span className="status-transition-label">
                {choice.name}
                {choice.to && choice.to.name !== choice.name && (
                  <small className="status-destination">
                    → {choice.to.name}
                  </small>
                )}
              </span>
              {choice.requiresFields && <small>Requires fields</small>}
            </button>
            {choice.requiresFields && (
              <button
                role="menuitem"
                autoFocus={
                  choice === choices?.[0] &&
                  choices.every((value) => value.requiresFields)
                }
                aria-label={`Open ${issue.key} in Jira for ${choice.name}`}
                onMouseDown={(event) => event.preventDefault()}
                onClick={openWorkflow}
              >
                Open in Jira
              </button>
            )}
          </div>
        ))}
      {!state?.error && !state?.loading && paths.routes.length > 0 && (
        <>
          <span className="status-section">Multi-step destinations</span>
          {paths.routes.map((path) => (
            <button
              key={JSON.stringify(
                path.steps.map((step) => [step.id, step.to.id]),
              )}
              role="menuitem"
              title="Each step is checked in Jira before it runs. Undo may stop if a reverse transition is unavailable."
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => savePath(path)}
            >
              <span>
                {path.destination.name} · {path.steps.length} steps
                <small className="status-path">
                  {[
                    issue.status.name,
                    ...path.steps.map((step) => step.to.name),
                  ].join(' → ')}
                </small>
              </span>
            </button>
          ))}
          <p className="picker-note">
            Jira checks each step. The path may stop partway; Undo requires
            available reverse transitions.
          </p>
          {paths.truncated && (
            <p className="picker-note">More routes may exist in Jira.</p>
          )}
        </>
      )}
    </div>
  );
}

function LinkedIssues({
  issue,
  depth,
  openTab,
  openExternal,
  provider,
}: {
  issue: Issue;
  depth: number;
  openTab: (key: string) => void;
  openExternal: (key: string) => void;
  provider: Connection['provider'];
}) {
  const groups = issue.links.reduce<Record<string, typeof issue.links>>(
    (all, link) => {
      (all[link.relationship] ??= []).push(link);
      return all;
    },
    {},
  );
  return (
    <div
      className="linked-panel"
      style={{ '--depth': depth } as React.CSSProperties}
    >
      <div className="linked-rail" />
      <div className="linked-content">
        <span className="preview-hint">
          Linked issue references · separate from hierarchy children
        </span>
        {Object.entries(groups).map(([relationship, links]) => (
          <div className="link-group" key={relationship}>
            <span className="relationship">{relationship}</span>
            {(links ?? []).map((link) => (
              <div className="linked-row" key={`${relationship}-${link.key}`}>
                <Link2 size={12} />
                {provider === 'demo' ? (
                  <span className="key">{link.key}</span>
                ) : (
                  <button
                    className="key"
                    onClick={() => openExternal(link.key)}
                  >
                    {link.key}
                  </button>
                )}
                <span title={link.summary}>{link.summary}</span>
                <button
                  className="open-linked"
                  onClick={() => openTab(link.key)}
                  title="Open tree in new tab"
                >
                  <Plus size={13} />
                  Open tree
                </button>
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

function ConnectDialog({
  initialFocus,
  onClose,
  onConnected,
  onOpen,
  connections,
}: {
  onClose: () => void;
  onConnected: (connections: Connection[]) => void;
  initialFocus?: boolean;
  onOpen: (id: string) => void;
  connections: Connection[];
}) {
  const isOpen = useRef(true);
  useEffect(() => {
    isOpen.current = true;
    return () => {
      isOpen.current = false;
    };
  }, []);
  const close = () => {
    isOpen.current = false;
    onClose();
  };
  const [verified, setVerified] = useState<Connection>();
  const completed = (value: Connection[], oauth = false) => {
    const match = verifiedSetupConnection(value, connections, {
      provider,
      siteUrl,
      repositories,
      oauth,
    });
    setVerified(match);
    setToken('');
    setGithubToken('');
    onConnected(value);
    if (!match)
      setError(
        'Connection saved. Close setup and use Open issue to choose a root on the saved connection.',
      );
  };
  const [siteUrl, setSiteUrl] = useState('');
  const [provider, setProvider] = useState<'jira' | 'github'>('jira');
  const [repositories, setRepositories] = useState('');
  const [githubToken, setGithubToken] = useState('');
  const [email, setEmail] = useState('');
  const [token, setToken] = useState('');
  const [scoped, setScoped] = useState(true);
  const [busy, setBusy] = useState<'token' | 'oauth' | null>(null);
  const [error, setError] = useState('');
  const clearError = () => setError('');
  const verify = (operation: () => Promise<Connection[]>, oauth = false) =>
    runSetupVerification(operation, {
      isOpen: () => isOpen.current,
      success: (value) => completed(value, oauth),
      failure: (reason) =>
        setError(reason instanceof Error ? reason.message : String(reason)),
      settled: () => setBusy(null),
    });
  const connectToken = async () => {
    if (!siteUrl.trim() || !email.trim() || !token) {
      setError('Enter your Jira site, Atlassian email, and API token.');
      return;
    }
    setBusy('token');
    setError('');
    await verify(() =>
      window.canopy.connect({
        siteUrl: siteUrl.trim(),
        email: email.trim(),
        token,
        scoped,
      }),
    );
  };
  const connectOauth = async () => {
    setBusy('oauth');
    setError('');
    await verify(() => window.canopy.connect(), true);
  };
  const connectGithub = async () => {
    setBusy('token');
    setError('');
    await verify(() =>
      window.canopy.connectGithub({
        token: githubToken,
        repositories: repositories.split(/[\s,]+/).filter(Boolean),
      }),
    );
  };
  if (verified)
    return (
      <Dialog title="Connection verified" onClose={close}>
        <div className="connect-dialog">
          <p role="status">
            {verified.name} is saved securely. Choose a first root to start your
            workspace.
          </p>
          <p>
            {verified.provider === 'github'
              ? 'Open a selected repository to see its issues, or enter owner/repo#number for one issue tree.'
              : 'Enter a Jira issue key or browse URL, or search by summary to open an epic, story, or task as a root.'}
          </p>
          <p>
            Closing setup keeps this connection available. You can revisit Setup
            help from the sidebar.
          </p>
          <div className="dialog-footer">
            <button className="secondary" onClick={close}>
              Later
            </button>
            <button className="primary" onClick={() => onOpen(verified.id)}>
              Open first root
            </button>
          </div>
        </div>
      </Dialog>
    );
  return (
    <Dialog
      title={`Connect ${provider === 'github' ? 'GitHub' : 'Jira'}`}
      initialFocus={initialFocus}
      onClose={close}
      wide
    >
      <div className="connect-dialog">
        <p className="dialog-note">
          1. Choose provider · 2. Prepare token · 3. Verify connection · 4. Open
          a root
        </p>
        {busy && (
          <p role="status" className="dialog-note">
            You can close setup while verification continues. A verified
            connection may still be saved. Reopen setup to reload saved
            connections; your workspace stays in place.
          </p>
        )}
        <div className="connect-provider" role="group" aria-label="Provider">
          <button
            disabled={Boolean(busy)}
            aria-pressed={provider === 'jira'}
            className={provider === 'jira' ? 'primary' : 'secondary'}
            onClick={() => {
              setProvider('jira');
              setError('');
            }}
          >
            Jira
          </button>
          <button
            disabled={Boolean(busy)}
            aria-pressed={provider === 'github'}
            className={provider === 'github' ? 'primary' : 'secondary'}
            onClick={() => {
              setProvider('github');
              setError('');
            }}
          >
            GitHub
          </button>
        </div>
        <details>
          <summary>Token permissions and verification</summary>
          <TokenPermissions provider={provider} />
        </details>
        {provider === 'github' ? (
          <>
            <p className="connect-lead">
              Use a fine-grained personal access token with Issues read and
              write permission on the selected repositories.
            </p>
            <label>
              <span>Repositories</span>
              <textarea
                value={repositories}
                onChange={(event) => setRepositories(event.target.value)}
                placeholder="owner/repo-one, owner/repo-two"
              />
              <small>
                Enter the repositories selected for this connection, separated
                by commas or spaces. Use one owner per connection. Canopy
                Electron verifies issue access before saving.
              </small>
            </label>
            <label>
              <span>Fine-grained token</span>
              <input
                type="password"
                autoComplete="off"
                value={githubToken}
                onChange={(event) => setGithubToken(event.target.value)}
                placeholder="Paste your token"
              />
              <small>Stored in your operating system keychain.</small>
            </label>
            {error && (
              <p className="dialog-error" role="alert">
                {error}
              </p>
            )}
            <div className="connect-actions">
              <button
                className="primary"
                disabled={
                  Boolean(busy) || !repositories.trim() || !githubToken.trim()
                }
                onClick={() => void connectGithub()}
              >
                {busy ? 'Verifying…' : 'Verify and save GitHub'}
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="connect-lead">
              Use an Atlassian API token for a direct connection to your Jira
              Cloud site.
            </p>
            <label>
              <span>Jira site URL</span>
              <input
                autoFocus
                inputMode="url"
                autoComplete="url"
                placeholder="https://your-team.atlassian.net"
                value={siteUrl}
                onChange={(event) => {
                  setSiteUrl(event.target.value);
                  clearError();
                }}
              />
              <small>The address you use to open Jira.</small>
            </label>
            <label>
              <span>Atlassian email</span>
              <input
                type="email"
                autoComplete="username"
                placeholder="you@company.com"
                value={email}
                onChange={(event) => {
                  setEmail(event.target.value);
                  clearError();
                }}
              />
              <small>
                The email for the Atlassian account that created the token.
              </small>
            </label>
            <label>
              <span>API token</span>
              <input
                type="password"
                autoComplete="off"
                placeholder="Paste your token"
                value={token}
                onChange={(event) => {
                  setToken(event.target.value);
                  clearError();
                }}
              />
              <small>
                Verified before saving, then stored in your operating system
                keychain.
              </small>
            </label>
            <fieldset>
              <legend>Token type</legend>
              <label className="radio">
                <input
                  type="radio"
                  name="token-type"
                  checked={scoped}
                  onChange={() => {
                    setScoped(true);
                    clearError();
                  }}
                />
                <span>
                  <b>Scoped token</b>
                  <small>Recommended for new tokens</small>
                </span>
              </label>
              <label className="radio">
                <input
                  type="radio"
                  name="token-type"
                  checked={!scoped}
                  onChange={() => {
                    setScoped(false);
                    clearError();
                  }}
                />
                <span>
                  <b>Classic token</b>
                  <small>Use for an existing unscoped token</small>
                </span>
              </label>
            </fieldset>
            {error && (
              <p className="dialog-error" role="alert">
                <AlertCircle size={14} />
                {error}
              </p>
            )}
            <div className="connect-actions">
              <button
                className="primary"
                disabled={
                  Boolean(busy) || !siteUrl.trim() || !email.trim() || !token
                }
                onClick={() => void connectToken()}
              >
                {busy === 'token' ? (
                  <Loader2 className="spin" size={15} />
                ) : (
                  <LogIn size={15} />
                )}
                {busy === 'token' ? 'Verifying…' : 'Verify and save Jira'}
              </button>
              <span>or</span>
              <button
                className="secondary"
                disabled={Boolean(busy)}
                onClick={() => void connectOauth()}
              >
                {busy === 'oauth' ? (
                  <Loader2 className="spin" size={15} />
                ) : (
                  <ExternalLink size={14} />
                )}
                Sign in with browser
              </button>
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}

function OpenIssueDialog({
  initialQuery = '',
  initialConnectionId,
  deliberate = false,
  connections,
  recentRoots,
  activeRoot,
  onClose,
  onOpen,
}: {
  initialQuery?: string;
  initialConnectionId?: string;
  deliberate?: boolean;
  connections: Connection[];
  recentRoots: RootReference[];
  activeRoot?: RootReference;
  onClose: () => void;
  onOpen: (connectionId: string, key: string) => void;
}) {
  const [connectionId, setConnectionId] = useState(
    initialConnectionId &&
      connections.some(({ id }) => id === initialConnectionId)
      ? initialConnectionId
      : activeRoot &&
          connections.some(({ id }) => id === activeRoot.connectionId)
        ? activeRoot.connectionId
        : (connections[0]?.id ?? ''),
  );
  const [query, setQuery] = useState(initialQuery);
  const [groupRepositories, setGroupRepositories] = useState(false);
  const [searchState, setSearchState] = useState<SearchState>({
    boundaries: [],
    issues: [],
    loading: false,
    searched: false,
    error: '',
  });
  const [selectedKey, setSelectedKey] = useState<string>();
  const [explicitSelection, setExplicitSelection] = useState(false);
  const search = useMemo(
    () =>
      new IssueSearch(window.canopy, (state) => {
        setSearchState(state);
        if (state.issues.length)
          setSelectedKey((key) => key ?? state.issues[0].key);
      }),
    [],
  );
  const [error, setError] = useState('');
  const inputRef = useRef<HTMLInputElement>(null);
  const selectedConnection = connections.find(
    (item) => item.id === connectionId,
  );
  const parsedKey = parseIssueKey(query);
  const parsedRepository = parseGithubRepository(query);
  const directKey =
    selectedConnection?.provider === 'github'
      ? parsedKey?.includes('#')
        ? parsedKey
        : parsedRepository &&
            selectedConnection.repositories?.includes(parsedRepository)
          ? parsedRepository
          : null
      : parsedKey && !parsedKey.includes('#')
        ? parsedKey
        : null;
  const project = (
    activeRoot?.connectionId === connectionId
      ? activeRoot
      : recentRoots.find((root) => root.connectionId === connectionId)
  )?.rootKey.split('-')[0];
  const recent = recentRoots
    .filter((root) => root.connectionId === connectionId)
    .slice(0, 20);
  const repositories =
    selectedConnection?.provider === 'github'
      ? (selectedConnection.repositories ?? []).map((key) => ({
          key,
          summary: 'Repository',
          type: 'Repository',
        }))
      : [];
  const matchingRepositories = query.trim()
    ? repositories.filter((repo) =>
        repo.key.toLowerCase().includes(query.trim().toLowerCase()),
      )
    : repositories;
  const options = !query.trim()
    ? [
        ...repositories,
        ...recent
          .filter(
            (root) => !repositories.some((repo) => repo.key === root.rootKey),
          )
          .map((root) => ({
            key: root.rootKey,
            summary: root.summary ?? '',
            type: '',
          })),
      ]
    : [...matchingRepositories, ...searchState.issues];
  const displayedOptions =
    groupRepositories &&
    query.trim() &&
    selectedConnection?.provider === 'github'
      ? [...options].sort(
          (a, b) =>
            a.key.split('#')[0].localeCompare(b.key.split('#')[0]) ||
            a.key.localeCompare(b.key),
        )
      : options;
  const selected =
    options.find((issue) => issue.key === selectedKey) ?? options[0];
  const busy = searchState.loading;
  useEffect(() => inputRef.current?.focus(), []);
  useEffect(() => {
    setSelectedKey(matchingRepositories[0]?.key);
    setExplicitSelection(false);
    setError('');
    search.start(
      connectionId,
      query.trim(),
      project,
      Boolean(
        !deliberate &&
        connectionId &&
        query.trim().length >= 2 &&
        (selectedConnection?.provider === 'github'
          ? !directKey
          : !(directKey && /\/browse\//i.test(query))),
      ),
    );
    return () => search.cancel();
  }, [connectionId, query, project, directKey, search, deliberate]);
  useEffect(() => {
    if (selected)
      document
        .getElementById(`issue-option-${selected.key}`)
        ?.scrollIntoView({ block: 'nearest' });
  }, [selected?.key]);
  const submit = () => {
    const key = directKey && !explicitSelection ? directKey : selected?.key;
    if (!connectionId) setError('Choose a connection first.');
    else if (key) onOpen(connectionId, key);
  };
  return (
    <Dialog title="Open issue tree" onClose={onClose}>
      <div className="open-form">
        {connections.length > 1 && (
          <label>
            <span>Connection</span>
            <select
              value={connectionId}
              onChange={(event) => {
                setConnectionId(event.target.value);
                search.start(event.target.value, '', undefined, false);
                setError('');
              }}
            >
              {connections.map((connection) => (
                <option key={connection.id} value={connection.id}>
                  {connection.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <div className="searchbox">
          <Search size={16} />
          <input
            ref={inputRef}
            value={query}
            onChange={(event) => {
              search.start(connectionId, '', project, false);
              setQuery(event.target.value);
              setError('');
            }}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) return;
              if (event.key === 'Enter') {
                event.preventDefault();
                submit();
              }
              if (
                (event.key === 'ArrowDown' || event.key === 'ArrowUp') &&
                displayedOptions.length
              ) {
                event.preventDefault();
                setExplicitSelection(true);
                const index = Math.max(
                  0,
                  displayedOptions.findIndex(
                    (issue) => issue.key === selected?.key,
                  ),
                );
                setSelectedKey(
                  displayedOptions[
                    directKey && !explicitSelection
                      ? 0
                      : Math.max(
                          0,
                          Math.min(
                            displayedOptions.length - 1,
                            index + (event.key === 'ArrowDown' ? 1 : -1),
                          ),
                        )
                  ].key,
                );
              }
            }}
            role="combobox"
            aria-autocomplete="list"
            aria-expanded={options.length > 0}
            aria-controls="issue-search-options"
            aria-activedescendant={
              selected ? `issue-option-${selected.key}` : undefined
            }
            placeholder={
              selectedConnection?.provider === 'github'
                ? 'GitHub URL, owner/repo, issue number, or title'
                : selectedConnection?.provider === 'demo'
                  ? 'Sample issue key or title'
                  : 'Issue key, uppercase project prefix, Jira URL, or summary'
            }
            aria-label={
              selectedConnection?.provider === 'github'
                ? 'GitHub URL, owner/repo, issue number, or title'
                : selectedConnection?.provider === 'demo'
                  ? 'Sample issue key or title'
                  : 'Issue key, uppercase project prefix, Jira URL, or summary'
            }
          />
          {busy && <Loader2 className="spin" size={14} />}
        </div>
        {deliberate && (
          <>
            <p className="dialog-note">
              Remote search runs only when you choose Search issues. Select a
              connection; known keys and URLs can be opened directly.
            </p>
            <button
              className="secondary"
              disabled={busy || !connectionId || query.trim().length < 2}
              onClick={() => {
                search.start(connectionId, query.trim(), project, false);
                void search.load().finally(() => inputRef.current?.focus());
              }}
            >
              Search issues
            </button>
          </>
        )}
        {connections.length === 0 && (
          <p className="dialog-note">
            <AlertCircle size={14} />
            Connect Jira or GitHub from the sidebar first.
          </p>
        )}
        {(error || searchState.error) && (
          <p className="dialog-error" role="alert">
            {error || searchState.error}
          </p>
        )}
        {searchState.error && (
          <button
            className="secondary"
            disabled={busy}
            onClick={() => {
              void search.load().finally(() => inputRef.current?.focus());
            }}
          >
            Retry search
          </button>
        )}
        {busy && (
          <p className="dialog-note" role="status">
            {options.length
              ? 'Loading more matches…'
              : `Searching ${providerLabel(selectedConnection?.provider)}…`}
          </p>
        )}
        {!busy &&
          !searchState.error &&
          searchState.searched &&
          !options.length && (
            <p className="dialog-note" role="status">
              {searchState.nextPageToken
                ? searchState.nextPageKind === 'repositories'
                  ? 'No matches in these repositories. Search more repositories to continue.'
                  : 'No matches on this page. Load more to continue searching.'
                : 'No matching issues. Try another summary or enter an issue key.'}
            </p>
          )}
        {!query.trim() && options.length > 0 && (
          <p className="dialog-note">
            {selectedConnection?.provider === 'github'
              ? 'Repositories and recent roots'
              : 'Recent roots'}
          </p>
        )}
        {selectedConnection?.provider === 'github' && (
          <label className="checkbox">
            <input
              type="checkbox"
              checked={groupRepositories}
              onChange={(event) => setGroupRepositories(event.target.checked)}
            />
            Group by repository
          </label>
        )}
        <div
          className={
            selectedConnection?.provider === 'github'
              ? 'search-results github-results'
              : 'search-results'
          }
          id="issue-search-options"
          role="listbox"
          aria-label="Issue results"
        >
          {displayedOptions.map((issue, index) => (
            <React.Fragment key={issue.key}>
              {groupRepositories &&
                query.trim() &&
                selectedConnection?.provider === 'github' &&
                (index === 0 ||
                  displayedOptions[index - 1].key.split('#')[0] !==
                    issue.key.split('#')[0]) && (
                  <div className="search-repo-group" role="presentation">
                    {issue.key.split('#')[0]}
                  </div>
                )}
              <button
                id={`issue-option-${issue.key}`}
                role="option"
                aria-selected={selected?.key === issue.key}
                tabIndex={-1}
                title={issue.summary}
                onMouseMove={() => setSelectedKey(issue.key)}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => onOpen(connectionId, issue.key)}
              >
                <span className="type-icon">
                  {issue.type.slice(0, 1) || <CircleDot size={14} />}
                </span>
                <span>
                  <b>{issue.key}</b>
                  {issue.summary}
                </span>
                <ChevronRight size={14} />
              </button>
            </React.Fragment>
          ))}
        </div>
        {query.trim() && searchState.issues.length > 0 && (
          <p className="dialog-note" role="status">
            {searchState.nextPageToken
              ? searchState.nextPageKind === 'repositories'
                ? `${searchState.issues.length} matches loaded. More repositories can be searched.`
                : `Ranked among ${searchState.issues.length} loaded matches; more matches are available. Later pages may contain better matches.`
              : `${searchState.issues.length} matches loaded.`}
          </p>
        )}
        {searchState.boundaries.length > 0 && (
          <p className="dialog-note" role="status">
            GitHub search results are truncated.{' '}
            {searchState.boundaries
              .map((boundary) =>
                boundary.reason === 'limit'
                  ? `${boundary.repository}: only the first 1,000 matches are accessible. `
                  : `${boundary.repository}: GitHub returned incomplete results. `,
              )
              .join('')}
            Add more specific title or body words to narrow the query. To open a
            known issue directly, enter owner/repo#number or its GitHub issue
            URL in this field and press Enter. The repository must be selected
            in this connection.
          </p>
        )}
        {searchState.nextPageToken && !searchState.error && (
          <button
            className="secondary"
            disabled={busy}
            onClick={() => {
              void search.load().finally(() => inputRef.current?.focus());
            }}
          >
            {searchState.nextPageKind === 'repositories'
              ? 'Search more repositories'
              : 'Load more'}
          </button>
        )}
        <div className="dialog-footer">
          <span>
            <kbd>↵</kbd> open
          </span>
          <button
            className="primary"
            disabled={!connectionId || (!directKey && !selected)}
            onClick={submit}
          >
            Open tree
          </button>
        </div>
      </div>
    </Dialog>
  );
}

export function CommandDialog({
  commands,
  shortcuts,
  workspace,
  connections,
  snapshots,
  sources,
  scrollElement,
  activeRoot,
  onOpen,
  onNavigate,
  onClose,
}: {
  commands: Array<{
    id: string;
    label: string;
    icon: React.ComponentType<{ size?: number }>;
    run: () => void;
  }>;
  shortcuts: Record<string, string>;
  workspace: Workspace;
  connections: Connection[];
  snapshots: Record<string, TreeSnapshot>;
  sources: TabState[];
  scrollElement: HTMLElement | null;
  activeRoot?: RootReference;
  onOpen: (connectionId: string, key: string) => void;
  onNavigate: (entry: PaletteEntry) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState('');
  const [selectedId, setSelectedId] = useState<string>();
  const [remote, setRemote] = useState<{ connectionId?: string }>();
  // Capture before the palette input receives focus, and restore only on dismissal.
  const [returnToPrevious] = useState(() =>
    paletteReturn(document.activeElement as HTMLElement | null, scrollElement),
  );
  const restore = useRef(true);
  useLayoutEffect(
    () => () => {
      if (!restore.current) return;
      returnToPrevious();
    },
    [returnToPrevious],
  );
  const index = useMemo(
    () => paletteIndex(workspace, connections, snapshots, commands, sources),
    [workspace, connections, snapshots, commands, sources],
  );
  const shown = useMemo(() => searchPalette(index, query), [index, query]);
  const selected = paletteSelection(shown, selectedId);
  useEffect(() => {
    if (!remote && selected)
      document
        .getElementById(`palette-${selected.id}`)
        ?.scrollIntoView({ block: 'nearest' });
  }, [selected?.id, remote]);
  const run = (entry: PaletteEntry) => {
    if (entry.target.type === 'Connection') {
      setRemote({ connectionId: entry.target.connectionId });
      return;
    }
    if (entry.target.type === 'Action') {
      const actionId = entry.target.actionId;
      const command = commands.find((item) => item.id === actionId);
      if (command?.id === 'quickOpen') {
        setRemote({});
        return;
      }
      restore.current = false;
      returnToPrevious();
      if (command?.id !== 'shortcuts') onClose();
      command?.run();
      return;
    }
    restore.current = false;
    onNavigate(entry);
  };
  if (remote)
    return (
      <OpenIssueDialog
        connections={connections}
        recentRoots={workspace.recentRoots ?? []}
        activeRoot={activeRoot}
        initialConnectionId={remote.connectionId}
        initialQuery={query}
        deliberate
        onClose={() => setRemote(undefined)}
        onOpen={(connectionId, key) => {
          restore.current = false;
          onOpen(connectionId, key);
        }}
      />
    );
  return (
    <Dialog title="Command palette" onClose={onClose}>
      <div className="command-search">
        <Search size={16} />
        <input
          autoFocus
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing) return;
            if (event.key === 'Enter' && selected) {
              event.preventDefault();
              run(selected);
            }
            if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
              event.preventDefault();
              setSelectedId(
                movePaletteSelection(
                  shown,
                  selected?.id,
                  event.key === 'ArrowDown' ? 1 : -1,
                ),
              );
            }
            if (event.key === 'Home' || event.key === 'End') {
              event.preventDefault();
              setSelectedId(
                event.key === 'Home' ? shown[0]?.id : shown.at(-1)?.id,
              );
            }
          }}
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={shown.length > 0}
          aria-controls="palette-results"
          aria-activedescendant={
            selected ? `palette-${selected.id}` : undefined
          }
          placeholder="Search roots, views, connections, loaded issues, actions"
          aria-label="Search workspace"
        />
      </div>
      <p className="dialog-note">
        Local workspace results. Loaded issues may be stale or incomplete;
        remote search is a separate explicit step.
      </p>
      <div
        className="command-list"
        id="palette-results"
        role="listbox"
        aria-label="Workspace results"
      >
        {shown.map((entry) => (
          <button
            key={entry.id}
            id={`palette-${entry.id}`}
            title={`${entry.label} · ${entry.context}`}
            role="option"
            aria-selected={selected?.id === entry.id}
            tabIndex={-1}
            onMouseMove={() => setSelectedId(entry.id)}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => run(entry)}
          >
            <span className="palette-type">{entry.target.type}</span>
            <span className="palette-detail">
              <b>{entry.label}</b>
              <small>{entry.context}</small>
            </span>
            {entry.target.type === 'Action' && (
              <kbd>{shortcutDisplay(shortcuts[entry.target.actionId])}</kbd>
            )}
          </button>
        ))}
      </div>
      <div className="dialog-footer">
        <span role="status">
          {shown.length
            ? `${shown.length} results${shown.length === 80 ? ' · refine to see more' : ''}`
            : 'No local matches'}
        </span>
        <button
          className="secondary"
          disabled={!connections.length}
          onClick={() => setRemote({})}
        >
          Search remote issues…
        </button>
      </div>
    </Dialog>
  );
}

function shortcutDisplay(shortcut = '') {
  if (!/mac/i.test(navigator.platform)) return shortcut.replaceAll('+', ' + ');
  return shortcut
    .replace('Meta', '⌘')
    .replace('Ctrl', '⌃')
    .replace('Alt', '⌥')
    .replace('Shift', '⇧')
    .replaceAll('+', '');
}

function SupportDialog({ onClose }: { onClose: () => void }) {
  const [version, setVersion] = useState<string>();
  const [error, setError] = useState('');
  useEffect(() => {
    let active = true;
    void window.canopy.appVersion().then(
      (value) => {
        if (active) setVersion(value);
      },
      () => {
        if (active) setError('Could not read the application version.');
      },
    );
    return () => {
      active = false;
    };
  }, []);
  const open = async (link: SupportLink) => {
    setError('');
    try {
      await window.canopy.openSupportLink(link);
    } catch {
      setError('Could not open the link in your browser. Try again.');
    }
  };
  return (
    <Dialog title="About & Support" onClose={onClose} compact initialFocus>
      <div className="support-dialog">
        <img src="icon.svg" width="80" height="80" alt="" />
        <h3>Canopy Electron</h3>
        <p role="status">
          {version ? `Version ${version}` : 'Reading version…'}
        </p>
        <p>A focused desktop workspace for issue trees.</p>
        {Object.entries(supportLinks).map(([id, link]) => (
          <button key={id} onClick={() => void open(id as SupportLink)}>
            <ExternalLink size={15} /> {link.label}
          </button>
        ))}
        {error && (
          <p className="dialog-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function AppearanceDialog({
  theme,
  palette,
  onPreview,
  onClose,
  onSave,
  onShortcuts,
}: {
  theme: Workspace['theme'];
  palette: NonNullable<Workspace['palette']>;
  onPreview: (value: {
    theme: Workspace['theme'];
    palette: NonNullable<Workspace['palette']>;
  }) => void;
  onClose: () => void;
  onSave: (
    theme: Workspace['theme'],
    palette: NonNullable<Workspace['palette']>,
  ) => Promise<void>;
  onShortcuts: () => void;
}) {
  const [draftTheme, setDraftTheme] = useState(theme);
  const [draftPalette, setDraftPalette] = useState(palette);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const initialFocus = useRef<HTMLInputElement>(null);
  useEffect(() => {
    initialFocus.current?.focus();
  }, []);
  const preview = (
    nextTheme: Workspace['theme'],
    nextPalette: NonNullable<Workspace['palette']>,
  ) => {
    setDraftTheme(nextTheme);
    setDraftPalette(nextPalette);
    setSaveError(null);
    onPreview({ theme: nextTheme, palette: nextPalette });
  };
  const save = async () => {
    if (isSaving) return;
    setIsSaving(true);
    setSaveError(null);
    try {
      await onSave(draftTheme, draftPalette);
    } catch (error) {
      setSaveError(
        `Couldn’t save appearance: ${error instanceof Error ? error.message : String(error)}`,
      );
    } finally {
      setIsSaving(false);
    }
  };
  return (
    <Dialog title="Appearance" onClose={() => !isSaving && onClose()}>
      <div className="appearance-dialog">
        <p>
          Choose a palette and appearance. Changes preview throughout the window
          until you save. Cancel restores your saved appearance.
        </p>
        <fieldset className="appearance-modes">
          <legend>Appearance</legend>
          {(['system', 'light', 'dark'] as const).map((mode) => (
            <label key={mode} className="appearance-mode">
              <input
                ref={mode === theme ? initialFocus : undefined}
                type="radio"
                disabled={isSaving}
                name="appearance-mode"
                checked={draftTheme === mode}
                onChange={() => preview(mode, draftPalette)}
              />
              {mode === 'system'
                ? 'System'
                : mode === 'light'
                  ? 'Light'
                  : 'Dark'}
            </label>
          ))}
        </fieldset>
        <fieldset className="appearance-palettes">
          <legend>Palette</legend>
          {(['default', 'ocean', 'forest'] as const).map((choice) => (
            <label key={choice} className="appearance-palette">
              <input
                type="radio"
                disabled={isSaving}
                name="appearance-palette"
                checked={draftPalette === choice}
                onChange={() => preview(draftTheme, choice)}
              />
              <span className="palette-samples" aria-hidden="true">
                {(['light', 'dark'] as const).map((mode) => (
                  <span
                    key={mode}
                    className="palette-sample"
                    data-palette={choice}
                    data-theme={mode}
                  >
                    <i />
                    <b />
                    <em />
                  </span>
                ))}
              </span>
              <span>
                {choice === 'default'
                  ? 'Default'
                  : choice === 'ocean'
                    ? 'Ocean'
                    : 'Forest'}
              </span>
            </label>
          ))}
        </fieldset>
        {saveError && (
          <p className="dialog-error" role="alert">
            {saveError}
          </p>
        )}
      </div>
      <div className="dialog-footer">
        <button className="secondary" onClick={onShortcuts} disabled={isSaving}>
          Keyboard shortcuts
        </button>
        <button
          className="secondary"
          disabled={isSaving}
          onClick={() => preview('system', 'default')}
        >
          Reset appearance
        </button>
        <span className="footer-spacer" />
        <button className="secondary" onClick={onClose} disabled={isSaving}>
          Cancel
        </button>
        <button
          className="primary"
          onClick={() => void save()}
          disabled={isSaving}
        >
          Save
        </button>
      </div>
    </Dialog>
  );
}

function ShortcutsDialog({
  shortcuts,
  onChange,
  onClose,
}: {
  shortcuts: Record<string, string>;
  onChange: (value: Record<string, string>) => void;
  onClose: () => void;
}) {
  const [returnToPrevious] = useState(() =>
    paletteReturn(document.activeElement as HTMLElement | null, null),
  );
  useLayoutEffect(() => returnToPrevious, [returnToPrevious]);
  const [draft, setDraft] = useState(shortcuts);
  const [recording, setRecording] = useState<string | null>(null);
  const collisions = shortcutCollisions(draft);
  const conflicts = new Set([...collisions.values()].flat());
  useEffect(() => {
    if (!recording) return;
    const capture = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        setRecording(null);
        return;
      }
      const shortcut = eventShortcut(event);
      if (!shortcut || ['Meta', 'Ctrl', 'Alt', 'Shift'].includes(shortcut))
        return;
      setDraft((value) => ({ ...value, [recording]: shortcut }));
      setRecording(null);
    };
    window.addEventListener('keydown', capture, true);
    return () => window.removeEventListener('keydown', capture, true);
  }, [recording]);
  return (
    <Dialog title="Keyboard shortcuts" onClose={onClose} wide initialFocus>
      <div className="shortcut-intro">
        Click a shortcut, then press the new key combination. Conflicting
        shortcuts must be resolved before saving.
      </div>
      <div className="shortcut-head">
        <span>Command</span>
        <span>Shortcut</span>
      </div>
      <div className="shortcut-list">
        {Object.entries(SHORTCUT_LABELS).map(([id, label]) => (
          <div
            className={cx('shortcut-row', conflicts.has(id) && 'conflict')}
            key={id}
          >
            <span>{label}</span>
            <button
              className={cx(recording === id && 'recording')}
              onClick={() => setRecording(id)}
            >
              {recording === id
                ? 'Press keys…'
                : shortcutDisplay(draft[id]) || 'Unassigned'}
            </button>
            {conflicts.has(id) && (
              <small>
                <AlertCircle size={12} />
                Already assigned
              </small>
            )}
          </div>
        ))}
      </div>
      <div className="dialog-footer">
        <button
          className="secondary"
          onClick={() => setDraft(defaultShortcuts())}
        >
          Restore defaults
        </button>
        <span className="footer-spacer" />
        <button className="secondary" onClick={onClose}>
          Cancel
        </button>
        <button
          className="primary"
          disabled={collisions.size > 0}
          onClick={() => {
            onChange(draft);
            onClose();
          }}
        >
          Save
        </button>
      </div>
    </Dialog>
  );
}

function WorkBriefDialog({
  connectionId,
  issueKey,
  provider,
  knownIssues,
  preview,
  relationships,
  onClose,
  copyTemplate,
  onTemplate,
}: {
  connectionId: string;
  issueKey: string;
  provider: Connection['provider'];
  knownIssues: Issue[];
  preview?: IssuePreviewData;
  relationships?: IssueRelationships;
  onClose: () => void;
  copyTemplate?: string;
  onTemplate: (template: string | undefined) => void;
}) {
  const [brief, setBrief] = useState('');
  const [custom, setCustom] = useState(false);
  const [template, setTemplate] = useState(
    copyTemplate ?? DEFAULT_COPY_TEMPLATE,
  );
  const [context, setContext] = useState<{
    issue: Issue;
    sourceUrl?: string;
  } | null>(null);
  let sharedText = brief;
  let templateError = '';
  if (custom) {
    sharedText = '';
    try {
      if (context)
        sharedText = renderCopyTemplate(
          template,
          context.issue,
          provider,
          context.sourceUrl,
        );
    } catch {
      templateError =
        'Use only the listed placeholders and plain text. The source URL must identify this issue without credentials or query parameters.';
    }
  }

  const [error, setError] = useState('');
  const [partial, setPartial] = useState(false);
  const [copied, setCopied] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let live = true;
    setBrief('');
    setContext(null);
    setError('');
    setPartial(false);
    setCopied(false);
    const requestId = attempt > 0 ? crypto.randomUUID() : undefined;
    Promise.allSettled([
      preview && attempt === 0
        ? Promise.resolve(preview)
        : window.canopy.preview(connectionId, issueKey),
      provider === 'demo'
        ? Promise.resolve('Local sample workspace')
        : window.canopy.issueUrl(connectionId, issueKey),
      requestId
        ? window.canopy.relationships(connectionId, issueKey, requestId)
        : Promise.resolve(relationships),
    ]).then(([details, sourceUrl, inspected]) => {
      if (!live) return;
      try {
        const confirmedIssue =
          details.status === 'fulfilled'
            ? details.value.issue
            : knownIssues.find((issue) => issue.key === issueKey);
        if (confirmedIssue && confirmedIssue.key !== issueKey)
          throw new Error(
            'The returned issue does not match the requested issue.',
          );
        if (confirmedIssue)
          setContext({
            issue: confirmedIssue,
            sourceUrl:
              sourceUrl.status === 'fulfilled' ? sourceUrl.value : undefined,
          });
        setBrief(
          issueWorkBrief({
            preview: details.status === 'fulfilled' ? details.value : undefined,
            provider,
            sourceUrl:
              sourceUrl.status === 'fulfilled' ? sourceUrl.value : undefined,
            knownIssues,
            issueKey,
            relationships:
              inspected.status === 'fulfilled'
                ? inspected.value
                : {
                    key: issueKey,
                    groups: relationshipKinds.map((kind) => ({
                      kind,
                      state: 'unavailable',
                      items: [],
                    })),
                  },
          }),
        );
        setPartial(
          details.status === 'rejected' ||
            sourceUrl.status === 'rejected' ||
            Boolean(
              details.status === 'fulfilled' && details.value.linksError,
            ) ||
            inspected.status === 'rejected' ||
            !inspected.value ||
            inspected.value.groups.some((group) => group.state !== 'visible'),
        );
      } catch (reason) {
        setError(`Couldn’t load work brief: ${String(reason)}`);
      }
    });
    return () => {
      live = false;
      if (requestId)
        void window.canopy
          .cancelRelationships(connectionId, requestId)
          .catch(() => {});
    };
  }, [
    connectionId,
    issueKey,
    provider,
    knownIssues,
    preview,
    relationships,
    attempt,
  ]);
  const copy = async () => {
    try {
      await window.canopy.copyText(sharedText);
      setCopied(true);
      setError('');
    } catch (reason) {
      setError(`Couldn’t copy work brief: ${String(reason)}`);
    }
  };
  return (
    <Dialog
      title={`Work brief for ${issueKey}`}
      onClose={onClose}
      wide
      initialFocus
    >
      <div className="work-brief-dialog">
        <p className="dialog-note">
          Review the exact Markdown before copying it.
        </p>
        <label>
          Copy format{' '}
          <select
            aria-label="Copy format"
            value={custom ? 'custom' : 'brief'}
            onChange={(event) => {
              setCustom(event.target.value === 'custom');
              setCopied(false);
            }}
          >
            <option value="brief">Work brief</option>
            <option value="custom">Custom issue context</option>
          </select>
        </label>
        {custom && (
          <>
            <label>
              Copy template
              <textarea
                aria-label="Copy template"
                value={template}
                maxLength={4000}
                onChange={(event) => {
                  setTemplate(event.target.value);
                  setCopied(false);
                }}
              />
            </label>
            <p>
              Allowed placeholders:{' '}
              {COPY_PLACEHOLDERS.map((name) => `{{${name}}}`).join(', ')}.
              Values come from issue details and the source URL. Account data,
              credentials, comments and descriptions are excluded.
            </p>
            <p>
              Issue text and your template can contain sensitive information.
              Review the exact text before copying and choose where to paste it.
            </p>
            <button
              disabled={!validateCopyTemplate(template)}
              onClick={() => onTemplate(template)}
            >
              Save template
            </button>
            <button
              onClick={() => {
                setTemplate(DEFAULT_COPY_TEMPLATE);
                onTemplate(undefined);
                setCopied(false);
              }}
            >
              Reset template
            </button>
          </>
        )}
        {templateError && <p role="alert">{templateError}</p>}
        {error && (
          <p role="alert" className="dialog-error">
            {error}
          </p>
        )}
        {partial && (
          <p role="status" className="dialog-note">
            Some work brief details are unavailable or uninspected. Retry
            fetches issue relationships.
          </p>
        )}
        {sharedText ? (
          <pre aria-label="Work brief Markdown" tabIndex={0}>
            {sharedText}
          </pre>
        ) : !error && !templateError ? (
          <p role="status">Loading work brief…</p>
        ) : null}
        <div className="dialog-footer">
          {(error || partial) && (
            <button onClick={() => setAttempt((value) => value + 1)}>
              Retry
            </button>
          )}
          {copied && <span role="status">Copied</span>}
          <button
            className="primary"
            disabled={!sharedText}
            onClick={() => void copy()}
          >
            {custom ? 'Copy issue context' : 'Copy work brief'}
          </button>
        </div>
      </div>
    </Dialog>
  );
}

export function WorkspaceLoadRecovery({
  error,
  open,
  onOpenChange: setOpen,
}: {
  error: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const [reloading, setReloading] = useState(false);
  const [reloadError, setReloadError] = useState('');
  return (
    <>
      <div role="alert" className="error-banner">
        <span>
          The workspace could not load. Your saved workspace has been kept.
        </span>
        <button onClick={() => setOpen(true)}>Reload workspace</button>
      </div>
      {open && (
        <Dialog
          title="Workspace could not load"
          initialFocus
          onClose={() => setOpen(false)}
        >
          <div className="workspace-recovery-dialog">
            <p className="dialog-error">{workspaceError(error)}</p>
            <p className="dialog-note">
              Changes made since workspace loading failed have not been saved.
              Reloading will discard those changes. Your saved workspace will be
              kept.
            </p>
            {reloadError && (
              <p role="alert" className="dialog-error">
                {reloadError}
              </p>
            )}
            <div className="dialog-footer">
              <button className="secondary" onClick={() => setOpen(false)}>
                Keep open
              </button>
              <button
                className="primary"
                disabled={reloading}
                onClick={async () => {
                  setReloading(true);
                  setReloadError('');
                  try {
                    await window.canopy.reloadWorkspace();
                  } catch (reason) {
                    setReloadError(
                      `Couldn’t reload workspace: ${workspaceError(reason)}`,
                    );
                  } finally {
                    setReloading(false);
                  }
                }}
              >
                Reload workspace
              </button>
            </div>
          </div>
        </Dialog>
      )}
    </>
  );
}

function Dialog({
  title,
  onClose,
  children,
  compact,
  wide,
  initialFocus,
  dismissible = true,
}: {
  title: string;
  onClose: () => void;
  children: React.ReactNode;
  compact?: boolean;
  wide?: boolean;
  initialFocus?: boolean;
  dismissible?: boolean;
}) {
  const panelRef = useRef<HTMLDivElement>(null);
  const returnFocus = useRef(
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );
  useLayoutEffect(() => {
    const trigger = returnFocus.current;
    return () => {
      requestAnimationFrame(() => {
        if (trigger?.isConnected && document.activeElement === document.body)
          trigger.focus();
      });
    };
  }, []);
  useEffect(() => {
    const panel = panelRef.current;
    const keydown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        if (dismissible) onClose();
        return;
      }
      if (event.key !== 'Tab' || !panel) return;
      const focusable = [
        ...panel.querySelectorAll<HTMLElement>(
          'button:not(:disabled), input:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex="-1"])',
        ),
      ];
      if (!focusable.length) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    window.addEventListener('keydown', keydown);
    return () => window.removeEventListener('keydown', keydown);
  }, [onClose, dismissible]);
  return (
    <div
      className="dialog-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          event.preventDefault();
          if (dismissible) onClose();
        }
      }}
    >
      <div
        ref={panelRef}
        className={cx('dialog', compact && 'compact', wide && 'wide')}
        role="dialog"
        aria-modal="true"
        aria-labelledby="dialog-title"
      >
        <header>
          <h2 id="dialog-title">{title}</h2>
          <button
            className="icon-button"
            onClick={onClose}
            aria-label="Close dialog"
            disabled={!dismissible}
            autoFocus={initialFocus}
          >
            <X size={16} />
          </button>
        </header>
        {children}
      </div>
    </div>
  );
}

function TreeSkeleton() {
  return (
    <div className="skeleton" role="status" aria-label="Loading issue tree">
      <p className="loading-tree-copy">
        Loading issue tree… You can cancel the load above.
      </p>
      {[0, 1, 2, 3, 4, 5].map((item) => (
        <div
          key={item}
          aria-hidden="true"
          style={{ marginLeft: `${(item % 3) * 26}px` }}
        >
          <span />
          <span />
          <span />
          <span />
        </div>
      ))}
    </div>
  );
}
function EmptyState({
  icon: Icon,
  title,
  detail,
  action,
  onAction,
}: {
  icon: React.ComponentType<{ size?: number }>;
  title: string;
  detail: string;
  action: string;
  onAction: () => void;
}) {
  return (
    <div className="empty">
      <div className="empty-icon">
        <Icon size={23} />
      </div>
      <h2>{title}</h2>
      <p>{detail}</p>
      <button className="primary" onClick={onAction}>
        {action}
      </button>
    </div>
  );
}
function Welcome({
  onOpen,
  onConnect,
  onDemo,
  onHelp,
  onShortcuts,
  loading,
  demoMode,
  hasConnections,
  error,
}: {
  onOpen: () => void;
  onConnect: () => void;
  onDemo: () => void;
  onHelp: () => void;
  onShortcuts: () => void;
  loading: boolean;
  demoMode: boolean;
  hasConnections: boolean;
  error?: string;
}) {
  if (loading)
    return (
      <div className="welcome" role="status">
        <div className="welcome-copy">
          <h1>Opening your workspace…</h1>
          <p>Loading saved connections and roots.</p>
        </div>
      </div>
    );
  return (
    <div className="welcome">
      <div className="welcome-copy">
        <h1>See the whole tree.</h1>
        <p>
          {hasConnections || demoMode
            ? 'Choose an issue or repository to explore its hierarchy. Your saved roots are in the sidebar.'
            : 'Keep related issues together. Explore a hierarchy, update work, and keep your place across Jira and GitHub.'}
        </p>
        {error && (
          <div className="welcome-error" role="alert">
            <AlertCircle size={15} />
            <span>{error}</span>
          </div>
        )}
        <div className="welcome-actions">
          <button
            className="primary"
            onClick={hasConnections || demoMode ? onOpen : onConnect}
          >
            {hasConnections || demoMode ? (
              <Search size={16} />
            ) : (
              <LogIn size={16} />
            )}
            {hasConnections || demoMode
              ? 'Open an issue'
              : 'Connect Jira or GitHub'}
          </button>
          {!demoMode && (
            <button className="secondary" onClick={onDemo}>
              Try demo
            </button>
          )}
          {hasConnections && !demoMode && (
            <button className="secondary" onClick={onConnect}>
              <Plus size={15} />
              Add connection
            </button>
          )}
        </div>
        {!hasConnections && !demoMode && (
          <div className="welcome-guide">
            <h2>Start with your work, or explore a sample</h2>
            <dl>
              <div>
                <dt>Jira Cloud</dt>
                <dd>Your site URL, Atlassian email, and API token.</dd>
              </div>
              <div>
                <dt>GitHub</dt>
                <dd>
                  A fine-grained token and the repositories you want to open.
                </dd>
              </div>
              <div>
                <dt>Try demo</dt>
                <dd>
                  A separate sample workspace with a guided tour. No account
                  needed.
                </dd>
              </div>
            </dl>
          </div>
        )}
        <div className="welcome-help">
          <button className="secondary" onClick={onHelp}>
            Setup help
          </button>
          <button className="secondary" onClick={onShortcuts}>
            Keyboard shortcuts
          </button>
        </div>
        <span className="welcome-hint">
          Open an issue anytime with{' '}
          <kbd>{shortcutDisplay(PLATFORM_SHORTCUTS.quickOpen)}</kbd>.
        </span>
      </div>
    </div>
  );
}
