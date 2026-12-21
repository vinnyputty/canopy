import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';
import { readJira, jiraConnection } from './jira-tree.mjs';

export async function handle(request, transport = globalThis.fetch) {
  let failure = 'invalid';
  try {
    const { action, account: a, path, key } = request;
    if (
      !a ||
      !['github', 'jira'].includes(a.provider) ||
      !['verify', a.provider, 'title'].includes(action) ||
      typeof a.token !== 'string' ||
      !a.token ||
      /[\r\n\x00]/.test(a.token)
    )
      throw Error();
    let signal = AbortSignal.timeout(60000);
    let calls = 0;
    const fetch = async (url, init = {}) => {
      if (++calls > 128) {
        failure = 'limited';
        throw Error();
      }
      failure = 'offline';
      const response = await transport(url, {
        ...init,
        redirect: 'error',
        signal,
      });
      if (
        !response.ok &&
        !(a.provider === 'jira' && action === 'jira' && response.status === 400)
      ) {
        failure =
          response.status === 401
            ? 'expired'
            : response.status === 403 || response.status === 404
              ? 'denied'
              : response.status === 429
                ? 'limited'
                : 'offline';
        throw Error();
      }
      failure = 'invalid';
      const body = await response.text();
      if (Buffer.byteLength(body) > 8 * 1024 * 1024) {
        failure = 'limited';
        throw Error();
      }
      const data = response.status === 204 ? null : JSON.parse(body);
      return {
        ok: response.ok,
        status: response.status,
        json: async () => data,
        text: async () => body,
      };
    };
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
        const issue = await (
          await fetch(url + (github ? '' : '?fields=summary'), { headers })
        ).json();
        if (
          String(issue?.id) !== id ||
          (github
            ? issue.pull_request ||
              issue.html_url?.toLowerCase() !==
                url
                  .replace('api.github.com/repos/', 'github.com/')
                  .toLowerCase()
            : issue.key !== key)
        ) {
          failure = 'denied';
          throw Error();
        }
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
      signal = AbortSignal.timeout(60000);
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
      if (action === 'title') {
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
        data = await editTitle(
          'https://api.github.com/repos/' + match[1] + '/issues/' + match[2],
          {
            Authorization: 'Bearer ' + a.token,
            Accept: 'application/vnd.github+json',
          },
          true,
        );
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
      if (action === 'title') {
        if (typeof key !== 'string' || !/^[A-Z][A-Z0-9_]*-[1-9]\d*$/.test(key))
          throw Error();
        const { base, headers } = await jiraConnection(a, fetch);
        data = await editTitle(
          base + '/rest/api/3/issue/' + key,
          headers,
          false,
        );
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
          { single: true, descriptions: true },
        );
        data = result[0];
      }
    }
    return { ok: true, data };
  } catch {
    return { ok: false, error: failure };
  }
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  for await (const line of createInterface({
    input: process.stdin,
    crlfDelay: Infinity,
  })) {
    let result;
    try {
      result =
        line.length > 1024 * 1024
          ? { ok: false, error: 'limited' }
          : await handle(JSON.parse(line));
    } catch {
      result = { ok: false, error: 'invalid' };
    }
    process.stdout.write(JSON.stringify(result) + '\n');
  }
}
