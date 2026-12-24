import { createRequire } from 'node:module';

if (!import.meta.bundled) await import('tsx/cjs');
const { documentMarkdown } = import.meta.bundled
  ? await import('../src/main/adf.ts')
  : createRequire(import.meta.url)('../src/main/adf.ts');
export const { JiraProvider } = import.meta.bundled
  ? await import('../src/main/jira.ts')
  : createRequire(import.meta.url)('../src/main/jira.ts');
export const { retryAfterTime } = import.meta.bundled
  ? await import('../src/main/jira-requests.ts')
  : createRequire(import.meta.url)('../src/main/jira-requests.ts');

// Jira counts a comment as an update to its issue, so comments are read again
// only when that time moves. A few more are checked each time in case it didn't.
const RECHECKED = 5;

// An administrator can change the order, and Jira may not be able to say it.
const ORDER_LASTS = 60 * 60 * 1000;
const ORDER_RETRY = 5 * 60 * 1000;

/** Priority IDs in the site's order, or none if Jira doesn't say. */
async function priorityOrder(reader, issues, known, now) {
  const examples = new Map();
  for (const { priority, key } of issues)
    if (priority && !examples.has(priority.id)) examples.set(priority.id, key);
  const ids = [...examples.keys()].sort();
  const last = known.get(ids.join());
  if (last && now < last.until && now >= last.since) return last.order;
  // Without an answer, the newest order read before still holds if it ranks them all.
  let { order, read } = [...known.values()]
    .filter(({ order }) => ids.every((id) => order.includes(id)))
    .reduce((a, b) => (b.read > a.read ? b : a), {
      order: [],
      read: -Infinity,
    });
  let lasts = ORDER_RETRY;
  try {
    const answer = await reader.priorityOrder([...examples.values()]);
    // An example can get another priority between the two reads.
    if (ids.every((id) => answer.includes(id))) {
      [order, read] = [answer, now];
      lasts = ORDER_LASTS;
    }
  } catch {
    /* Asked again after a while. */
  }
  known.set(ids.join(), { order, read, since: now, until: now + lasts });
  return order;
}

export const MOST_ISSUES = 1000;

/** How long the requests for one answer may take together, in milliseconds. */
export const LONGEST_REQUEST = 60_000;

export async function readJira(
  [provider, site, key, mode, ...extra],
  input,
  fetch,
  {
    single = false,
    descriptions = false,
    partial = false,
    known = new Map(),
    priorities = new Map(),
    now = Date.now,
  } = {},
) {
  let step = 'expected jira SITE.atlassian.net ISSUE-123 [--scoped]';
  let temporary = false;
  try {
    if (
      provider !== 'jira' ||
      extra.length ||
      (mode !== undefined && mode !== '--scoped') ||
      !/^[a-z0-9][a-z0-9-]*\.atlassian\.net$/.test(site) ||
      !/^[A-Z][A-Z0-9_]*-[1-9]\d*$/.test(key)
    )
      throw Error();
    step = 'expected Jira email and API token on standard input';

    const [email, token, ...rest] = input().trim().split(/\r?\n/);
    if (!email?.includes('@') || email.includes(':') || !token || rest.length)
      throw Error();
    if (mode === '--scoped') step = 'verify Jira cloud ID';
    const { base, options, headers } = await jiraConnection(
      { site, email, token, scoped: mode === '--scoped' },
      fetch,
    );
    const snapshots = [];
    for (const phase of single
      ? ['initial read']
      : ['initial read', 'refresh']) {
      const bodies = new Map();
      const rawLinks = new Map();
      const labels = new Map();
      // Which issues Jira listed under which parent, and the parents whose list ended.
      const listed = [];
      const finished = new Set();
      let refused = false;
      const reader = new JiraProvider(async (path, init = {}) => {
        step = phase + ' refused unexpected Jira request';
        if (path === '/rest/api/3/permissions/check')
          return { projectPermissions: [] };
        let endpoint;
        if (
          path.startsWith('/rest/api/3/issue/' + key + '?fields=') &&
          (init.method ?? 'GET') === 'GET'
        ) {
          endpoint = path;
        } else if (
          path === '/rest/api/3/search/jql' &&
          init.method === 'POST'
        ) {
          const { jql, fields, maxResults, nextPageToken } = JSON.parse(
            init.body,
          );
          if (
            !/^(?:parent in \(KEYS\) ORDER BY (?:Rank|key) ASC|key in \(KEYS\) ORDER BY priority DESC)$/.test(
              jql.replace(
                /(?<=\()"[A-Z][A-Z0-9_]*-\d+"(?:, "[A-Z][A-Z0-9_]*-\d+")*(?=\))/,
                'KEYS',
              ),
            )
          )
            throw Error();
          const params = new URLSearchParams({
            jql,
            fields: fields.join(','),
            maxResults: String(maxResults),
          });
          if (nextPageToken) params.set('nextPageToken', nextPageToken);
          endpoint = path + '?' + params;
        } else throw Error();
        if (descriptions) {
          const url = new URL(endpoint, 'https://' + site);
          const fields = url.searchParams.get('fields');
          url.searchParams.set('fields', fields + ',description,labels');
          endpoint = url.pathname + url.search;
        }
        step = phase + ' Jira GET';
        let response;
        try {
          response = await fetch(base + endpoint, { ...options, headers });
        } catch (error) {
          refused ||= ['denied', 'gone'].includes(error?.reason);
          throw error;
        }
        if (!response.ok) {
          step += ' HTTP ' + response.status;
          refused ||=
            [403, 404, 410].includes(response.status) &&
            !response.headers.get('retry-after');
          if (
            response.status === 400 &&
            /field ['"]?rank['"]? does not exist|unknown field ['"]?rank/i.test(
              await response.text(),
            )
          )
            throw Error('Unknown field Rank');
          throw Error();
        }
        const data = await response.json();
        if (descriptions) {
          for (const raw of path === '/rest/api/3/search/jql'
            ? (data.issues ?? [])
            : [data]) {
            rawLinks.set(raw.key, raw.fields?.issuelinks);
            labels.set(raw.key, raw.fields?.labels);
            if (raw.fields?.description === null) bodies.set(raw.key, '');
            else if (raw.fields?.description !== undefined)
              bodies.set(raw.key, documentMarkdown(raw.fields.description));
          }
        }
        step = phase + ' invalid Jira result';
        if (
          path === '/rest/api/3/search/jql' &&
          data.isLast !== true &&
          !data.nextPageToken
        )
          throw Error();
        const [, parents] =
          /^parent in \((.*?)\)/.exec(JSON.parse(init.body ?? '{}').jql) ?? [];
        if (parents) {
          for (const raw of data.issues ?? [])
            listed.push([raw.key, raw.fields?.parent?.key]);
          if (!data.nextPageToken)
            for (const parent of parents.split(', '))
              finished.add(JSON.parse(parent));
        }
        return data;
      });
      const tree = await reader.tree(key, {
        maxIssues: MOST_ISSUES,
        maxCalls: 64,
        allowPartial: partial,
        signal: options.signal,
      });
      // Anything else can be different the next time, and would take issues away until then.
      temporary =
        Boolean(tree.incomplete) &&
        !refused &&
        !/^Tree (?:issue|request) budget/.test(tree.incomplete.reason);
      if (temporary) throw Error();
      step = phase + ' incomplete Jira tree';
      if (
        tree.rootKey !== key ||
        (!partial &&
          tree.warnings.some(
            (w) => !w.startsWith('Rank ordering is unavailable'),
          ))
      )
        throw Error();
      const parentOf = new Map(tree.issues.map((i) => [i.key, i.parentKey]));
      for (const [child, parent] of listed)
        if (parent && parentOf.get(child) !== parent) finished.delete(parent);
      const cut = tree.incomplete?.reason.startsWith('Tree issue budget');
      const comments = new Map();
      const order = descriptions
        ? await priorityOrder(reader, tree.issues, priorities, now())
        : [];
      const rank = (id) => (order.includes(id) ? order.indexOf(id) : null);
      if (descriptions) {
        const updated = new Map(tree.issues.map((i) => [i.key, i.updated]));
        const unchanged = (key) =>
          updated.get(key) !== undefined &&
          known.get(key)?.updated === updated.get(key);
        // The ones read longest ago come first.
        const current = new Set(
          [...known.keys()].filter(unchanged).slice(RECHECKED),
        );
        for (const issue of tree.issues) {
          const before = known.get(issue.key);
          if (current.has(issue.key)) {
            comments.set(issue.key, {
              comments: before.items,
              commentsIncomplete: false,
            });
            continue;
          }
          let items = [];
          let complete = false;
          try {
            for (let page = 0; page < 10; page++) {
              const startAt = items.length;
              const response = await fetch(
                `${base}/rest/api/3/issue/${encodeURIComponent(issue.key)}/comment?startAt=${startAt}&maxResults=100&orderBy=created`,
                { ...options, headers },
              );
              if (!response.ok) throw Error();
              const data = await response.json();
              if (
                !Array.isArray(data.comments) ||
                data.startAt !== startAt ||
                !Number.isSafeInteger(data.total) ||
                data.total < startAt + data.comments.length
              )
                throw Error();
              for (const comment of data.comments) {
                if (comment.body === undefined) throw Error();
                items.push(
                  `${String(comment.author?.displayName ?? 'Unknown author')} · ${String(comment.created ?? '')}\n${documentMarkdown(comment.body)}`,
                );
              }
              if (items.length === data.total) {
                complete = true;
                break;
              }
              if (!data.comments.length) throw Error();
            }
          } catch {
            /* Keep successfully read comments when a later page fails. */
          }
          if (complete) {
            known.delete(issue.key);
            known.set(issue.key, { updated: issue.updated, items });
          } else if (before && before.items.length >= items.length) {
            items = before.items;
            complete = unchanged(issue.key);
          }
          comments.set(issue.key, {
            comments: items,
            commentsIncomplete: !complete,
          });
        }
      }
      snapshots.push(
        tree.issues.map((issue, i) => ({
          id: issue.id,
          key: issue.key,
          parent: i === 0 ? null : issue.parentKey,
          title: issue.summary,
          status: issue.status.name,
          done: issue.status.category === 'done',
          who: issue.assignee?.name ?? 'Unassigned',
          priority: issue.priority?.name,
          ...(partial
            ? {
                childrenIncomplete: !finished.has(issue.key),
                more: i === 0 && Boolean(cut),
              }
            : {}),
          ...(descriptions
            ? {
                whoId: issue.assignee?.id ?? null,
                statusId: issue.status.id || null,
                priorityId: issue.priority?.id ?? null,
                priorityRank: rank(issue.priority?.id),
                labels: (labels.get(issue.key) ?? []).map(String),
                ...comments.get(issue.key),
                linksIncomplete: !issue.linksAvailable,
                links: issue.links.map((link) => {
                  const raw = rawLinks
                    .get(issue.key)
                    ?.find(
                      (r) =>
                        (r.outwardIssue ?? r.inwardIssue)?.key === link.key &&
                        (r.outwardIssue ? 'outward' : 'inward') ===
                          link.direction,
                    );
                  const target = raw?.outwardIssue ?? raw?.inwardIssue;
                  return {
                    id: target?.id == null ? null : String(target.id),
                    key: link.key,
                    title: link.summary,
                    label: link.relationship,
                    done: link.statusCategory
                      ? link.statusCategory === 'done'
                      : null,
                    direction: link.direction,
                  };
                }),
              }
            : {}),
          ...(bodies.has(issue.key) ? { body: bodies.get(issue.key) } : {}),
        })),
      );
    }
    return snapshots;
  } catch {
    throw Object.assign(Error(step), { temporary });
  }
}

export async function jiraConnection({ site, email, token, scoped }, fetch) {
  let base = 'https://' + site;
  const options = {
    redirect: 'error',
    signal: AbortSignal.timeout(LONGEST_REQUEST),
  };
  if (scoped) {
    const tenant = await fetch(base + '/_edge/tenant_info', options);
    if (!tenant.ok) throw Error();
    const cloud = (await tenant.json()).cloudId;
    if (
      typeof cloud !== 'string' ||
      !/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i.test(cloud)
    )
      throw Error();
    base = 'https://api.atlassian.com/ex/jira/' + cloud;
  }
  const headers = {
    Authorization:
      'Basic ' + Buffer.from(email + ':' + token).toString('base64'),
    Accept: 'application/json',
  };
  return { base, options, headers };
}
