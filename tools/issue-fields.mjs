import { createRequire } from 'node:module';
import { JiraProvider } from './jira-tree.mjs';

const { GithubProvider } = import.meta.bundled
  ? await import('../src/main/github.ts')
  : createRequire(import.meta.url)('../src/main/github.ts');

const MAX_CHOICES = 1000;
const MAX_LABELS = 100;
const LABEL_PAGE = 1000;
const LABEL_PAGES = 5;

const isText = (value) =>
  typeof value === 'string' &&
  value.trim() !== '' &&
  !/\p{Cc}/u.test(value) &&
  [...value].length <= 255;
const isLabels = (value) =>
  Array.isArray(value) &&
  value.length <= MAX_LABELS &&
  value.every(isText) &&
  new Set(value).size === value.length;

function text(value) {
  if (!isText(value)) throw Error();
  return value;
}
const named = (id, name) => ({ id: text(id), name: text(name || id) });
function githubPerson({ id, login }) {
  if (!Number.isSafeInteger(id) || id <= 0) throw Error();
  return named(String(id), text(login));
}

/** What a request asks for. Throws if it isn't something Canopy may ask a provider. */
export function parseTask(request, github) {
  const { action, id, field } = request;
  if (
    typeof id !== 'string' ||
    !/^[1-9]\d*$/.test(id) ||
    !['status', 'assignee', 'label', ...(github ? [] : ['priority'])].includes(
      field,
    )
  )
    throw Error();
  if (action === 'choices') {
    const { query, start } = request;
    if (
      typeof query !== 'string' ||
      /\p{Cc}/u.test(query) ||
      [...query].length > 255 ||
      !Number.isSafeInteger(start) ||
      start < 0 ||
      (['status', 'priority'].includes(field) && (query || start))
    )
      throw Error();
    return { action, field, query: query.trim().toLowerCase(), start };
  }
  const { original, value, transition, login, checkOnly } = request;
  const valid = {
    status: () =>
      github
        ? [original, value].every((state) => ['open', 'closed'].includes(state))
        : isText(original) &&
          isText(value) &&
          typeof transition === 'string' &&
          /^\d{1,20}$/.test(transition),
    priority: () => (original === null || isText(original)) && isText(value),
    assignee: () =>
      [original, value].every((who) => who === null || isText(who)) &&
      (!github ||
        value === null ||
        (typeof login === 'string' &&
          /^[A-Za-z0-9_-]{1,100}(?:\[bot\])?$/.test(login))),
    label: () =>
      isLabels(original) &&
      isLabels(value) &&
      (github || !value.some((label) => /\s/.test(label))),
  };
  if (typeof checkOnly !== 'boolean' || !valid[field]()) throw Error();
  const list = (given) =>
    Array.isArray(given) ? given : given === null ? [] : [given];
  const [before, after] = [list(original), list(value)];
  const added = after.filter((id) => !before.includes(id));
  const removed = before.filter((id) => !after.includes(id));
  // An address can't end in a dot segment. It would name every label of the issue instead.
  if (github && field === 'label' && removed.some((l) => /^\.{1,2}$/.test(l)))
    throw Error();
  return {
    action,
    field,
    value,
    transition,
    login,
    checkOnly,
    before,
    after,
    added,
    removed,
  };
}

/**
 * Lists the choices for one field of one issue, or saves one.
 *
 * `readIssue` checks that the answer is about the right issue. `fail` ends the request with a
 * reason, `reason` tells the last one, `hasRoomFor` counts requests and `renew` gives the next one
 * its full time.
 */
export async function runTask(
  task,
  {
    github,
    repository,
    key,
    url,
    root,
    headers,
    fetch,
    readIssue,
    fail,
    reason,
    hasRoomFor,
    renew,
  },
) {
  const { action, field } = task;
  const get = async (path) => (await fetch(root + path, { headers })).json();
  const people = new Map();
  // The providers only ever read here: whatever else they ask for is sent as a plain read.
  const provider = github
    ? new GithubProvider(
        { repositories: [repository.toLowerCase()] },
        async (path) => {
          const page = await get(path);
          if (field === 'assignee' && Array.isArray(page))
            for (const person of page) people.set(person.login, person);
          return page;
        },
      )
    : new JiraProvider(async (path) => {
        const answer = await get(path);
        if (
          path.endsWith('/editmeta') &&
          answer?.fields &&
          !answer.fields[field]
        )
          fail('unavailable');
        return answer;
      });

  async function readCurrent() {
    const name = field === 'label' ? 'labels' : field;
    const issue = await readIssue(url, headers, github, name);
    if (github) {
      if (field === 'status') {
        if (!['open', 'closed'].includes(issue.state)) throw Error();
        const done = issue.state === 'closed';
        return { id: issue.state, name: done ? 'Closed' : 'Open', done };
      }
      if (field === 'assignee') return issue.assignees.map(githubPerson);
      return issue.labels.map((l) => text(typeof l === 'string' ? l : l.name));
    }
    const found = issue.fields?.[name];
    if (found === undefined) fail('unavailable');
    if (field === 'status')
      return {
        ...named(found.id, found.name),
        done: found.statusCategory.key === 'done',
      };
    if (field === 'priority')
      return found === null ? null : named(found.id, found.name);
    if (field === 'assignee')
      return found === null ? [] : [named(found.accountId, found.displayName)];
    return found.map(text);
  }
  const idsOf = (current) =>
    field === 'label'
      ? current
      : (Array.isArray(current) ? current : current ? [current] : []).map(
          ({ id }) => id,
        );

  async function jiraLabels() {
    let start = task.start;
    for (let page = 0; page < LABEL_PAGES; page++) {
      const { startAt, isLast, values } = await get(
        `/rest/api/3/label?startAt=${start}&maxResults=${LABEL_PAGE}`,
      );
      if (
        !Array.isArray(values) ||
        values.length > LABEL_PAGE ||
        startAt !== start ||
        typeof isLast !== 'boolean' ||
        (!isLast && !values.length)
      )
        throw Error();
      start += values.length;
      const labels = values.filter((label) =>
        text(label).toLowerCase().includes(task.query),
      );
      if (isLast) return { labels };
      if (labels.length || page === LABEL_PAGES - 1)
        return { labels, next: start };
    }
  }

  async function listChoices(current) {
    if (field === 'status') {
      const choices = (await provider.transitions(key)).map((transition) => ({
        ...named(transition.to?.id, transition.to?.name),
        done: transition.to.category === 'done',
        ...(github
          ? {}
          : {
              transition: {
                ...named(transition.id, transition.name),
                needsFields: transition.requiresFields,
              },
            }),
      }));
      // A Jira workflow can lead back to the status that the issue already has.
      return {
        choices: github ? choices : choices.filter((c) => c.id !== current.id),
      };
    }
    if (field === 'priority')
      return {
        choices: (await provider.priorities(key)).map(({ id, name }) =>
          named(id, name),
        ),
      };
    if (field === 'assignee') {
      const { users, nextStartAt } = await provider.assignees(
        key,
        task.query,
        task.start,
      );
      return {
        choices: users.map(({ id, name }) =>
          github ? githubPerson(people.get(id)) : named(id, name),
        ),
        next: nextStartAt,
      };
    }
    let found;
    if (github) {
      const all = (await provider.labels(key))
        .map(({ name }) => text(name))
        .filter((name) => name.toLowerCase().includes(task.query));
      const end = task.start + MAX_CHOICES;
      found = {
        labels: all.slice(task.start, end),
        next: end < all.length ? end : undefined,
      };
    } else found = await jiraLabels();
    return {
      choices: found.labels.map((label) => ({ id: label, name: label })),
      next: found.next,
    };
  }

  /** Stops before anything is written if the provider doesn't offer the new value. */
  async function assertOffered() {
    if (field === 'status' && !github) {
      const transition = (await provider.transitions(key)).find(
        ({ id, to }) => id === task.transition && to?.id === task.value,
      );
      if (!transition) fail('unavailable');
      if (transition.requiresFields) fail('needs-fields');
    } else if (field === 'assignee' && !github && task.value !== null) {
      if (!(await provider.validateAssignee(key, task.value)))
        fail('unavailable');
    } else if (field === 'label' && github && task.added.length) {
      const offered = (await provider.labels(key)).map(({ name }) => name);
      if (!task.added.every((label) => offered.includes(label)))
        fail('unavailable');
    }
  }

  function writes(current) {
    const { value, added, removed } = task;
    if (github) {
      if (field === 'status') return [['PATCH', '', { state: value }]];
      if (field === 'assignee')
        return [
          ...(value === null
            ? []
            : [['POST', '/assignees', { assignees: [task.login] }]]),
          ...current.map(({ name }) => [
            'DELETE',
            '/assignees',
            { assignees: [name] },
          ]),
        ];
      return [
        ...(added.length ? [['POST', '/labels', { labels: added }]] : []),
        ...removed.map((l) => ['DELETE', '/labels/' + encodeURIComponent(l)]),
      ];
    }
    if (field === 'status')
      return [
        ['POST', '/transitions', { transition: { id: task.transition } }],
      ];
    if (field === 'priority')
      return [['PUT', '', { fields: { priority: { id: value } } }]];
    if (field === 'assignee')
      return [
        ['PUT', '', { fields: { assignee: value && { accountId: value } } }],
      ];
    const labels = [
      ...added.map((label) => ({ add: label })),
      ...removed.map((label) => ({ remove: label })),
    ];
    return [['PUT', '', { update: { labels } }]];
  }

  /** How much of a write GitHub's answer to it already has. */
  function shownBy([method, path, body], answer) {
    const all = (isShown) => ({ any: isShown, all: isShown });
    if (field === 'status') return all(answer?.state === body.state);
    const isPerson = field === 'assignee';
    const found = isPerson ? answer?.assignees : answer;
    if (!Array.isArray(found)) return all(false);
    const names = found.map((item) => (isPerson ? item?.login : item?.name));
    if (method === 'POST') {
      const wanted = isPerson ? body.assignees : body.labels;
      return {
        any: wanted.some((name) => names.includes(name)),
        all: wanted.every((name) => names.includes(name)),
      };
    }
    const removed = isPerson
      ? body.assignees[0]
      : decodeURIComponent(path.slice('/labels/'.length));
    return all(!names.includes(removed));
  }

  async function save() {
    const { before, after, added, removed } = task;
    const isSame = (ids, others) =>
      ids.length === others.length && ids.every((id) => others.includes(id));
    // Labels that other people add or remove don't matter to whether these ones arrived.
    const isSaved = (ids) =>
      field === 'label'
        ? added.every((id) => ids.includes(id)) &&
          !removed.some((id) => ids.includes(id))
        : isSame(ids, after);
    const isUntouched = (ids) =>
      field === 'label'
        ? !added.some((id) => ids.includes(id)) &&
          removed.every((id) => ids.includes(id))
        : isSame(ids, before);
    // What the issue had after some of the writes but not all.
    const isBetween = (ids) =>
      removed.some((_, done) => {
        const gone = removed.slice(0, done);
        const left = [...before, ...added].filter((id) => !gone.includes(id));
        return isSame(ids, left);
      });

    const current = await readCurrent();
    const ids = idsOf(current);
    if (task.checkOnly || isSaved(ids) || !isSame(ids, before)) return current;
    await assertOffered();
    const steps = writes(current);
    if (!hasRoomFor(steps.length + 1)) fail('limited');

    let accepted = 0;
    let isDenied = false;
    let wasShown = false;
    let wasAllShown = github;
    try {
      for (const step of steps) {
        const [method, path, body] = step;
        const answer = await fetch(url + path, {
          method,
          headers: { ...headers, 'Content-Type': 'application/json' },
          ...(body ? { body: JSON.stringify(body) } : {}),
        });
        // GitHub can leave the new person out. The issue then keeps the one it has.
        if (path === '/assignees' && method === 'POST') {
          const people = (await answer.json()).assignees.map(githubPerson);
          isDenied = !people.some(({ id }) => id === task.value);
          if (isDenied) break;
        }
        if (github) {
          const shown = shownBy(step, await answer.json());
          wasShown ||= shown.any;
          wasAllShown &&= shown.all;
        }
        accepted++;
      }
    } catch ({ status }) {
      // Only a refusal says that nothing happened. A label may be gone because someone removed it.
      const isRefusal =
        status !== undefined &&
        ['denied', 'expired', 'limited', 'refused'].includes(reason());
      const isGone = steps[accepted][0] === 'DELETE' && status === 404;
      if (isRefusal && !accepted && !isGone) throw Error();
      isDenied = isRefusal && reason() === 'denied';
    }
    renew();
    let now;
    try {
      now = await readCurrent();
    } catch {
      fail('unknown');
    }
    // GitHub accepts a change that the token may not make, and leaves it out.
    const isIgnored = github && accepted === steps.length;
    // The read can be older than the answers to the writes.
    if (isIgnored && wasAllShown && isBetween(idsOf(now))) fail('unknown');
    if (isUntouched(idsOf(now))) {
      if (wasShown) fail('unknown');
      if (isDenied || isIgnored) fail('denied');
    }
    return now;
  }

  if (action === 'save') return { current: await save() };
  const current = await readCurrent();
  const { choices, next } = await listChoices(current);
  if (choices.length > MAX_CHOICES) fail('limited');
  return { current, choices, ...(next === undefined ? {} : { next }) };
}
