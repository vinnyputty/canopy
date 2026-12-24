import { createRequire } from 'node:module';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';
import { parseTask, runTask } from './issue-fields.mjs';
import { TEXT_ACTIONS, parseText, runText } from './issue-text.mjs';
import {
  LONGEST_REQUEST,
  readJira,
  jiraConnection,
  retryAfterTime,
} from './jira-tree.mjs';

/** Everything that is about one issue, named by its key. */
const ISSUE_ACTIONS = ['title', 'choices', 'save', ...TEXT_ACTIONS];
const MAX_CALLS = 128;
const MAX_KNOWN_BYTES = 32 * 1024 * 1024;
/** Both providers count requests by the hour at most. */
const LONGEST_WAIT_UNTIL = 60 * 60 * 1000;

/** What one process remembers between reads, so an unchanged tree costs little to read again. */
export class Memory {
  forget() {
    this.bytes = 0;
    this.pages = new Map();
    this.comments = new Map();
    this.priorities = new Map();
  }
  serve(account) {
    const owner = JSON.stringify(account);
    if (this.owner === owner) return;
    this.owner = owner;
    this.forget();
  }
  keep(url, etag, body) {
    this.bytes += body.length - (this.pages.get(url)?.body.length ?? 0);
    if (this.bytes > MAX_KNOWN_BYTES) {
      this.forget();
      this.bytes = body.length;
    }
    this.pages.set(url, { etag, body });
  }
}

/** Whether a provider asked for a pause, and for how many milliseconds if it said. */
async function requestedPause(provider, response, now) {
  const { status, headers } = response;
  // Times are compared with the provider's clock, because this computer's may be wrong.
  const theirs = Date.parse(headers.get('date'));
  const from = Number.isFinite(theirs) ? theirs : now;
  const until = (time) => Math.min(time - from, LONGEST_WAIT_UNTIL);
  const retryAfter = headers.get('retry-after');
  const named = retryAfterTime(retryAfter, from);
  const asked =
    named === undefined
      ? null
      : /^\s*\d/.test(retryAfter)
        ? named - from
        : until(named);
  if (provider === 'jira') return status === 429 ? { wait: asked } : undefined;
  const spent = headers.get('x-ratelimit-remaining') === '0';
  if (status !== 429 && status !== 403) return undefined;
  if (status === 403 && !spent) {
    const body = await response.json().catch(() => null);
    if (!/rate limit/i.test(String(body?.message ?? ''))) return undefined;
  }
  const reset = Number(headers.get('x-ratelimit-reset')) * 1000;
  return { wait: asked ?? (spent && reset > from ? until(reset) : null) };
}

export async function handle(
  request,
  transport = globalThis.fetch,
  memory = new Memory(),
  now = Date.now,
) {
  let failure = 'invalid';
  let pause;
  const reply = (result) => (pause ? { ...result, pause } : result);
  try {
    const { action, account: a, path, key } = request;
    if (
      !a ||
      !['github', 'jira'].includes(a.provider) ||
      !['verify', a.provider, ...ISSUE_ACTIONS].includes(action) ||
      typeof a.token !== 'string' ||
      !a.token ||
      /[\r\n\x00]/.test(a.token)
    )
      throw Error();
    memory.serve(a);
    let signal = AbortSignal.timeout(LONGEST_REQUEST);
    let calls = 0;
    const fetch = async (url, init = {}) => {
      if (pause || ++calls > MAX_CALLS) {
        failure = 'limited';
        throw Error();
      }
      failure = 'offline';
      // GitHub doesn't count an unchanged answer against the account's limit.
      const known = action === 'github' ? memory.pages.get(url) : undefined;
      // GitHub answers with a redirect if the issue was moved. It isn't followed, so the token only
      // goes to the address that was asked.
      const root = action === 'github' && /\/issues\/\d+$/.test(url);
      const response = await transport(url, {
        ...init,
        ...(known
          ? { headers: { ...init.headers, 'If-None-Match': known.etag } }
          : {}),
        redirect: root ? 'manual' : 'error',
        signal,
      });
      if (known && response.status === 304)
        return {
          ok: true,
          status: 200,
          json: async () => JSON.parse(known.body),
        };
      pause = await requestedPause(a.provider, response, now());
      if (
        !response.ok &&
        !(a.provider === 'jira' && action === 'jira' && response.status === 400)
      ) {
        failure = pause
          ? 'limited'
          : response.status === 401
            ? 'expired'
            : root && [301, 302, 307, 308, 404, 410].includes(response.status)
              ? 'gone'
              : [403, 404, 410].includes(response.status)
                ? 'denied'
                : action !== 'title' &&
                    init.method &&
                    [400, 409, 422].includes(response.status)
                  ? 'refused'
                  : 'offline';
        throw Object.assign(Error(), { status: response.status });
      }
      failure = 'invalid';
      const body = await response.text();
      if (Buffer.byteLength(body) > 8 * 1024 * 1024) {
        failure = 'limited';
        throw Error();
      }
      const data = response.status === 204 ? null : JSON.parse(body);
      const etag = response.headers.get('etag');
      if (action === 'github' && etag) memory.keep(url, etag, body);
      return {
        ok: response.ok,
        status: response.status,
        date: Date.parse(response.headers.get('date')),
        json: async () => data,
        text: async () => body,
      };
    };
    async function readIssue(url, headers, github, field) {
      const issue = await (
        await fetch(url + (github ? '' : '?fields=' + field), { headers })
      ).json();
      if (
        String(issue?.id) !== request.id ||
        (github
          ? issue.pull_request ||
            issue.html_url?.toLowerCase() !==
              url.replace('api.github.com/repos/', 'github.com/').toLowerCase()
          : issue.key !== key)
      ) {
        failure = 'denied';
        throw Error();
      }
      return issue;
    }
    const isText = TEXT_ACTIONS.includes(action);
    const parseEdit = isText ? parseText : parseTask;
    const edit = (task, issue) =>
      (isText ? runText : runTask)(task, {
        ...issue,
        key,
        fetch,
        readIssue,
        fail: (reason) => {
          failure = reason;
          throw Error();
        },
        reason: () => failure,
        hasRoomFor: (count) => calls + count <= MAX_CALLS,
        renew: () => (signal = AbortSignal.timeout(LONGEST_REQUEST)),
      });
    async function editTitle(url, headers, github) {
      const { id, original, value, checkOnly } = request;
      if (
        typeof id !== 'string' ||
        !/^[1-9]\d*$/.test(id) ||
        typeof original !== 'string' ||
        typeof value !== 'string' ||
        !value.trim() ||
        /[\p{Cc}]/u.test(value) ||
        [...value].length > (github ? 256 : 255) ||
        typeof checkOnly !== 'boolean'
      )
        throw Error();
      const read = async () => {
        const issue = await readIssue(url, headers, github, 'summary');
        const title = github ? issue.title : issue.fields?.summary;
        if (typeof title !== 'string') throw Error();
        return title;
      };
      const current = await read();
      if (checkOnly || current !== original || current === value)
        return current;
      try {
        await fetch(url, {
          method: github ? 'PATCH' : 'PUT',
          headers: { ...headers, 'Content-Type': 'application/json' },
          body: JSON.stringify(
            github ? { title: value } : { fields: { summary: value } },
          ),
        });
      } catch {
        if (['denied', 'expired', 'limited'].includes(failure)) throw Error();
      }
      signal = AbortSignal.timeout(LONGEST_REQUEST);
      try {
        return await read();
      } catch {
        failure = 'unknown';
        throw Error();
      }
    }
    let data;
    if (a.provider === 'github') {
      if (
        !Array.isArray(a.repositories) ||
        !a.repositories.length ||
        a.repositories.length > 100 ||
        a.repositories.some(
          (r) =>
            typeof r !== 'string' ||
            !/^[A-Za-z0-9-]+\/[A-Za-z0-9_.-]+$/.test(r) ||
            ['.', '..'].includes(r.split('/')[1]),
        ) ||
        new Set(a.repositories.map((r) => r.split('/')[0].toLowerCase()))
          .size !== 1
      )
        throw Error();
      const get = async (p) =>
        (
          await fetch('https://api.github.com' + p, {
            headers: {
              Authorization: 'Bearer ' + a.token,
              Accept: 'application/vnd.github+json',
            },
          })
        ).json();
      if (ISSUE_ACTIONS.includes(action)) {
        const match =
          typeof key === 'string' &&
          /^([a-zA-Z0-9-]+\/[a-zA-Z0-9_.-]+)#([1-9]\d*)$/.exec(key);
        if (
          !match ||
          !a.repositories.some(
            (repo) => repo.toLowerCase() === match[1].toLowerCase(),
          )
        )
          throw Error();
        const root = 'https://api.github.com';
        const url = root + '/repos/' + match[1] + '/issues/' + match[2];
        const headers = {
          Authorization: 'Bearer ' + a.token,
          Accept: 'application/vnd.github+json',
        };
        data =
          action === 'title'
            ? await editTitle(url, headers, true)
            : await edit(parseEdit(request, true), {
                github: true,
                repository: match[1],
                url,
                root,
                headers,
              });
      } else if (action === 'verify') {
        const user = await get('/user');
        if (
          !Number.isSafeInteger(user.id) ||
          user.id <= 0 ||
          typeof user.login !== 'string' ||
          !user.login
        )
          throw Error();
        for (const repo of a.repositories) {
          if (
            !Array.isArray(await get('/repos/' + repo + '/issues?per_page=1'))
          )
            throw Error();
        }
        data = { id: String(user.id), label: user.login };
      } else {
        if (typeof path !== 'string') throw Error();
        const match =
          /^\/repos\/([^/]+\/[^/]+)\/issues\/[1-9]\d*(?:\/(?:comments|sub_issues|dependencies\/(?:blocked_by|blocking))\?per_page=100&page=([1-9]|10))?$/.exec(
            path,
          );
        if (
          !match ||
          !a.repositories.some(
            (repo) => repo.toLowerCase() === match[1].toLowerCase(),
          )
        )
          throw Error();
        data = await get(path);
      }
    } else {
      if (
        typeof a.site !== 'string' ||
        !/^[a-z0-9][a-z0-9-]*\.atlassian\.net$/.test(a.site) ||
        typeof a.email !== 'string' ||
        !a.email.includes('@') ||
        /[:\r\n\x00]/.test(a.email) ||
        typeof a.scoped !== 'boolean'
      )
        throw Error();
      if (ISSUE_ACTIONS.includes(action)) {
        if (typeof key !== 'string' || !/^[A-Z][A-Z0-9_]*-[1-9]\d*$/.test(key))
          throw Error();
        const task = action === 'title' ? null : parseEdit(request, false);
        const { base, headers } = await jiraConnection(a, fetch);
        const url = base + '/rest/api/3/issue/' + key;
        data = task
          ? await edit(task, { github: false, url, root: base, headers })
          : await editTitle(url, headers, false);
      } else if (action === 'verify') {
        const { base, options, headers } = await jiraConnection(a, fetch);
        const user = await (
          await fetch(base + '/rest/api/3/myself', { ...options, headers })
        ).json();
        if (
          typeof user.accountId !== 'string' ||
          !user.accountId ||
          typeof user.displayName !== 'string'
        )
          throw Error();
        const projects = await (
          await fetch(base + '/rest/api/3/project/search?maxResults=1', {
            ...options,
            headers,
          })
        ).json();
        if (!Array.isArray(projects.values)) throw Error();
        if (!projects.values.length) {
          failure = 'denied';
          throw Error();
        }
        const projectId = projects.values[0]?.id;
        if (typeof projectId !== 'string' || !/^[1-9]\d*$/.test(projectId))
          throw Error();
        const query = new URLSearchParams({
          jql: 'project = ' + projectId,
          fields: 'id',
          maxResults: '1',
        });
        const issues = await (
          await fetch(base + '/rest/api/3/search/jql?' + query, {
            ...options,
            headers,
          })
        ).json();
        if (!Array.isArray(issues.issues)) throw Error();
        data = { id: user.accountId, label: user.displayName };
      } else {
        const result = await readJira(
          ['jira', a.site, key, ...(a.scoped ? ['--scoped'] : [])],
          () => a.email + '\n' + a.token,
          fetch,
          {
            single: true,
            descriptions: true,
            known: memory.comments,
            priorities: memory.priorities,
            now,
          },
        );
        data = result[0];
      }
    }
    return reply({ ok: true, data });
  } catch {
    return reply({ ok: false, error: failure });
  }
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  const memory = new Memory();
  // Reads Electron workspaces and nothing else. Such a process never sees a token.
  const workspace = process.argv[2] === 'workspace';
  const longest = workspace ? 32 * 1024 * 1024 : 1024 * 1024;
  const { readForNative } = !workspace
    ? {}
    : import.meta.bundled
      ? await import('../src/shared/native-import.ts')
      : createRequire(import.meta.url)('../src/shared/native-import.ts');
  for await (const line of createInterface({
    input: process.stdin,
    crlfDelay: Infinity,
  })) {
    let result;
    try {
      result =
        line.length > longest
          ? { ok: false, error: 'limited' }
          : workspace
            ? readForNative(JSON.parse(line).contents)
            : await handle(JSON.parse(line), globalThis.fetch, memory);
    } catch {
      result = { ok: false, error: 'invalid' };
    }
    process.stdout.write(JSON.stringify(result) + '\n');
  }
}
