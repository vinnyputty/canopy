import { createRequire } from 'node:module';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';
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
/** How many parts of a GitHub tree one request may name, and how many are read at a time. */
const MAX_PATHS = 100;
const AT_ONCE = 6;
/** How long one try of a read may take before it counts as failed, and the pause before the next. */
const LONGEST_TRY = 30_000;
const BEFORE_RETRY = 500;
/** GitHub makes an account wait that reads more than 900 times a minute. */
const MOST_READS = 850;
const COUNTED_FOR = 60_000;
/** Both providers count requests by the hour at most. */
const LONGEST_WAIT_UNTIL = 60 * 60 * 1000;

/** What one process remembers between reads, so an unchanged tree costs little to read again. */
export class Memory {
  /** When the last reads started, by a clock that is never moved back. */
  reads = [];
  /** Waits until one more read stays within what GitHub allows. */
  async room(signal, most = MOST_READS, within = COUNTED_FOR) {
    while (this.reads.length >= most) {
      const left = this.reads.at(-most) + within - performance.now();
      if (left <= 0) break;
      await sleep(left, undefined, { signal });
    }
    this.reads = [...this.reads.slice(1 - most), performance.now()];
  }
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
  stop = new AbortController().signal,
) {
  let failure = 'invalid';
  let pause;
  const reply = (result) => (pause ? { ...result, pause } : result);
  try {
    const { action, account: a, path, paths, key } = request;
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
    const reads = action === 'github' || action === 'jira';
    const halt = new AbortController();
    const halted = AbortSignal.any([stop, halt.signal]);
    // Several reads can be under way, so each error says why it happened.
    const failed = (reason, status) => {
      failure = reason;
      return Object.assign(Error(), { reason, status });
    };
    const fetch = async (url, init = {}) => {
      if (!reads) return attempt(url, init, signal);
      const once = async () => {
        if (action === 'github') await memory.room(halted);
        const limits = [halted, AbortSignal.timeout(LONGEST_TRY)];
        if (action === 'jira') limits.push(signal);
        return attempt(url, init, AbortSignal.any(limits));
      };
      try {
        return await once();
      } catch (error) {
        const again =
          error.reason === 'offline' &&
          (error.status === undefined || error.status >= 500) &&
          !halted.aborted &&
          !(action === 'jira' && signal.aborted);
        if (!again) throw error;
        await sleep(BEFORE_RETRY, undefined, { signal: halted });
        return once();
      }
    };
    const attempt = async (url, init, signal) => {
      if (pause || (!paths && ++calls > MAX_CALLS)) throw failed('limited');
      failure = 'offline';
      // GitHub doesn't count an unchanged answer against the account's limit.
      const known = action === 'github' ? memory.pages.get(url) : undefined;
      // GitHub answers with a redirect if the issue was moved. It isn't followed, so the token only
      // goes to the address that was asked.
      const root = action === 'github' && /\/issues\/\d+$/.test(url);
      const unreachable = () => {
        throw failed('offline');
      };
      const response = await transport(url, {
        ...init,
        ...(known
          ? { headers: { ...init.headers, 'If-None-Match': known.etag } }
          : {}),
        redirect: root ? 'manual' : 'error',
        signal,
      }).catch(unreachable);
      if (known && response.status === 304)
        return {
          ok: true,
          status: 200,
          json: async () => JSON.parse(known.body),
        };
      const asked = await requestedPause(a.provider, response, now());
      pause ??= asked;
      if (
        !response.ok &&
        !(a.provider === 'jira' && action === 'jira' && response.status === 400)
      ) {
        const reason = asked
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
        throw failed(reason, response.status);
      }
      failure = 'invalid';
      const body = await (reads
        ? response.text().catch(unreachable)
        : response.text());
      if (Buffer.byteLength(body) > 8 * 1024 * 1024) throw failed('limited');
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
      /** Reads several addresses at once. One that is refused for good leaves the others alone. */
      const readAll = async (wanted) => {
        const answers = [];
        let next = 0;
        let fatal;
        const read = async (path) => {
          try {
            return { data: await get(path) };
          } catch ({ reason = 'invalid' }) {
            if (reason === 'denied' || reason === 'gone')
              return { error: reason };
            // The answer was too long to take in. It would be the next time as well.
            if (reason === 'limited' && !pause) return { error: 'denied' };
            // The app keeps the links it had.
            if (
              path.includes('/dependencies/') &&
              ['offline', 'invalid'].includes(reason)
            )
              return { error: 'offline' };
            fatal ??= reason;
            halt.abort();
          }
        };
        const lane = async () => {
          while (!halted.aborted && next < wanted.length) {
            const i = next++;
            answers[i] = await read(wanted[i]);
          }
        };
        await Promise.all(Array.from({ length: AT_ONCE }, lane));
        if (stop.aborted) fatal ??= 'offline';
        if (fatal) throw failed(fatal);
        return answers;
      };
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
        const wanted = paths ?? [path];
        if (!Array.isArray(wanted) || wanted.length > MAX_PATHS) throw Error();
        for (const path of wanted) {
          const match =
            typeof path === 'string' &&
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
        }
        data = paths ? await readAll(wanted) : await get(path);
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
            partial: true,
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
  const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
  // The app closes the input when nobody waits for the answer. Changes are still finished.
  const stop = new AbortController();
  lines.on('close', () => stop.abort());
  for await (const line of lines) {
    let result;
    try {
      result =
        line.length > longest
          ? { ok: false, error: 'limited' }
          : workspace
            ? readForNative(JSON.parse(line).contents)
            : await handle(
                JSON.parse(line),
                globalThis.fetch,
                memory,
                Date.now,
                stop.signal,
              );
    } catch {
      result = { ok: false, error: 'invalid' };
    }
    process.stdout.write(JSON.stringify(result) + '\n');
  }
}
