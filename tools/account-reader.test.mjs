import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { realpathSync } from 'node:fs';
import { createServer } from 'node:http';
import { setTimeout as sleep } from 'node:timers/promises';
import { handle, Memory } from './account-reader.mjs';
const account = {
  provider: 'github',
  repositories: ['owner/repo'],
  token: 'secret',
};
const response = (data, status = 200, headers = {}) =>
  new Response(JSON.stringify(data), { status, headers });
/** GitHub always says why. A 403 without a reason can mean anything. */
const refusal = (status = 403) =>
  response({ message: 'Must have admin rights: secret' }, status);
test('verifies identity and selected repository access', async () => {
  const urls = [];
  const result = await handle(
    { action: 'verify', account },
    async (url, init) => {
      urls.push(url);
      assert.equal(init.redirect, 'error');
      return response(url.endsWith('/user') ? { id: 42, login: 'person' } : []);
    },
  );
  assert.deepEqual(result, { ok: true, data: { id: '42', label: 'person' } });
  assert.equal(urls.length, 2);
});
test('refuses unselected paths and URL injection without transport', async () => {
  for (const path of [
    '/repos/owner/repo/issues/1/dependencies/blocked_by?per_page=100&page=11',
    '/repos/owner/repo/issues/1/dependencies/related?per_page=100&page=1',
    '/repos/owner/other/issues/1/dependencies/blocking?per_page=100&page=1',
    'https://evil.test',
    '/repos/other/repo/issues/1',
    '/repos/owner/repo/issues/1?token=secret',
    '/repos/owner/repo/issues/1/comments?per_page=100&page=11',
  ]) {
    assert.deepEqual(
      await handle({ action: 'github', account, path }, () => {
        throw Error('called');
      }),
      { ok: false, error: 'invalid' },
    );
  }
});
test('sanitizes transport and provider failures', async () => {
  for (const [status, error] of [
    [401, 'expired'],
    [403, 'denied'],
    [404, 'denied'],
    [500, 'offline'],
  ]) {
    assert.deepEqual(
      await handle({ action: 'verify', account }, async () => refusal(status)),
      { ok: false, error },
    );
  }
  assert.deepEqual(
    await handle({ action: 'verify', account }, async () => {
      throw Error('secret');
    }),
    { ok: false, error: 'offline' },
  );
});
test('classic Jira identity uses fixed site and credentials', async () => {
  const result = await handle(
    {
      action: 'verify',
      account: {
        provider: 'jira',
        site: 'example.atlassian.net',
        email: 'me@example.com',
        token: 'secret',
        scoped: false,
      },
    },
    async (url) => {
      if (url.includes('/project/search?'))
        return response({ values: [{ id: '10' }] });
      if (url.includes('/search/jql?')) return response({ issues: [] });
      assert.equal(url, 'https://example.atlassian.net/rest/api/3/myself');
      return response({ accountId: '123', displayName: 'Person' });
    },
  );
  assert.deepEqual(result, { ok: true, data: { id: '123', label: 'Person' } });
});

test('a rate limit says when the provider allows the next read', async () => {
  const now = Date.parse('2026-12-23T10:00:00Z');
  const date = 'Wed, 23 Dec 2026 10:02:00 GMT';
  const reset = String(now / 1000 + 600);
  // The provider's own clock, when this computer's is behind or ahead.
  const later = 'Wed, 23 Dec 2026 10:05:00 GMT';
  const hourEarlier = 'Wed, 23 Dec 2026 09:00:00 GMT';
  const spent = { 'x-ratelimit-remaining': '0', 'x-ratelimit-reset': reset };
  const github = {
    action: 'github',
    account,
    path: '/repos/owner/repo/issues/1',
  };
  const jira = { action: 'jira', account: jiraAccount, key: 'A-1' };
  for (const [request, status, headers, body, wait] of [
    [github, 429, { 'retry-after': '90' }, {}, 90_000],
    [jira, 429, { 'retry-after': '90' }, {}, 90_000],
    [jira, 429, { 'retry-after': '7200' }, {}, 7_200_000],
    [jira, 429, { 'retry-after': date }, {}, 120_000],
    [jira, 429, { 'retry-after': date, date: hourEarlier }, {}, 3_600_000],
    [github, 403, { ...spent, date: later }, {}, 300_000],
    [github, 403, { ...spent, date: 'soon' }, {}, 600_000],
    [github, 403, { ...spent, date: hourEarlier }, {}, 3_600_000],
    [jira, 429, {}, {}, null],
    [jira, 429, { 'retry-after': 'soon' }, {}, null],
    [jira, 429, { 'retry-after': '-5' }, {}, null],
    [jira, 429, { 'retry-after': 'Wed, 23 Dec 2020 10:00:00 GMT' }, {}, null],
    [github, 403, spent, {}, 600_000],
    [github, 403, { 'x-ratelimit-remaining': '0' }, {}, null],
    [
      github,
      403,
      { 'x-ratelimit-remaining': '7', 'x-ratelimit-reset': reset },
      { message: 'You have exceeded a secondary rate limit.' },
      null,
    ],
    [github, 403, {}, { message: 'You triggered abuse detection.' }, null],
    [github, 403, { 'retry-after': '90' }, { message: 'Forbidden' }, 90_000],
    [github, 403, { 'retry-after': 'soon' }, { message: 'Forbidden' }, null],
    [jira, 403, { 'retry-after': '90' }, {}, 90_000],
  ]) {
    assert.deepEqual(
      await handle(
        request,
        async () => response(body, status, headers),
        new Memory(),
        () => now,
      ),
      { ok: false, error: 'limited', pause: { wait } },
      JSON.stringify([request.action, status, headers]),
    );
  }
});
test('an unchanged GitHub answer is asked for by its tag and served from memory', async () => {
  const memory = new Memory();
  const sent = [];
  const read = (who = account) =>
    handle(
      { action: 'github', account: who, path: '/repos/owner/repo/issues/1' },
      async (url, init) => {
        sent.push(init.headers['If-None-Match']);
        return init.headers['If-None-Match']
          ? new Response(null, { status: 304 })
          : response({ title: 'Same' }, 200, { etag: '"one"' });
      },
      memory,
    );
  for (let i = 0; i < 2; i++)
    assert.deepEqual(await read(), { ok: true, data: { title: 'Same' } });
  assert.deepEqual(sent, [undefined, '"one"']);
  await read({ ...account, token: 'another' });
  assert.equal(sent[2], undefined);
  memory.keep('large', '"two"', 'x'.repeat(33 * 1024 * 1024));
  await read({ ...account, token: 'another' });
  assert.equal(sent[3], undefined);
});
const jiraTree = (issues, comments) => async (url) => {
  const { pathname, searchParams } = new URL(url);
  const found = /issue\/([^/]+)(\/comment)?$/.exec(pathname);
  if (found?.[2]) return comments(found[1]);
  const issue = ([key, updated], i) => ({
    id: String(i + 1),
    key,
    fields: {
      summary: key,
      updated,
      status: { name: 'Open', statusCategory: { key: 'new' } },
      parent: i ? { key: 'A-1' } : null,
      issuetype: { name: 'Task' },
      issuelinks: [],
    },
  });
  const all = Object.entries(issues).map(issue);
  if (found) return response(all[0]);
  const root = searchParams.get('jql').startsWith('parent in ("A-1")');
  return response({ issues: root ? all.slice(1) : [], isLast: true });
};
const comment = (text) =>
  response({
    startAt: 0,
    total: 1,
    comments: [{ author: { displayName: 'P' }, created: '', body: text }],
  });
test('Jira comments are read again when their issue changed, and a few in turn', async () => {
  const issues = {};
  for (let i = 1; i <= 12; i++) issues['A-' + i] = 'monday';
  const memory = new Memory();
  const read = async () => {
    const asked = [];
    const result = await handle(
      { action: 'jira', account: jiraAccount, key: 'A-1' },
      jiraTree(issues, (key) => {
        asked.push(key);
        return comment('Hello');
      }),
      memory,
    );
    assert.equal(result.ok, true);
    assert.ok(
      result.data.every(
        (i) => !i.commentsIncomplete && i.comments.length === 1,
      ),
    );
    return asked;
  };
  assert.equal((await read()).length, 12);
  assert.deepEqual(await read(), ['A-1', 'A-2', 'A-3', 'A-4', 'A-5']);
  issues['A-12'] = 'tuesday';
  assert.deepEqual(await read(), ['A-6', 'A-7', 'A-8', 'A-9', 'A-10', 'A-12']);
});
test('a Jira limit during comments keeps the tree and stops asking', async () => {
  const issues = { 'A-1': 'monday', 'A-2': 'monday' };
  const memory = new Memory();
  const read = (comments) =>
    handle(
      { action: 'jira', account: jiraAccount, key: 'A-1' },
      jiraTree(issues, comments),
      memory,
    );
  await read(() => comment('Hello'));
  issues['A-2'] = 'tuesday';
  let asked = 0;
  const result = await read(() => {
    asked++;
    return response({}, 429, { 'retry-after': 'soon' });
  });
  assert.equal(asked, 1);
  assert.deepEqual(result.pause, { wait: null });
  assert.deepEqual(
    result.data.map((i) => [i.comments.length, i.commentsIncomplete]),
    [
      [1, false],
      [1, true],
    ],
  );
});

const jiraAccount = {
  provider: 'jira',
  site: 'example.atlassian.net',
  email: 'me@example.com',
  token: 'secret',
  scoped: false,
};
test('Jira issues carry who, which status and how urgent, and the order is asked for now and then', async () => {
  const issues = [
    ['A-1', '10', 'Low', null],
    ['A-2', '20', 'High', { accountId: '557:mira', displayName: 'Mira' }],
    ['A-3', '10', 'Low', null],
    ['A-4', null, null, null],
  ].map(([key, id, name, assignee], i) => ({
    id: String(i + 1),
    key,
    fields: {
      summary: key,
      status: { id: '3', name: 'Open', statusCategory: { key: 'new' } },
      parent: i ? { key: 'A-1' } : null,
      issuetype: { name: 'Task' },
      issuelinks: [],
      assignee,
      priority: id && { id, name },
      ...(i ? { labels: ['backend'] } : {}),
    },
  }));
  let asked = [];
  let answer = () => response({}, 400);
  let time = 1_800_000_000_000;
  const memory = new Memory();
  const read = async () => {
    asked = [];
    const result = await handle(
      { action: 'jira', account: jiraAccount, key: 'A-1' },
      async (url) => {
        const { pathname, searchParams } = new URL(url);
        if (pathname.endsWith('/comment'))
          return response({ comments: [], startAt: 0, total: 0 });
        if (pathname.endsWith('/issue/A-1')) return response(issues[0]);
        const jql = searchParams.get('jql');
        if (jql.includes('priority')) {
          asked.push(jql);
          return answer();
        }
        return response({
          issues: jql.includes('"A-1"') ? issues.slice(1) : [],
          isLast: true,
        });
      },
      memory,
      () => time,
    );
    assert.equal(result.ok, true);
    return result.data;
  };
  const ranks = async () => (await read()).map((i) => i.priorityRank);
  const inOrder =
    (...found) =>
    () =>
      response({ issues: found, isLast: true });
  const minutes = (count) => (time += count * 60_000);
  const none = [null, null, null, null];
  const query = ['key in ("A-1", "A-2") ORDER BY priority DESC'];

  // Jira is asked again after a while, not with every refresh.
  assert.deepEqual(await ranks(), none);
  assert.deepEqual(asked, query);
  answer = inOrder(issues[1], issues[0]);
  assert.deepEqual(await ranks(), none);
  assert.deepEqual(asked, []);
  // An order that leaves out a priority of the tree is no order.
  minutes(5);
  answer = inOrder(issues[1], {
    ...issues[0],
    fields: { ...issues[0].fields, priority: null },
  });
  assert.deepEqual(await ranks(), none);
  assert.deepEqual(asked, query);

  minutes(5);
  answer = inOrder(issues[1], issues[0]);
  const rows = await read();
  assert.deepEqual(asked, query);
  assert.deepEqual(
    rows.map((i) => [i.priorityId, i.priorityRank, i.whoId, i.labels]),
    [
      ['10', 1, null, []],
      ['20', 0, '557:mira', ['backend']],
      ['10', 1, null, ['backend']],
      [null, null, null, ['backend']],
    ],
  );
  assert.ok(rows.every((i) => i.statusId === '3'));

  // An administrator turns the order around. It shows within the hour.
  answer = inOrder(issues[0], issues[1]);
  minutes(59);
  assert.deepEqual(await ranks(), [1, 0, 1, null]);
  assert.deepEqual(asked, []);
  minutes(1);
  assert.deepEqual(await ranks(), [0, 1, 0, null]);
  assert.deepEqual(asked, query);

  // When Jira can't say, the last known order stays.
  answer = () => response({}, 400);
  minutes(60);
  assert.deepEqual(await ranks(), [0, 1, 0, null]);
  assert.deepEqual(asked, query);
  assert.deepEqual(await ranks(), [0, 1, 0, null]);
  assert.deepEqual(asked, []);
  // It also stays when issues with another priority come and go. The newest one counts.
  const [, second] = issues;
  const { priority } = second.fields;
  const third = { id: '30', name: 'Medium' };
  issues[2].fields.priority = third;
  answer = inOrder(second, issues[2], issues[0]);
  assert.deepEqual(await ranks(), [2, 0, 1, null]);
  issues[2].fields.priority = issues[0].fields.priority;
  answer = () => response({}, 400);
  minutes(5);
  assert.deepEqual(await ranks(), [2, 0, 2, null]);
  assert.deepEqual(asked, query);
  second.fields.priority = third;
  assert.deepEqual(await ranks(), [2, 1, 2, null]);
  // An order that doesn't rank every priority of the tree is no order.
  second.fields.priority = { id: '40', name: 'Lowest' };
  assert.deepEqual(await ranks(), none);
  second.fields.priority = priority;
  // A clock that was set back doesn't keep an old order for longer.
  answer = inOrder(issues[1], issues[0]);
  minutes(-600);
  assert.deepEqual(await ranks(), [1, 0, 1, null]);
});
test('Jira verification rejects unavailable projects and malformed searches', async () => {
  for (const [projects, issues, error] of [
    [{ values: [] }, {}, 'denied'],
    [{ values: [{ id: 'oops' }] }, {}, 'invalid'],
    [{ values: [{ id: '1' }] }, {}, 'invalid'],
  ]) {
    const result = await handle(
      { action: 'verify', account: jiraAccount },
      async (url) =>
        response(
          url.includes('/myself')
            ? { accountId: 'a', displayName: 'A' }
            : url.includes('/project/search?')
              ? projects
              : issues,
        ),
    );
    assert.deepEqual(result, { ok: false, error });
  }
});
test('GitHub verification validates issue arrays and dot paths', async () => {
  assert.deepEqual(
    await handle({ action: 'verify', account }, async (url) =>
      response(url.endsWith('/user') ? { id: 1, login: 'a' } : {}),
    ),
    { ok: false, error: 'invalid' },
  );
  for (const repo of ['owner/.', 'owner/..']) {
    let called = false;
    const result = await handle(
      { action: 'verify', account: { ...account, repositories: [repo] } },
      async () => {
        called = true;
        return response({});
      },
    );
    assert.equal(called, false);
    assert.deepEqual(result, { ok: false, error: 'invalid' });
  }
});
test('scoped Jira validates tenant and site before authenticated access', async () => {
  assert.deepEqual(
    await handle(
      { action: 'verify', account: { ...jiraAccount, scoped: true } },
      async () => response({ cloudId: '../evil' }),
    ),
    { ok: false, error: 'invalid' },
  );
  let called = false;
  assert.deepEqual(
    await handle(
      {
        action: 'verify',
        account: {
          ...jiraAccount,
          site: 'example.atlassian.net/evil',
          scoped: true,
        },
      },
      async () => {
        called = true;
      },
    ),
    { ok: false, error: 'invalid' },
  );
  assert.equal(called, false);
});
test('GitHub reads sanitize access errors', async () => {
  for (const [status, error] of [
    [403, 'denied'],
    [404, 'gone'],
    [410, 'gone'],
    [500, 'offline'],
  ])
    assert.deepEqual(
      await handle(
        { action: 'github', account, path: '/repos/owner/repo/issues/1' },
        async () => refusal(status),
      ),
      { ok: false, error },
    );
  // Only the issue's own address says that the issue is gone.
  for (const status of [404, 410])
    assert.deepEqual(
      await handle(
        {
          action: 'github',
          account,
          path: '/repos/owner/repo/issues/1/comments?per_page=100&page=1',
        },
        async () => refusal(status),
      ),
      { ok: false, error: 'denied' },
    );
});
test('a moved GitHub root is refused and its new address gets no request', async () => {
  const seen = [];
  const listen = async (answer) => {
    const server = createServer((request, reply) => {
      seen.push([server === from ? 'from' : 'to', request.url]);
      answer(reply);
    });
    await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
    return server;
  };
  const address = (server) => 'http://127.0.0.1:' + server.address().port;
  let status;
  let from;
  const to = await listen((reply) => reply.end('{}'));
  from = await listen((reply) =>
    reply.writeHead(status, { Location: address(to) + '/moved' }).end('{}'),
  );
  const root = '/repos/owner/repo/issues/1';
  const read = (path) =>
    handle({ action: 'github', account, path }, (url, init) =>
      fetch(url.replace('https://api.github.com', address(from)), init),
    );
  try {
    for (status of [301, 302, 307, 308]) {
      assert.deepEqual(await read(root), { ok: false, error: 'gone' });
      assert.deepEqual(seen.splice(0), [['from', root]]);
    }
    // Only the root's own address says that the root was moved.
    const children = root + '/sub_issues?per_page=100&page=1';
    assert.deepEqual(await read(children), { ok: false, error: 'offline' });
    // A read without an answer is tried once more.
    assert.deepEqual(seen.splice(0), [
      ['from', children],
      ['from', children],
    ]);
  } finally {
    to.close();
    from.close();
  }
  // No answer at all says nothing about the root.
  assert.deepEqual(await read(root), { ok: false, error: 'offline' });
});
test('Jira tree preserves Rank fallback and sanitizes denied reads', async () => {
  let fallback = false;
  const result = await handle(
    { action: 'jira', account: jiraAccount, key: 'A-1' },
    async (url) => {
      if (url.includes('/issue/'))
        return response({
          id: '1',
          key: 'A-1',
          fields: {
            summary: 'Issue',
            status: { name: 'Open', statusCategory: { key: 'new' } },
            parent: null,
            issuetype: { name: 'Task' },
            issuelinks: [],
          },
        });
      const jql = new URL(url).searchParams.get('jql');
      if (jql.includes('Rank'))
        return response(
          { errorMessages: ["Field 'Rank' does not exist"] },
          400,
        );
      fallback = true;
      return response({ issues: [], isLast: true });
    },
  );
  assert.equal(result.ok, true);
  assert.equal(fallback, true);
  assert.deepEqual(
    await handle(
      { action: 'jira', account: jiraAccount, key: 'A-1' },
      async () => response({ token: 'secret' }, 401),
    ),
    { ok: false, error: 'expired' },
  );
});

test('GitHub dependency reads stay within selected repositories', async () => {
  for (const direction of ['blocked_by', 'blocking']) {
    const path =
      '/repos/owner/repo/issues/42/dependencies/' +
      direction +
      '?per_page=100&page=10';
    const result = await handle(
      {
        action: 'github',
        account: { ...account, repositories: ['Owner/Repo'] },
        path,
      },
      async (url, init) => {
        assert.equal(url, 'https://api.github.com' + path);
        assert.equal(init.method ?? 'GET', 'GET');
        return response([{ id: 123 }]);
      },
    );
    assert.deepEqual(result, { ok: true, data: [{ id: 123 }] });
  }
});

for (const provider of ['github', 'jira']) {
  const gh = provider === 'github';
  const request = {
    action: 'title',
    account: gh ? account : jiraAccount,
    key: gh ? 'owner/repo#1' : 'A-1',
    id: '42',
    original: 'Old',
    value: 'New',
    checkOnly: false,
  };
  const issue = (title) =>
    gh
      ? { id: 42, title, html_url: 'https://github.com/owner/repo/issues/1' }
      : { id: '42', key: 'A-1', fields: { summary: title } };
  test(
    provider +
      ' title writes once and verifies readback, including applied timeout',
    async () => {
      for (const timeout of [false, true]) {
        let reads = 0,
          writes = 0;
        const result = await handle(request, async (url, init) => {
          if (!init.method)
            return response(issue(++reads === 1 ? 'Old' : 'New'));
          writes++;
          assert.equal(init.method, gh ? 'PATCH' : 'PUT');
          assert.deepEqual(
            JSON.parse(init.body),
            gh ? { title: 'New' } : { fields: { summary: 'New' } },
          );
          if (timeout) throw Error('synthetic timeout');
          return new Response(null, { status: 204 });
        });
        assert.deepEqual(result, { ok: true, data: 'New' });
        assert.equal(reads, 2);
        assert.equal(writes, 1);
      }
    },
  );
  test(
    provider + ' stale, already applied and check-only requests never write',
    async () => {
      for (const [title, checkOnly] of [
        ['Other', false],
        ['New', false],
        ['Old', true],
        ['New', true],
      ]) {
        let calls = 0;
        assert.deepEqual(
          await handle({ ...request, checkOnly }, async (url, init) => {
            calls++;
            assert.equal(init.method, undefined);
            return response(issue(title));
          }),
          { ok: true, data: title },
        );
        assert.equal(calls, 1);
      }
    },
  );
  test(
    provider + ' title refuses wrong identity and denied writes',
    async () => {
      let calls = 0;
      assert.deepEqual(
        await handle(request, async () => {
          calls++;
          return response({ ...issue('Old'), id: 99 });
        }),
        { ok: false, error: 'denied' },
      );
      assert.equal(calls, 1);
      calls = 0;
      assert.deepEqual(
        await handle(request, async (url, init) => {
          calls++;
          return init.method ? refusal() : response(issue('Old'));
        }),
        { ok: false, error: 'denied' },
      );
      assert.equal(calls, 2);
    },
  );
  test(
    provider + ' failed readback is uncertain and retry is read-only',
    async () => {
      let calls = 0;
      assert.deepEqual(
        await handle(request, async () => {
          if (++calls === 1) return response(issue('Old'));
          throw Error('timeout');
        }),
        { ok: false, error: 'unknown' },
      );
      assert.equal(calls, 3);
      assert.deepEqual(
        await handle({ ...request, checkOnly: true }, async (url, init) => {
          assert.equal(init.method, undefined);
          return response(issue('New'));
        }),
        { ok: true, data: 'New' },
      );
    },
  );
}
test('title scope and input refusals perform no transport', async () => {
  for (const patch of [
    { key: 'other/repo#1' },
    { id: '../1' },
    { value: ' ' },
    { value: 'a\n' },
    { value: 'a'.repeat(257) },
  ]) {
    let calls = 0;
    assert.deepEqual(
      await handle(
        {
          action: 'title',
          account,
          key: 'owner/repo#1',
          id: '42',
          original: 'Old',
          value: 'New',
          checkOnly: false,
          ...patch,
        },
        async () => {
          calls++;
        },
      ),
      { ok: false, error: 'invalid' },
    );
    assert.equal(calls, 0);
  }
});

/** A made-up provider with one issue. `answers` replaces what it says to one request. */
function fakeProvider(gh) {
  const jiraStatuses = { 1: 'To do', 2: 'Doing', 3: 'Done' };
  const names = { ada: 'Ada', bo: 'Bo', 11: 'ada', 12: 'bo', 13: 'cy' };
  const fake = {
    issue: {
      id: '42',
      status: gh ? 'open' : '1',
      priority: '1',
      assignee: gh ? ['11'] : ['ada'],
      label: ['bug', 'ui'],
    },
    repositoryLabels: ['bug', 'ui', 'docs', 'a/b'],
    requiredFields: { resolution: { required: false } },
    hidden: [],
    reads: 0,
    writes: [],
    urls: [],
    /** Runs before a request is answered: 'read1', 'write1', 'read2' and so on. */
    before: {},
  };
  const api = gh
    ? 'https://api.github.com/repos/owner/repo'
    : 'https://example.atlassian.net/rest/api/3';
  const issueUrl = api + (gh ? '/issues/1' : '/issue/A-1');
  const person = (id) =>
    gh
      ? { id: Number(id), login: names[id] }
      : { accountId: id, displayName: names[id] };
  const read = () => {
    const { id, status, priority, assignee, label } = fake.issue;
    if (gh)
      return {
        id: Number(id),
        html_url: 'https://github.com/owner/repo/issues/1',
        state: status,
        assignees: assignee.map(person),
        labels: label.map((name) => ({ name })),
      };
    const fields = {
      status: {
        id: status,
        name: jiraStatuses[status],
        statusCategory: { key: status === '3' ? 'done' : 'new' },
      },
      priority: priority && { id: priority, name: 'P' + priority },
      assignee: assignee.length ? person(assignee[0]) : null,
      labels: label,
    };
    for (const name of fake.hidden) delete fields[name];
    return { id, key: 'A-1', fields };
  };
  fake.read = read;
  /** GitHub answers a change of labels with the labels, and any other with the issue. */
  fake.answerTo = (path) =>
    response(path.startsWith('/labels') ? read().labels : read());
  const write = (method, path, body) => {
    const { issue } = fake;
    if (gh && method === 'PATCH') issue.status = body.state;
    else if (gh && path === '/assignees') {
      const ids = body.assignees.map((login) =>
        login === 'ada' ? '11' : '12',
      );
      issue.assignee = issue.assignee.filter((id) => !ids.includes(id));
      if (method === 'POST') issue.assignee.push(...ids);
    } else if (gh && method === 'POST') issue.label.push(...body.labels);
    else if (gh)
      issue.label = issue.label.filter(
        (l) => path !== '/labels/' + encodeURIComponent(l),
      );
    else if (method === 'POST') issue.status = String(+body.transition.id - 10);
    else if (body.update)
      for (const { add, remove } of body.update.labels)
        issue.label = add
          ? [...issue.label, add]
          : issue.label.filter((l) => l !== remove);
    else if (body.fields.priority) issue.priority = body.fields.priority.id;
    else
      issue.assignee = body.fields.assignee
        ? [body.fields.assignee.accountId]
        : [];
  };
  const list = (url) => {
    const { pathname, searchParams } = new URL(url);
    const page = Number(searchParams.get('page'));
    if (pathname.endsWith('/assignees'))
      return page === 1 ? ['11', '12'].map(person) : [];
    if (pathname.endsWith('/labels'))
      return fake.repositoryLabels
        .slice((page - 1) * 100, page * 100)
        .map((name) => ({ name }));
    if (pathname.endsWith('/user/assignable/search')) {
      const wanted = searchParams.get('accountId');
      return ['ada', 'bo'].filter((id) => !wanted || id === wanted).map(person);
    }
    if (pathname.endsWith('/editmeta'))
      return {
        fields: fake.hidden.includes('priority')
          ? {}
          : {
              priority: {
                allowedValues: [1, 2].map((id) => ({ id, name: 'P' + id })),
              },
            },
      };
    if (pathname.endsWith('/label')) {
      const startAt = Number(searchParams.get('startAt'));
      const values = fake.repositoryLabels.slice(startAt, startAt + 1000);
      const isLast = startAt + values.length >= fake.repositoryLabels.length;
      return { startAt, isLast, values };
    }
    if (pathname.endsWith('/transitions'))
      return {
        transitions: ['1', '2', '3'].map((id) => ({
          id: '1' + id,
          name: 'Move to ' + jiraStatuses[id],
          to: {
            id,
            name: jiraStatuses[id],
            statusCategory: { key: id === '3' ? 'done' : 'new' },
          },
          fields: id === '3' ? fake.requiredFields : {},
        })),
      };
    throw Error('unexpected request ' + url);
  };
  fake.transport = async (url, init) => {
    assert.equal(init.redirect, 'error');
    fake.urls.push(url);
    const method = init.method ?? 'GET';
    if (method === 'GET') {
      if (url.split('?')[0] !== issueUrl) {
        const answer = fake.before.list?.(url);
        return answer ?? response(list(url));
      }
      const answer = fake.before['read' + ++fake.reads]?.();
      return answer ?? response(read());
    }
    assert.ok(url.startsWith(issueUrl));
    const path = url.slice(issueUrl.length);
    const body = init.body && JSON.parse(init.body);
    fake.writes.push([method, path, ...(body ? [body] : [])]);
    const apply = () => write(method, path, body);
    const answer = fake.before['write' + fake.writes.length]?.(apply);
    if (answer) return answer;
    apply();
    return gh ? fake.answerTo(path) : new Response(null, { status: 204 });
  };
  return fake;
}
const lost = () => {
  throw Error('secret');
};
const someoneElses = {
  status: '2',
  priority: null,
  assignee: [],
  label: ['bug', 'x'],
};
const theirs = {
  ...someoneElses,
  status: { id: '2', name: 'Doing', done: false },
};
const saves = {
  github: {
    status: [
      { original: 'open', value: 'closed' },
      [['PATCH', '', { state: 'closed' }]],
      { id: 'closed', name: 'Closed', done: true },
      { id: 'open', name: 'Open', done: false },
    ],
    assignee: [
      { original: '11', value: '12', login: 'bo' },
      [
        ['POST', '/assignees', { assignees: ['bo'] }],
        ['DELETE', '/assignees', { assignees: ['ada'] }],
      ],
      [{ id: '12', name: 'bo' }],
      [{ id: '11', name: 'ada' }],
    ],
    label: [
      { original: ['ui', 'bug'], value: ['bug', 'a/b', 'docs'] },
      [
        ['POST', '/labels', { labels: ['a/b', 'docs'] }],
        ['DELETE', '/labels/ui'],
      ],
      ['bug', 'a/b', 'docs'],
      ['bug', 'ui'],
    ],
  },
  jira: {
    status: [
      { original: '1', value: '3', transition: '13' },
      [['POST', '/transitions', { transition: { id: '13' } }]],
      { id: '3', name: 'Done', done: true },
      { id: '1', name: 'To do', done: false },
    ],
    priority: [
      { original: '1', value: '2' },
      [['PUT', '', { fields: { priority: { id: '2' } } }]],
      { id: '2', name: 'P2' },
      { id: '1', name: 'P1' },
    ],
    assignee: [
      { original: 'ada', value: 'bo' },
      [['PUT', '', { fields: { assignee: { accountId: 'bo' } } }]],
      [{ id: 'bo', name: 'Bo' }],
      [{ id: 'ada', name: 'Ada' }],
    ],
    label: [
      { original: ['ui', 'bug'], value: ['bug', 'new'] },
      [['PUT', '', { update: { labels: [{ add: 'new' }, { remove: 'ui' }] } }]],
      ['bug', 'new'],
      ['bug', 'ui'],
    ],
  },
};
for (const provider of ['github', 'jira']) {
  const gh = provider === 'github';
  const asked = (action, field, more) => ({
    action,
    account: gh ? account : jiraAccount,
    key: gh ? 'owner/repo#1' : 'A-1',
    id: '42',
    field,
    ...more,
  });
  const list = (fake, field, more) =>
    handle(
      asked('choices', field, { query: '', start: 0, ...more }),
      fake.transport,
    );
  for (const [field, [change, writes, after, before]] of Object.entries(
    saves[provider],
  )) {
    const save = async (fake, more) => {
      const result = await handle(
        asked('save', field, { checkOnly: false, ...change, ...more }),
        fake.transport,
      );
      assert.ok(!JSON.stringify(result).includes('secret'));
      const sent = fake.writes.map((write) => JSON.stringify(write));
      assert.equal(new Set(sent).size, sent.length, 'nothing is sent twice');
      return result;
    };
    const saved = { ok: true, data: { current: after } };
    const same = { ok: true, data: { current: before } };
    const check = (name, run) => test(`${provider} ${field} ${name}`, run);
    /** The provider as it is when the change was made already. */
    const changed = async () => {
      const fake = fakeProvider(gh);
      await save(fake);
      const { issue } = fake;
      return Object.assign(fakeProvider(gh), { issue });
    };

    check('is written once and read again', async () => {
      const fake = fakeProvider(gh);
      assert.deepEqual(await save(fake), saved);
      assert.deepEqual(fake.writes, writes);
      assert.equal(fake.reads, 2);
    });
    check('that is already right is not written', async () => {
      const fake = await changed();
      assert.deepEqual(await save(fake), saved);
      assert.deepEqual([fake.reads, fake.writes], [1, []]);
    });
    // An issue on GitHub that isn't in the first state is in the wanted one.
    if (!(gh && field === 'status'))
      check('that changed meanwhile is not written', async () => {
        const fake = fakeProvider(gh);
        fake.issue = { ...fake.issue, ...someoneElses };
        assert.deepEqual(await save(fake), {
          ok: true,
          data: { current: theirs[field] },
        });
        assert.deepEqual([fake.reads, fake.writes], [1, []]);
      });
    check('that stays the same is not written', async () => {
      const fake = fakeProvider(gh);
      assert.deepEqual(await save(fake, { value: change.original }), same);
      assert.deepEqual([fake.reads, fake.writes], [1, []]);
    });
    check('is only read by a check', async () => {
      const [untouched, done] = [fakeProvider(gh), await changed()];
      assert.deepEqual(await save(untouched, { checkOnly: true }), same);
      assert.deepEqual(await save(done, { checkOnly: true }), saved);
      for (const { reads, writes, urls } of [untouched, done])
        assert.deepEqual([reads, writes, urls.length], [1, [], 1]);
    });
    check('is not saved when the provider refuses', async () => {
      const spent = { 'x-ratelimit-remaining': '0' };
      const wait = { pause: { wait: null } };
      for (const [status, error, headers, more] of [
        [403, 'denied'],
        [401, 'expired'],
        [422, 'refused'],
        [400, 'refused'],
        [409, 'refused'],
        [429, 'limited', {}, wait],
        ...(gh ? [[403, 'limited', spent, wait]] : []),
      ]) {
        for (const step of ['read1', 'write1']) {
          if (step === 'read1' && error === 'refused') continue;
          const fake = fakeProvider(gh);
          fake.before[step] = () =>
            response({ message: 'secret' }, status, headers);
          assert.deepEqual(
            await save(fake),
            { ok: false, error, ...more },
            step + status,
          );
          assert.deepEqual(fake.writes, step === 'read1' ? [] : [writes[0]]);
          assert.equal(fake.reads, 1);
        }
      }
    });
    check('is compared again when the answer was lost', async () => {
      const large = () => new Response('x'.repeat(9 * 1024 * 1024));
      for (const answer of [
        lost,
        () => response({}, 500),
        () => response({}, 408),
        () => new Response('no JSON'),
        large,
      ]) {
        const fake = fakeProvider(gh);
        fake.before.write1 = answer;
        assert.deepEqual(await save(fake), same);
        assert.deepEqual([fake.reads, fake.writes], [2, [writes[0]]]);

        const applied = fakeProvider(gh);
        applied.before['write' + writes.length] = (apply) => {
          apply();
          return answer();
        };
        assert.deepEqual(await save(applied), saved);
        assert.deepEqual([applied.reads, applied.writes], [2, writes]);
      }
    });
    check('is unknown when it can not be read again', async () => {
      for (const answer of [
        lost,
        () => response({}, 401),
        () => refusal(),
        () => response({}, 500),
        () => response({ id: 99 }),
        () => response({ id: 42, key: 'A-1' }),
      ]) {
        const fake = fakeProvider(gh);
        fake.before.read2 = answer;
        assert.deepEqual(await save(fake), { ok: false, error: 'unknown' });
        assert.deepEqual(fake.writes, writes);
      }
      const paused = fakeProvider(gh);
      paused.before.read2 = () => response({}, 429, { 'retry-after': '9' });
      assert.deepEqual(await save(paused), {
        ok: false,
        error: 'unknown',
        pause: { wait: 9000 },
      });
    });
    if (!(gh && field === 'status'))
      check('shows what someone else saved right after', async () => {
        const fake = fakeProvider(gh);
        fake.before.read2 = () => {
          fake.issue = { ...fake.issue, ...someoneElses };
        };
        assert.deepEqual(await save(fake), {
          ok: true,
          data: { current: theirs[field] },
        });
        assert.deepEqual(fake.writes, writes);
      });
    if (gh)
      check('left out by GitHub without an error is denied', async () => {
        const fake = fakeProvider(gh);
        for (const i in writes)
          fake.before['write' + (+i + 1)] = () => fake.answerTo(writes[i][1]);
        assert.deepEqual(await save(fake), { ok: false, error: 'denied' });
        assert.deepEqual(
          [fake.reads, fake.writes],
          [2, field === 'assignee' ? writes.slice(0, 1) : writes],
        );
      });
    if (gh)
      check('is unknown if only the answer to it has it', async () => {
        const fake = fakeProvider(gh);
        const old = fake.read();
        fake.before.read2 = () => response(old);
        assert.deepEqual(await save(fake), { ok: false, error: 'unknown' });
        assert.deepEqual([fake.reads, fake.writes], [2, writes]);
      });
    else
      check('that Jira accepted without changing is not saved', async () => {
        const fake = fakeProvider(gh);
        fake.before.write1 = () => new Response(null, { status: 204 });
        assert.deepEqual(await save(fake), same);
      });
    check('needs the right issue', async () => {
      for (const id of [99, '42x', null]) {
        const fake = fakeProvider(gh);
        fake.issue.id = id;
        const denied = { ok: false, error: 'denied' };
        assert.deepEqual(await save(fake), denied);
        assert.deepEqual(await list(fake, field), denied);
        assert.deepEqual([fake.writes, fake.urls.length], [[], 2]);
      }
      const other = gh
        ? { html_url: 'https://github.com/owner/other/issues/1' }
        : { key: 'B-1' };
      const fake = fakeProvider(gh);
      fake.before.read1 = () => response({ ...fake.read(), ...other });
      assert.deepEqual(await save(fake), { ok: false, error: 'denied' });
      assert.deepEqual(fake.writes, []);
    });
    check('is not saved over a value that makes no sense', async () => {
      const wrong = gh
        ? {
            status: ['merged', null],
            assignee: [null, [{ login: 'ada' }], [{ id: 11 }]],
            label: [null, 'bug', [{ name: '' }], [{}]],
          }
        : {
            status: [null, {}, { id: '1', name: 'To do' }],
            priority: [7, { id: 1, name: 'P1' }],
            assignee: [{}, { accountId: 'a\n' }],
            label: ['bug', [1], ['x'.repeat(256)]],
          };
      for (const value of wrong[field]) {
        const fake = fakeProvider(gh);
        const name = { label: 'labels', status: gh ? 'state' : field }[field];
        const place = name ?? (gh ? 'assignees' : field);
        const answer = () => {
          const issue = fake.read();
          (gh ? issue : issue.fields)[place] = value;
          return response(issue);
        };
        fake.before = { read1: answer, read2: answer };
        const invalid = { ok: false, error: 'invalid' };
        assert.deepEqual(await save(fake), invalid, JSON.stringify(value));
        assert.deepEqual(await list(fake, field), invalid);
        assert.deepEqual(fake.writes, []);
      }
    });
    check('is refused before any request if it makes no sense', async () => {
      const long = 'x'.repeat(256);
      const many = Array.from({ length: 101 }, (_, i) => 'l' + i);
      const wrong = {
        status: [
          { original: null },
          { value: null },
          { value: '' },
          { value: ['3'] },
          ...(gh
            ? [{ value: 'merged' }, { original: 'Open' }]
            : [
                { value: long },
                { transition: undefined },
                { transition: 13 },
                { transition: '13/../1' },
              ]),
        ],
        priority: [{ original: 1 }, { value: null }, { value: long }],
        assignee: [
          { original: 11 },
          { value: undefined },
          { value: ['bo'] },
          { value: 'b\no' },
          { value: long },
          ...(gh ? [{ login: undefined }, { login: 'a/b' }] : []),
        ],
        label: [
          { original: null },
          { value: 'docs' },
          { value: ['docs', 'docs'] },
          { value: [''] },
          { value: [long] },
          { value: many },
          { original: many },
          ...(gh
            ? [
                { original: ['.'], value: [] },
                { original: ['..'], value: [] },
              ]
            : [{ value: ['two words'] }]),
        ],
      }[field];
      for (const more of [
        ...wrong,
        { checkOnly: undefined },
        { checkOnly: 'false' },
        { id: 42 },
        { id: '../1' },
        { field: 'milestone' },
        { field: 'constructor' },
        { field: undefined },
        { key: gh ? 'other/repo#1' : 'A-1/../B-1' },
        { key: gh ? 'owner/other#1' : 'https://other.atlassian.net/A-1' },
        ...(gh ? [{ field: 'priority', original: null, value: '1' }] : []),
      ]) {
        const fake = fakeProvider(gh);
        assert.deepEqual(
          await save(fake, more),
          { ok: false, error: 'invalid' },
          JSON.stringify(more),
        );
        assert.deepEqual(fake.urls, []);
      }
    });
  }
}

const listOf = (gh, fake, field, more) =>
  handle(
    {
      ...{ action: 'choices', account: gh ? account : jiraAccount },
      ...{ key: gh ? 'owner/repo#1' : 'A-1', id: '42', field },
      ...{ query: '', start: 0, ...more },
    },
    fake.transport,
  );
const saveOf = (gh, fake, more) =>
  handle(
    {
      ...{ action: 'save', account: gh ? account : jiraAccount },
      ...{ key: gh ? 'owner/repo#1' : 'A-1', id: '42', checkOnly: false },
      ...more,
    },
    fake.transport,
  );
test('the choices of a field come with what the issue has now', async () => {
  const label = (name) => ({ id: name, name });
  const status = (id, name, done, more = {}) => ({ id, name, done, ...more });
  const move = (id, name, needsFields = false) => ({
    transition: { id, name: 'Move to ' + name, needsFields },
  });
  for (const [gh, field, choices, next] of [
    [
      true,
      'status',
      [status('open', 'Open', false), status('closed', 'Closed', true)],
    ],
    [
      true,
      'assignee',
      [
        { id: '11', name: 'ada' },
        { id: '12', name: 'bo' },
      ],
    ],
    [true, 'label', ['bug', 'ui', 'docs', 'a/b'].map(label)],
    [
      false,
      'status',
      [
        status('2', 'Doing', false, move('12', 'Doing')),
        status('3', 'Done', true, move('13', 'Done', true)),
      ],
    ],
    [
      false,
      'priority',
      [
        { id: '1', name: 'P1' },
        { id: '2', name: 'P2' },
      ],
    ],
    [
      false,
      'assignee',
      [
        { id: 'ada', name: 'Ada' },
        { id: 'bo', name: 'Bo' },
      ],
      100,
    ],
    [false, 'label', ['bug', 'ui', 'docs', 'a/b'].map(label)],
  ]) {
    const fake = fakeProvider(gh);
    fake.requiredFields = { resolution: { required: true } };
    const [, , , current] = saves[gh ? 'github' : 'jira'][field];
    assert.deepEqual(await listOf(gh, fake, field), {
      ok: true,
      data: { current, choices, ...(next ? { next } : {}) },
    });
    assert.deepEqual(fake.writes, []);
  }
});
test('long lists are searched and come in parts', async () => {
  const github = fakeProvider(true);
  github.repositoryLabels = Array.from({ length: 1001 }, (_, i) => 'L' + i);
  const ids = ({ data }) => [
    data.choices.length,
    data.choices[0]?.id,
    data.next,
  ];
  assert.deepEqual(ids(await listOf(true, github, 'label')), [
    1000,
    'L0',
    1000,
  ]);
  assert.deepEqual(ids(await listOf(true, github, 'label', { start: 1000 })), [
    1,
    'L1000',
    undefined,
  ]);
  assert.deepEqual(
    ids(await listOf(true, github, 'label', { query: ' l100 ' })),
    [2, 'L100', undefined],
  );
  assert.deepEqual(
    ids(await listOf(true, github, 'assignee', { query: 'BO' })),
    [1, '12', undefined],
  );
  const jira = fakeProvider(false);
  jira.repositoryLabels = Array.from({ length: 7000 }, (_, i) => 'L' + i);
  const pages = () =>
    jira.urls.splice(0).filter((u) => u.includes('/label?')).length;
  assert.deepEqual(ids(await listOf(false, jira, 'label')), [1000, 'L0', 1000]);
  assert.equal(pages(), 1);
  assert.deepEqual(
    ids(await listOf(false, jira, 'label', { query: 'l2500' })),
    [1, 'L2500', 3000],
  );
  assert.equal(pages(), 3);
  assert.deepEqual(
    ids(await listOf(false, jira, 'label', { query: 'l6999' })),
    [0, undefined, 5000],
  );
  assert.equal(pages(), 5);
  assert.deepEqual(
    ids(await listOf(false, jira, 'label', { query: 'l6999', start: 5000 })),
    [1, 'L6999', undefined],
  );
});
test('lists that make no sense, are too long or fail are refused', async () => {
  for (const [gh, field, part, answer, error] of [
    [true, 'assignee', '/assignees', [{ login: 'ada' }], 'invalid'],
    [true, 'assignee', '/assignees', {}, 'invalid'],
    [true, 'label', '/labels', [{ name: 'a\n' }], 'invalid'],
    [true, 'label', '/labels', {}, 'invalid'],
    [false, 'status', '/transitions', {}, 'invalid'],
    [
      false,
      'status',
      '/transitions',
      { transitions: [{ id: '1', name: 'Go' }] },
      'invalid',
    ],
    [false, 'priority', '/editmeta', {}, 'invalid'],
    [false, 'priority', '/editmeta', { fields: {} }, 'unavailable'],
    [
      false,
      'priority',
      '/editmeta',
      {
        fields: {
          priority: {
            allowedValues: Array.from({ length: 1001 }, (_, id) => ({
              id,
              name: 'P',
            })),
          },
        },
      },
      'limited',
    ],
    [false, 'assignee', '/search', {}, 'invalid'],
    [false, 'label', '/label', { startAt: 0, isLast: true }, 'invalid'],
    [false, 'label', '/label', { startAt: 0, values: ['a'] }, 'invalid'],
    [
      false,
      'label',
      '/label',
      { startAt: 5, isLast: true, values: [] },
      'invalid',
    ],
    [
      false,
      'label',
      '/label',
      { startAt: 0, isLast: false, values: [] },
      'invalid',
    ],
    [
      false,
      'label',
      '/label',
      { startAt: 0, isLast: true, values: [7] },
      'invalid',
    ],
    [
      false,
      'label',
      '/label',
      { startAt: 0, isLast: true, values: Array(1001).fill('a') },
      'invalid',
    ],
  ]) {
    const fake = fakeProvider(gh);
    fake.before.list = (url) =>
      new URL(url).pathname.endsWith(part) ? response(answer) : undefined;
    assert.deepEqual(
      await listOf(gh, fake, field),
      { ok: false, error },
      field + JSON.stringify(answer).slice(0, 80),
    );
    for (const [status, reason] of [
      [401, 'expired'],
      [403, 'denied'],
      [500, 'offline'],
    ]) {
      fake.before.list = () => refusal(status);
      assert.deepEqual(await listOf(gh, fake, field), {
        ok: false,
        error: reason,
      });
    }
  }
  for (const [gh, field, more] of [
    [true, 'label', { query: 7 }],
    [true, 'label', { query: 'a\n' }],
    [true, 'label', { query: 'x'.repeat(256) }],
    [true, 'label', { start: -1 }],
    [true, 'label', { start: 0.5 }],
    [true, 'status', { query: 'open' }],
    [false, 'priority', { start: 100 }],
    [true, 'priority', {}],
    [true, 'label', { id: '0' }],
    [true, 'label', { key: 'other/repo#1' }],
  ]) {
    const fake = fakeProvider(gh);
    assert.deepEqual(await listOf(gh, fake, field, more), {
      ok: false,
      error: 'invalid',
    });
    assert.deepEqual(fake.urls, []);
  }
});
test('a field that Jira hides for this issue is unavailable', async () => {
  for (const [field, [change]] of Object.entries(saves.jira)) {
    const fake = fakeProvider(false);
    fake.hidden = [field === 'label' ? 'labels' : field];
    const unavailable = { ok: false, error: 'unavailable' };
    assert.deepEqual(await listOf(false, fake, field), unavailable);
    assert.deepEqual(
      await saveOf(false, fake, { field, ...change }),
      unavailable,
    );
    assert.deepEqual(fake.writes, []);
  }
});
test('a value that the provider does not offer is never sent', async () => {
  const label = { field: 'label', original: ['bug', 'ui'] };
  for (const [gh, change, error] of [
    [true, { ...label, value: ['bug', 'unheard-of'] }, 'unavailable'],
    [true, { ...label, value: ['bug', 'ui', 'Docs'] }, 'unavailable'],
    [false, { field: 'assignee', original: 'ada', value: 'cy' }, 'unavailable'],
    [
      false,
      { field: 'status', original: '1', value: '3', transition: '19' },
      'unavailable',
    ],
    [
      false,
      { field: 'status', original: '1', value: '3', transition: '12' },
      'unavailable',
    ],
    [
      false,
      { field: 'status', original: '1', value: '3', transition: '13' },
      'needs-fields',
    ],
  ]) {
    const fake = fakeProvider(gh);
    fake.requiredFields = { resolution: { required: true } };
    assert.deepEqual(await saveOf(gh, fake, change), { ok: false, error });
    assert.deepEqual(fake.writes, []);
    // The list can fail as well. Nothing was written then either.
    fake.before.list = () => response({}, 500);
    assert.deepEqual(await saveOf(gh, fake, change), {
      ok: false,
      error: 'offline',
    });
    assert.deepEqual(fake.writes, []);
  }
});
test('an issue can lose or get its first assignee and priority', async () => {
  for (const [gh, field, from, change, now] of [
    [true, 'assignee', ['11'], { original: '11', value: null }, []],
    [
      true,
      'assignee',
      [],
      { original: null, value: '11', login: 'ada' },
      [{ id: '11', name: 'ada' }],
    ],
    [false, 'assignee', ['ada'], { original: 'ada', value: null }, []],
    [
      false,
      'assignee',
      [],
      { original: null, value: 'ada' },
      [{ id: 'ada', name: 'Ada' }],
    ],
    [
      false,
      'priority',
      null,
      { original: null, value: '2' },
      { id: '2', name: 'P2' },
    ],
  ]) {
    const fake = fakeProvider(gh);
    fake.issue[field] = from;
    assert.deepEqual(await saveOf(gh, fake, { field, ...change }), {
      ok: true,
      data: { current: now },
    });
    assert.equal(fake.writes.length, 1);
  }
});
test('several GitHub assignees are reported and left alone', async () => {
  const both = [
    { id: '11', name: 'ada' },
    { id: '12', name: 'bo' },
  ];
  for (const change of [
    { original: '11', value: '12', login: 'bo' },
    { original: '11', value: null },
    { original: null, value: '11', login: 'ada' },
  ]) {
    const fake = fakeProvider(true);
    fake.issue.assignee = ['11', '12'];
    assert.deepEqual(
      await saveOf(true, fake, { field: 'assignee', ...change }),
      {
        ok: true,
        data: { current: both },
      },
    );
    assert.deepEqual(fake.writes, []);
    assert.deepEqual((await listOf(true, fake, 'assignee')).data.current, both);
  }
});
test('a GitHub login that now belongs to someone else is not taken for the person', async () => {
  const fake = fakeProvider(true);
  const change = {
    field: 'assignee',
    original: null,
    value: '99',
    login: 'bo',
  };
  fake.issue.assignee = [];
  assert.deepEqual(await saveOf(true, fake, change), {
    ok: true,
    data: { current: [{ id: '12', name: 'bo' }] },
  });
});
test('someone who is assigned to a GitHub issue in between stays', async () => {
  const change = {
    field: 'assignee',
    original: '11',
    value: '12',
    login: 'bo',
  };
  for (const [step, value] of [
    ['write1', '12'],
    ['write2', '12'],
    ['write1', null],
  ]) {
    const fake = fakeProvider(true);
    fake.before[step] = () => void fake.issue.assignee.push('13');
    const { data } = await saveOf(true, fake, { ...change, value });
    assert.deepEqual(
      data.current.map(({ id }) => id).sort(),
      ['12', '13'].slice(value ? 0 : 1),
    );
  }
});
test('a half-saved GitHub assignee shows who the issue has', async () => {
  const change = {
    field: 'assignee',
    original: '11',
    value: '12',
    login: 'bo',
  };
  const both = [
    { id: '11', name: 'ada' },
    { id: '12', name: 'bo' },
  ];
  for (const answer of [
    lost,
    () => refusal(),
    () => response({}, 404),
    () => response({}, 422),
    () => response({}, 500),
    // GitHub accepts it and leaves it out.
    () => response({}),
  ]) {
    const fake = fakeProvider(true);
    fake.before.write2 = answer;
    assert.deepEqual(await saveOf(true, fake, change), {
      ok: true,
      data: { current: both },
    });
    assert.deepEqual([fake.reads, fake.writes.length], [2, 2]);
  }
});
test('a GitHub assignee who can not be removed is denied', async () => {
  const fake = fakeProvider(true);
  fake.before.write1 = () => response(fake.read());
  const change = { field: 'assignee', original: '11', value: null };
  assert.deepEqual(await saveOf(true, fake, change), {
    ok: false,
    error: 'denied',
  });
});
test('a single GitHub change is unknown if only the answer to it has it', async () => {
  for (const change of [
    { field: 'assignee', original: null, value: '12', login: 'bo' },
    { field: 'assignee', original: '11', value: null },
    { field: 'label', original: ['ui'], value: ['ui', 'docs'] },
    { field: 'label', original: ['a/b', 'ui'], value: ['ui'] },
  ]) {
    const start = () => {
      const fake = fakeProvider(true);
      const { field, original } = change;
      fake.issue[field] = [original ?? []].flat();
      return fake;
    };
    const stale = start();
    const old = stale.read();
    stale.before.read2 = () => response(old);
    assert.deepEqual(await saveOf(true, stale, change), {
      ok: false,
      error: 'unknown',
    });
    const ignored = start();
    ignored.before.write1 = () =>
      ignored.answerTo(change.field === 'label' ? '/labels' : '/assignees');
    assert.deepEqual(await saveOf(true, ignored, change), {
      ok: false,
      error: 'denied',
    });
  }
});
test('a GitHub change that every answer has is not called half-saved', async () => {
  for (const [change, stale] of [
    [
      { field: 'assignee', original: '11', value: '12', login: 'bo' },
      ['11', '12'],
    ],
    [
      { field: 'label', original: ['bug', 'ui'], value: ['docs'] },
      ['ui', 'docs'],
    ],
  ]) {
    const fake = fakeProvider(true);
    fake.before.read2 = () => {
      fake.issue[change.field] = stale;
      return response(fake.read());
    };
    assert.deepEqual(await saveOf(true, fake, change), {
      ok: false,
      error: 'unknown',
    });
  }
});
test('a GitHub assignee stays when the new one is left out', async () => {
  const change = {
    field: 'assignee',
    original: '11',
    value: '12',
    login: 'bo',
  };
  for (const [answer, expected] of [
    [(fake) => fake.read(), { ok: false, error: 'denied' }],
    [() => ({}), { ok: true, data: { current: [{ id: '11', name: 'ada' }] } }],
  ]) {
    const fake = fakeProvider(true);
    fake.before.write1 = () => response(answer(fake));
    assert.deepEqual(await saveOf(true, fake, change), expected);
    assert.deepEqual(fake.writes, [
      ['POST', '/assignees', { assignees: ['bo'] }],
    ]);
  }
});
test('half-saved GitHub labels show what the issue has', async () => {
  const change = {
    field: 'label',
    original: ['bug', 'ui'],
    value: ['docs'],
  };
  const steps = [
    ['POST', '/labels', { labels: ['docs'] }],
    ['DELETE', '/labels/bug'],
    ['DELETE', '/labels/ui'],
  ];
  for (const answer of [
    lost,
    () => refusal(),
    () => response({}, 404),
    () => response({}, 422),
    () => response({}, 500),
  ])
    for (const [step, left] of [
      ['write2', ['bug', 'ui', 'docs']],
      ['write3', ['ui', 'docs']],
    ]) {
      const fake = fakeProvider(true);
      fake.before[step] = answer;
      assert.deepEqual(await saveOf(true, fake, change), {
        ok: true,
        data: { current: left },
      });
      assert.deepEqual(fake.writes, steps.slice(0, step === 'write2' ? 2 : 3));
      assert.equal(fake.reads, 2);
    }
  // A pause also stops the read that would tell.
  const fake = fakeProvider(true);
  fake.before.write2 = () => response({}, 429);
  assert.deepEqual(await saveOf(true, fake, change), {
    ok: false,
    error: 'unknown',
    pause: { wait: null },
  });
});
test('labels that other people change right then survive', async () => {
  for (const gh of [true, false]) {
    const fake = fakeProvider(gh);
    fake.before.write1 = (apply) => {
      fake.issue.label.push('theirs');
      apply();
      return response({});
    };
    const change = {
      field: 'label',
      original: ['bug', 'ui'],
      value: ['bug', 'docs'],
    };
    const { data } = await saveOf(gh, fake, change);
    assert.deepEqual(data.current.toSorted(), ['bug', 'docs', 'theirs']);
    // They don't hide that GitHub left a change out either.
    const ignored = fakeProvider(gh);
    ignored.before.write1 = () => {
      ignored.issue.label.push('theirs');
      return ignored.answerTo('/labels');
    };
    const added = { ...change, value: ['bug', 'ui', 'docs'] };
    assert.deepEqual(
      await saveOf(gh, ignored, added),
      gh
        ? { ok: false, error: 'denied' }
        : { ok: true, data: { current: ['bug', 'ui', 'theirs'] } },
    );
  }
  // Someone else took the same label away first.
  const change = { field: 'label', original: ['bug', 'ui'], value: ['bug'] };
  const fake = fakeProvider(true);
  fake.before.write1 = (apply) => {
    apply();
    return response({}, 404);
  };
  assert.deepEqual((await saveOf(true, fake, change)).data.current, ['bug']);
  const hidden = fakeProvider(true);
  hidden.before.write1 = () => response({}, 404);
  assert.deepEqual(await saveOf(true, hidden, change), {
    ok: false,
    error: 'denied',
  });
});
test('labels are not saved halfway because of the request limit', async () => {
  const fake = fakeProvider(true);
  const original = Array.from({ length: 100 }, (_, i) => 'l' + i);
  fake.issue.label = [...original];
  fake.repositoryLabels = Array.from({ length: 2500 }, (_, i) => 'l' + i);
  const change = { field: 'label', original, value: ['l200'] };
  assert.deepEqual(await saveOf(true, fake, change), {
    ok: false,
    error: 'limited',
  });
  assert.deepEqual(fake.writes, []);
  fake.repositoryLabels.length = 2300;
  assert.deepEqual((await saveOf(true, fake, change)).data.current, ['l200']);
  assert.equal(fake.writes.length, 101);
});
test('a scoped Jira token saves through its own address', async () => {
  const cloudId = '01234567-89ab-cdef-0123-456789abcdef';
  const fake = fakeProvider(false);
  const urls = [];
  const [change] = saves.jira.priority;
  const result = await handle(
    {
      ...{ action: 'save', account: { ...jiraAccount, scoped: true } },
      ...{ key: 'A-1', id: '42', field: 'priority', checkOnly: false },
      ...change,
    },
    async (url, init) => {
      if (url.endsWith('/_edge/tenant_info')) return response({ cloudId });
      urls.push(url);
      return fake.transport(
        url.replace('api.atlassian.com/ex/jira/' + cloudId, jiraAccount.site),
        init,
      );
    },
  );
  assert.equal(result.ok, true);
  assert.equal(urls.length, 3);
  assert.ok(
    urls.every((url) =>
      url.startsWith(
        `https://api.atlassian.com/ex/jira/${cloudId}/rest/api/3/issue/A-1`,
      ),
    ),
  );
});

test('reads an Electron workspace of any size only when started for that', () => {
  const empty = {
    tabs: [],
    activeTabId: null,
    shortcuts: {},
    theme: 'system',
    sidebarCollapsed: false,
  };
  const contents = JSON.stringify(empty) + ' '.repeat(2_000_000);
  // The packaging check runs this file beside a link to the bundled reader.
  const reader = realpathSync(new URL('account-reader.mjs', import.meta.url));
  const ask = (...mode) => {
    const lines = [JSON.stringify({ contents }), 'junk', ''];
    const { stdout } = spawnSync(process.execPath, [reader, ...mode], {
      input: lines.join('\n'),
      encoding: 'utf8',
    });
    return stdout.trim().split('\n').map(JSON.parse);
  };
  const [read, junk] = ask('workspace');
  assert.equal(read.ok, true);
  assert.deepEqual(read.data.tabs, []);
  assert.deepEqual(junk, { ok: false, error: 'invalid' });
  assert.deepEqual(ask()[0], { ok: false, error: 'limited' });
});

const paragraph = (...content) => ({ type: 'paragraph', content });
const doc = (...content) => ({ type: 'doc', version: 1, content });
const words = (text, more) => ({ type: 'text', text, ...more });
const lineBreak = { type: 'hardBreak' };
const START = Date.parse('2026-12-23T10:00:00Z');
const MINUTE = 60_000;

/** A made-up provider with one issue, its description and its comments. */
function fakeThread(gh) {
  const url = gh
    ? 'https://api.github.com/repos/owner/repo/issues/1'
    : 'https://example.atlassian.net/rest/api/3/issue/A-1';
  const me = gh ? '7' : 'me:1';
  const fake = {
    me,
    now: START,
    description: null,
    comments: [],
    operations: ['set'],
    writes: [],
    requests: [],
    /** Runs before a request is answered: 'issue1', 'list2', 'write1' and so on. */
    before: {},
  };
  const counts = {};
  const time = (at) =>
    new Date(at).toISOString().replace('Z', gh ? 'Z' : '+0000');
  /** Adds a comment at the provider's time, or `at`. */
  fake.add = (text, { who = me, at = fake.now, updated = at, body } = {}) => {
    const id = String(1000 + fake.comments.length);
    fake.comments.push({ id, text, who, at, updated, body });
    return id;
  };
  fake.addMany = (count, at) => {
    for (let i = 0; i < count; i++)
      fake.add('Other ' + i, { who: gh ? '8' : 'other', at });
  };
  const comment = ({ id, text, who, at, updated, body }) =>
    gh
      ? {
          id: Number(id),
          user: who && { id: Number(who) },
          created_at: time(at),
          updated_at: time(updated),
          body: text,
        }
      : {
          id,
          author: { accountId: who },
          created: time(at),
          updated: time(updated),
          body: body ?? doc(paragraph(words(text))),
        };
  fake.issue = () =>
    gh
      ? {
          id: 42,
          html_url: 'https://github.com/owner/repo/issues/1',
          body: fake.description,
          comments: fake.comments.length,
        }
      : {
          id: '42',
          key: 'A-1',
          fields: { summary: 'S', description: fake.description },
        };
  const answer = (data, status) =>
    response(data, status, { date: new Date(fake.now).toUTCString() });
  fake.answer = answer;
  const list = (params) => {
    if (gh) {
      const [size, page] = ['per_page', 'page'].map((n) => +params.get(n));
      return fake.comments.slice((page - 1) * size, page * size).map(comment);
    }
    assert.equal(params.get('orderBy'), '-created');
    const startAt = +params.get('startAt');
    const newest = [...fake.comments].sort((a, b) => b.at - a.at);
    return {
      startAt,
      total: newest.length,
      comments: newest.slice(startAt, startAt + 100).map(comment),
    };
  };
  fake.transport = async (address, init) => {
    assert.equal(init.redirect, 'error');
    const { origin, pathname, searchParams } = new URL(address);
    assert.ok((origin + pathname).startsWith(url), address);
    const path = (origin + pathname).slice(url.length);
    const kind = init.method
      ? 'write'
      : ({ '': 'issue', '/editmeta': 'meta' }[path] ?? 'list');
    counts[kind] = (counts[kind] ?? 0) + 1;
    fake.requests.push(kind);
    const step = fake.before[kind + counts[kind]];
    if (kind === 'write') {
      const body = JSON.parse(init.body);
      fake.writes.push([init.method, path, body]);
      const apply = () => {
        if (path) {
          fake.now += 1000;
          fake.add(body.body, { body: gh ? undefined : body.body });
          return answer(comment(fake.comments.at(-1)), 201);
        }
        fake.description = gh ? body.body : body.fields.description;
        return gh ? answer(fake.issue()) : new Response(null, { status: 204 });
      };
      return step ? step(apply) : apply();
    }
    const replaced = step?.();
    if (replaced) return replaced;
    if (kind === 'issue') return answer(fake.issue());
    if (kind === 'meta')
      return answer({
        fields: { description: { operations: fake.operations } },
      });
    assert.equal(path, gh ? '/comments' : '/comment');
    return answer(list(searchParams));
  };
  fake.ask = (action, more) =>
    handle(
      {
        action,
        account: gh ? account : jiraAccount,
        key: gh ? 'owner/repo#1' : 'A-1',
        id: '42',
        ...more,
      },
      fake.transport,
    );
  fake.mark = async () => {
    const { ok, data } = await fake.ask('comment-mark', { author: me });
    assert.equal(ok, true);
    return data;
  };
  fake.comment = (mark, value = 'Hello') =>
    fake.ask('comment', { author: me, value, mark });
  fake.check = (mark, value = 'Hello') =>
    fake.ask('comment-check', { author: me, value, mark });
  return fake;
}
const added = (id) => ({ ok: true, data: { added: id } });
const failed = (error) => ({ ok: false, error });

for (const provider of ['github', 'jira']) {
  const gh = provider === 'github';
  const check = (name, run) => test(`${provider} ${name}`, run);
  const longest = 'x'.repeat(gh ? 65536 : 32767);
  const stored = (text) =>
    gh
      ? text
      : text && doc(...text.split('\n\n').map((p) => paragraph(words(p))));

  check('comment is sent once and named by its ID', async () => {
    for (const value of ['Hello', longest, 'One\nline\n\nand\n\n\nmore  ']) {
      const fake = fakeThread(gh);
      const mark = await fake.mark();
      assert.deepEqual(mark, { time: START, seen: [] });
      assert.deepEqual(await fake.comment(mark, value), added('1000'));
      const [[method, path, { body }], ...others] = fake.writes;
      assert.deepEqual([method, others], ['POST', []]);
      assert.equal(path, gh ? '/comments' : '/comment');
      if (gh) assert.equal(body, value);
      assert.equal(fake.comments.length, 1);
      fake.now += MINUTE;
      assert.deepEqual(await fake.check(mark, value), added('1000'));
      assert.equal(fake.writes.length, 1);
    }
  });
  check('comment whose answer is lost is looked for', async () => {
    for (const answer of [
      lost,
      () => response({}, 500),
      () => response({}, 502),
      () => new Response('{"id":', { status: 201 }),
      () => response({}, 201),
      () => response({ id: 'x' }, 201),
    ]) {
      const arrived = fakeThread(gh);
      const mark = await arrived.mark();
      arrived.before.write1 = (apply) => (apply(), answer());
      assert.deepEqual(await arrived.comment(mark), added('1000'));

      const missing = fakeThread(gh);
      missing.before.write1 = answer;
      const before = await missing.mark();
      const result = await missing.comment(before);
      assert.deepEqual(result, failed('unknown'));
      missing.now += 2 * MINUTE;
      assert.deepEqual(await missing.check(before), added(null));
      assert.deepEqual(
        [arrived.writes.length, missing.writes.length, missing.comments],
        [1, 1, []],
      );
    }
  });
  check('comment is unknown if the look for it fails', async () => {
    const pause = () => response({}, 429, { 'retry-after': '9' });
    for (const [step, answer] of [
      ['issue2', lost],
      ['issue2', () => response({}, 401)],
      ['list1', lost],
      ['list1', () => refusal()],
      ['list1', () => response(null)],
      ['list1', pause],
    ]) {
      const fake = fakeThread(gh);
      const mark = { time: START, seen: [] };
      fake.before.write1 = (apply) => (apply(), lost());
      fake.before[step] = answer;
      const { ok, error } = await fake.comment(mark);
      assert.deepEqual([ok, error, fake.writes.length], [false, 'unknown', 1]);
    }
  });
  check('comment that is refused was not added', async () => {
    for (const [status, error] of [
      [400, 'refused'],
      [401, 'expired'],
      [403, 'denied'],
      [404, 'denied'],
      [410, 'denied'],
      [422, 'refused'],
      [429, 'limited'],
    ]) {
      const fake = fakeThread(gh);
      fake.before.write1 = () => refusal(status);
      const result = await fake.comment({ time: START, seen: [] });
      assert.deepEqual([result.ok, result.error], [false, error]);
      assert.deepEqual(fake.requests, ['issue', 'write']);
    }
  });
  check('comment is not sent if the issue can not be read', async () => {
    for (const [answer, error] of [
      [lost, 'offline'],
      [() => response({}, 401), 'expired'],
      [() => response({ id: 99 }), 'denied'],
      [() => response({ id: '42', key: 'B-1' }), 'denied'],
    ]) {
      const fake = fakeThread(gh);
      fake.before.issue1 = answer;
      const mark = { time: START, seen: [] };
      assert.deepEqual(await fake.comment(mark), failed(error));
      assert.deepEqual(fake.writes, []);
    }
  });
  check('check tells the sent comment from others like it', async () => {
    const fake = fakeThread(gh);
    // An hour ago, right before the send, and from someone else.
    fake.add('Hello', { at: START - 60 * MINUTE, updated: START + 1000 });
    fake.add('Hello', { at: START - MINUTE });
    const mark = await fake.mark();
    assert.deepEqual(mark, { time: START, seen: ['1001'] });
    fake.now += 2 * MINUTE;
    fake.add('Hello', { who: gh ? '8' : 'other' });
    assert.deepEqual(await fake.check(mark), added(null));
    fake.add('Something else');
    fake.add('Hello');
    assert.deepEqual(await fake.check(mark), added('1004'));
    assert.deepEqual(fake.writes, []);
  });
  check('check goes by the clock of the provider', async () => {
    // Both are years away from this computer's time.
    for (const now of [Date.parse('2019-01-01'), Date.parse('2041-01-01')]) {
      const fake = fakeThread(gh);
      fake.now = now;
      const mark = await fake.mark();
      assert.equal(mark.time, now);
      // The clock that dates comments is behind the one that dates answers.
      fake.add('Hello', { at: now - 4 * MINUTE });
      assert.deepEqual(await fake.check(mark), added('1000'));
    }
  });
  check('check waits until a late comment would be there', async () => {
    const fake = fakeThread(gh);
    const mark = await fake.mark();
    for (const [passed, result] of [
      [-MINUTE, failed('unknown')],
      [0, failed('unknown')],
      [MINUTE, failed('unknown')],
      [2 * MINUTE - 1000, failed('unknown')],
      [2 * MINUTE, added(null)],
    ]) {
      fake.now = START + passed;
      assert.deepEqual(await fake.check(mark), result);
    }
    fake.before.list7 = () =>
      response(gh ? [] : { startAt: 0, total: 0, comments: [] });
    assert.deepEqual(await fake.check(mark), failed('invalid'));
  });
  check(
    'check is unsure about another comment of the same account',
    async () => {
      const fake = fakeThread(gh);
      fake.add('Seen');
      const mark = await fake.mark();
      fake.now += 60 * MINUTE;
      const who = gh ? '8' : 'other';
      fake.add('Hallo', { who, at: START, updated: fake.now });
      assert.deepEqual(await fake.check(mark), added(null));
      for (const updated of [START, fake.now]) {
        const id = fake.add('Hallo', { at: START, updated });
        assert.deepEqual(await fake.check(mark), failed('another'));
        fake.comments = fake.comments.filter((comment) => comment.id !== id);
      }
      fake.before.write1 = (apply) => (apply(), lost());
      fake.now = START;
      const altered = await fake.mark();
      fake.before.issue7 = () => {
        fake.comments.at(-1).text = 'Hallo';
        fake.comments.at(-1).body = undefined;
      };
      assert.deepEqual(await fake.comment(altered), failed('unknown'));
      assert.equal(fake.writes.length, 1);
      assert.deepEqual(await fake.check(altered), failed('another'));
    },
  );
  check('a mark that takes long does not shorten the wait', async () => {
    const fake = fakeThread(gh);
    fake.addMany(150, START);
    fake.before.list2 = () => void (fake.now += 50_000);
    const mark = await fake.mark();
    assert.equal(mark.time, START + 50_000);
    fake.before.list4 = () => void (fake.now += 50_000);
    fake.now = mark.time + 2 * MINUTE - 1000;
    assert.deepEqual(await fake.check(mark), failed('unknown'));
  });
  check('check reads every page since the send', async () => {
    for (const [older, newer, pages] of [
      [0, 99, 3],
      [150, 0, 2],
      [250, 250, 6],
      [1000, 100, 3],
    ]) {
      const fake = fakeThread(gh);
      fake.addMany(older, START - 60 * MINUTE);
      const mark = await fake.mark();
      const reads = fake.requests.length;
      fake.now += 2 * MINUTE;
      const id = fake.add('Hello');
      fake.addMany(newer, fake.now);
      assert.deepEqual(await fake.check(mark), added(id));
      const { length } = fake.requests.slice(reads);
      assert.ok(length <= pages + 1, `${older} ${newer}: ${length}`);
      fake.comments.find((c) => c.id === id).text = 'Bye';
      assert.deepEqual(await fake.check(mark), failed('another'));
    }
  });
  check('check is not certain about comments it did not read', async () => {
    const fake = fakeThread(gh);
    const mark = await fake.mark();
    fake.now += 2 * MINUTE;
    fake.addMany(1100, fake.now);
    assert.deepEqual(await fake.check(mark), failed('limited'));
    for (const answer of [
      lost,
      () => response({}, 500),
      () => fake.answer({}),
      () => fake.answer([{ id: 1 }]),
      () => fake.answer({ startAt: 0, total: 300, comments: [] }),
    ]) {
      const partial = fakeThread(gh);
      partial.addMany(250, START + MINUTE);
      partial.now += 2 * MINUTE;
      partial.before.list2 = answer;
      const result = await partial.check(mark);
      assert.equal(result.ok, false);
    }
  });
  check('check survives comments that go away in between', async () => {
    const fake = fakeThread(gh);
    fake.addMany(100, START - 60 * MINUTE);
    const mark = await fake.mark();
    fake.now += 2 * MINUTE;
    // It is the first or last one of its page, and a comment before it goes away.
    if (gh) fake.addMany(100, fake.now);
    const id = fake.add('Hello');
    fake.addMany(100, fake.now + 1000);
    const lists = fake.requests.filter((kind) => kind === 'list').length;
    fake.before['list' + (lists + 2)] = () => {
      fake.comments.splice(gh ? 0 : 150, 1);
    };
    const result = gh ? added(id) : failed('invalid');
    assert.deepEqual(await fake.check(mark), result);
  });
  check('comment is looked for if the answer is too long to read', async () => {
    const fake = fakeThread(gh);
    fake.before.write1 = (apply) => {
      apply();
      return response('x'.repeat(8 * 1024 * 1024 + 1));
    };
    const mark = { time: START, seen: [] };
    assert.deepEqual(await fake.comment(mark), added('1000'));
  });
  check('text requests that make no sense are refused', async () => {
    const mark = { time: START, seen: ['1'] };
    const comment = { author: gh ? '7' : 'me', value: 'Hello', mark };
    const save = { original: 'Old', value: 'New', checkOnly: false };
    for (const [action, good, wrong] of [
      ['description', {}, []],
      ['comment-mark', { author: comment.author }, [{ author: '' }]],
      [
        'save-description',
        save,
        [
          { original: null },
          { original: 'a\0' },
          { value: 7 },
          { value: 'a\0' },
          { value: longest + 'x' },
          { checkOnly: 'false' },
        ],
      ],
      ...['comment', 'comment-check'].map((action) => [
        action,
        comment,
        [
          { author: undefined },
          { author: gh ? 'ada' : 'a b' },
          { value: ' \n ' },
          { value: 'a\0' },
          { value: longest + 'x' },
          { mark: undefined },
          { mark: { time: '1', seen: [] } },
          { mark: { time: -1, seen: [] } },
          { mark: { time: 1 } },
          { mark: { time: 1, seen: [1] } },
          { mark: { time: 1, seen: ['../1'] } },
          { mark: { time: 1, seen: Array(1001).fill('1') } },
        ],
      ]),
    ])
      for (const more of [
        ...wrong,
        { id: 42 },
        { id: '../1' },
        { key: gh ? 'other/repo#1' : 'A-1/../B-1' },
        { key: gh ? 'owner/other#1' : 'https://other.atlassian.net/A-1' },
      ]) {
        const fake = fakeThread(gh);
        assert.deepEqual(
          await fake.ask(action, { ...good, ...more }),
          failed('invalid'),
          action + JSON.stringify(more).slice(0, 80),
        );
        assert.deepEqual(fake.requests, []);
      }
  });

  const edit = (fake, more) =>
    fake.ask('save-description', {
      ...{ original: 'Old', value: 'New', checkOnly: false },
      ...more,
    });
  const has = (text) => ({ ok: true, data: { text } });
  check('description comes back as it was typed', async () => {
    for (const text of [
      '',
      'One',
      'One\nTwo',
      'One\n\nTwo',
      'One\n\n\nTwo',
      'One\n\n\n\n\nTwo\n',
      '\n\n One  \n\tTwo 🙂',
      longest,
    ]) {
      const fake = fakeThread(gh);
      fake.description = stored('Old');
      assert.deepEqual(await fake.ask('description'), has('Old'));
      assert.deepEqual(await edit(fake, { value: text }), has(text));
      assert.deepEqual(await fake.ask('description'), has(text));
      assert.equal(fake.writes.length, 1);
      assert.equal(fake.writes[0][0], gh ? 'PATCH' : 'PUT');
      const change = { original: text, value: 'Then' };
      assert.deepEqual(await edit(fake, change), has('Then'));
    }
  });
  check('description is compared before it is saved', async () => {
    for (const [now, more] of [
      ['Theirs', {}],
      ['New', {}],
      ['Old', { checkOnly: true }],
      ['New', { checkOnly: true }],
    ]) {
      const fake = fakeThread(gh);
      fake.description = stored(now);
      assert.deepEqual(await edit(fake, more), has(now));
      assert.deepEqual(fake.requests, ['issue']);
    }
  });
  check('description is read again after a lost answer', async () => {
    for (const arrives of [true, false]) {
      const fake = fakeThread(gh);
      fake.description = stored('Old');
      fake.before.write1 = (apply) => {
        if (arrives) apply();
        lost();
      };
      assert.deepEqual(await edit(fake), has(arrives ? 'New' : 'Old'));
      assert.equal(fake.writes.length, 1);
    }
    for (const answer of [lost, () => refusal(), () => response({})]) {
      const fake = fakeThread(gh);
      fake.description = stored('Old');
      fake.before.issue2 = answer;
      assert.deepEqual(await edit(fake), failed('unknown'));
      assert.equal(fake.writes.length, 1);
    }
  });
  check('description that is refused was not saved', async () => {
    for (const [status, error] of [
      [401, 'expired'],
      [403, 'denied'],
      [400, 'refused'],
      [422, 'refused'],
      [429, 'limited'],
    ]) {
      const fake = fakeThread(gh);
      fake.description = stored('Old');
      fake.before.write1 = () => refusal(status);
      const result = await edit(fake);
      assert.deepEqual([result.ok, result.error], [false, error]);
      assert.deepEqual(fake.requests, ['issue', 'write']);
    }
  });
  check('description shows what someone else saved right after', async () => {
    const fake = fakeThread(gh);
    fake.description = stored('Old');
    fake.before.issue2 = () => {
      fake.description = stored('Theirs');
    };
    assert.deepEqual(await edit(fake), has('Theirs'));
    assert.equal(fake.writes.length, 1);
  });
}

test('GitHub text with other line ends is still the same text', async () => {
  const fake = fakeThread(true);
  fake.description = 'One\r\n\r\nTwo\r\n';
  const asked = { checkOnly: false, original: fake.description };
  const same = await fake.ask('save-description', {
    ...asked,
    value: 'One\n\nTwo',
  });
  assert.deepEqual(same, { ok: true, data: { text: 'One\r\n\r\nTwo\r\n' } });
  assert.deepEqual(fake.writes, []);
  const next = { ...asked, original: 'One\n\nTwo', value: 'Three' };
  const { data } = await fake.ask('save-description', next);
  assert.deepEqual(data, { text: 'Three' });
});

test('a GitHub description that only the answer has is unknown', async () => {
  for (const [body, error] of [
    ['New', 'unknown'],
    ['Old', 'denied'],
  ]) {
    const fake = fakeThread(true);
    fake.description = 'Old';
    fake.before.write1 = () => fake.answer({ ...fake.issue(), body });
    const asked = { original: 'Old', value: 'New', checkOnly: false };
    const result = await fake.ask('save-description', asked);
    assert.deepEqual(result, failed(error));
  }
});

test('GitHub comments that the issue does not count yet are read', async () => {
  const fake = fakeThread(true);
  fake.addMany(100, START - 60 * MINUTE);
  const mark = await fake.mark();
  fake.now += 2 * MINUTE;
  fake.before.issue2 = () => fake.answer({ ...fake.issue(), comments: 100 });
  const id = fake.add('Hello');
  assert.deepEqual(await fake.check(mark), added(id));
});

test('a GitHub limit counts characters and the Jira one its own units', async () => {
  for (const [gh, count, ok] of [
    [true, 65536, true],
    [true, 65537, false],
    [false, 16383, true],
    [false, 16384, false],
  ]) {
    const fake = fakeThread(gh);
    const result = await fake.comment(await fake.mark(), '🙂'.repeat(count));
    assert.equal(result.ok, ok);
  }
});

test('only a Jira description that loses nothing can be edited', async () => {
  const media = { type: 'media', attrs: { id: '1', type: 'file' } };
  const cell = { type: 'tableCell', content: [paragraph(words('a'))] };
  const formatted = [
    doc(paragraph(words('a', { marks: [{ type: 'strong' }] }))),
    doc(paragraph(words('a', { marks: [{ type: 'link', attrs: {} }] }))),
    doc(paragraph({ type: 'mention', attrs: { id: 'x', text: '@Ada' } })),
    doc(paragraph({ type: 'emoji', attrs: { shortName: ':a:' } })),
    doc(paragraph({ type: 'inlineCard', attrs: { url: 'https://a.test' } })),
    doc({ type: 'mediaSingle', content: [media] }),
    doc({ type: 'table', content: [{ type: 'tableRow', content: [cell] }] }),
    doc({ type: 'heading', attrs: { level: 1 }, content: [words('a')] }),
    doc({ type: 'codeBlock', content: [words('a')] }),
    doc({ type: 'rule' }),
    doc({ type: 'somethingNew' }),
    doc(paragraph({ type: 'somethingNew' })),
    doc(paragraph(paragraph(words('a')))),
    doc(words('a')),
    doc({ ...paragraph(words('a')), attrs: { localId: 'x', other: 'y' } }),
    doc({ ...paragraph(words('a')), attrs: { other: 'y' } }),
    doc({ type: 'rule', attrs: { localId: 'x' } }),
    { ...doc(paragraph(words('a'))), attrs: { localId: 'x' } },
    doc({ ...paragraph(words('a')), marks: [{ type: 'alignment' }] }),
    { ...doc(paragraph(words('a'))), version: 2 },
    paragraph(words('a')),
    paragraph(),
    lineBreak,
    'a',
    // These would come back as other paragraphs or line breaks.
    doc(paragraph(words('a'), lineBreak, lineBreak, words('b'))),
    doc(paragraph(words('a'), lineBreak), paragraph(words('b'))),
    doc(paragraph(words('a\nb'))),
  ];
  for (const description of formatted) {
    const fake = fakeThread(false);
    fake.description = description;
    const none = { ok: true, data: { text: null } };
    assert.deepEqual(
      await fake.ask('description'),
      none,
      JSON.stringify(description),
    );
    const asked = { original: 'a', value: 'New', checkOnly: false };
    assert.deepEqual(await fake.ask('save-description', asked), none);
    assert.deepEqual(fake.writes, []);
  }
  for (const [description, text] of [
    [null, ''],
    [doc(), ''],
    [doc(paragraph()), ''],
    [doc({ type: 'paragraph' }, paragraph(words('a'))), '\n\na'],
    [doc(paragraph(words('a'), words('b'), lineBreak, words('c'))), 'ab\nc'],
    [doc(paragraph(words('a')), paragraph(lineBreak, words('b'))), 'a\n\n\nb'],
  ]) {
    const fake = fakeThread(false);
    fake.description = description;
    const { data } = await fake.ask('description');
    assert.deepEqual(data, { text }, JSON.stringify(description));
  }
});

test('the IDs that Jira gives to text by itself are left out when it is saved', async () => {
  const attrs = { localId: 'x' };
  const fake = fakeThread(false);
  fake.description = doc(
    { ...paragraph(words('a', { attrs }), { ...lineBreak, attrs }), attrs },
    paragraph(words('b')),
  );
  fake.description.content[0].content.push(words('c'));
  const { data } = await fake.ask('description');
  assert.deepEqual(data, { text: 'a\nc\n\nb' });
  const asked = { original: 'a\nc\n\nb', value: 'a\nd', checkOnly: false };
  const saved = await fake.ask('save-description', asked);
  assert.deepEqual(saved.data, { text: 'a\nd' });
  const text = doc(paragraph(words('a'), lineBreak, words('d')));
  assert.deepEqual(fake.writes, [
    ['PUT', '', { fields: { description: text } }],
  ]);
});

test('Jira text keeps its lines and paragraphs, and none clears it', async () => {
  const fake = fakeThread(false);
  const asked = { original: '', checkOnly: false };
  await fake.ask('save-description', { ...asked, value: 'a\nb\n\nc' });
  await fake.ask('save-description', {
    ...asked,
    original: 'a\nb\n\nc',
    value: ' \n',
  });
  await fake.comment(await fake.mark(), 'a\nb\n\nc');
  const text = doc(
    paragraph(words('a'), lineBreak, words('b')),
    paragraph(words('c')),
  );
  assert.deepEqual(fake.writes, [
    ['PUT', '', { fields: { description: text } }],
    ['PUT', '', { fields: { description: null } }],
    ['POST', '/comment', { body: text }],
  ]);
});

test('a Jira description that can not be changed is unavailable', async () => {
  const hidden = fakeThread(false);
  hidden.description = undefined;
  const fixed = fakeThread(false);
  fixed.operations = [];
  const asked = { original: '', value: 'New', checkOnly: false };
  for (const result of [
    await hidden.ask('description'),
    await hidden.ask('save-description', asked),
    await fixed.ask('description'),
  ])
    assert.deepEqual(result, failed('unavailable'));
  assert.deepEqual(hidden.writes, []);
});

test('a Jira comment is found with the look that Jira gave it', async () => {
  const fake = fakeThread(false);
  const mark = await fake.mark();
  const href = 'https://a.test/x';
  const link = words(href, { marks: [{ type: 'link', attrs: { href } }] });
  fake.add('', { body: doc(paragraph(words('See '), link), paragraph()) });
  assert.deepEqual(await fake.check(mark, 'See ' + href), added('1000'));
});

test('Jira comments out of order or miscounted are not trusted', async () => {
  const mark = { time: START, seen: [] };
  const page = (change) => (fake) => {
    fake.before.list1 = () => {
      const comment = (at) => ({
        id: '1',
        author: { accountId: 'x' },
        created: new Date(at).toISOString(),
        updated: new Date(at).toISOString(),
        body: doc(),
      });
      return fake.answer({
        ...{ startAt: 0, total: 2 },
        comments: [comment(START + 9), comment(START + 8)],
        ...change(comment),
      });
    };
  };
  for (const [change, result] of [
    [() => ({}), added(null)],
    [(c) => ({ comments: [c(START), c(START + 9)] }), failed('invalid')],
    [() => ({ startAt: 1 }), failed('invalid')],
    [() => ({ total: 1 }), failed('invalid')],
    [() => ({ total: undefined }), failed('invalid')],
  ]) {
    const fake = fakeThread(false);
    fake.now += 2 * MINUTE;
    page(change)(fake);
    assert.deepEqual(await fake.check(mark), result);
  }
});

const list = (n, what = 'sub_issues', page = 1) =>
  `/repos/owner/repo/issues/${n}/${what}?per_page=100&page=${page}`;
const several = (paths, transport, ...rest) =>
  handle({ action: 'github', account, paths }, transport, ...rest);
const numberOf = (url) => Number(/issues\/(\d+)/.exec(url)[1]);

test('several GitHub lists are read six at a time and answered in the order asked', async () => {
  let open = 0;
  let most = 0;
  const paths = Array.from({ length: 40 }, (_, i) => list(i + 1));
  const result = await several(paths, async (url) => {
    most = Math.max(most, ++open);
    await sleep((numberOf(url) * 7) % 11);
    open--;
    return response([numberOf(url)]);
  });
  assert.deepEqual(result, {
    ok: true,
    data: paths.map((_, i) => ({ data: [i + 1] })),
  });
  assert.equal(most, 6);
});

test('a GitHub list that is refused for good leaves the others alone', async () => {
  for (const status of [403, 404, 410]) {
    let refused = 0;
    const result = await several([list(1), list(2), list(3)], async (url) => {
      if (numberOf(url) !== 2) return response([]);
      refused++;
      return response({ message: 'secret' }, status);
    });
    assert.deepEqual(result, {
      ok: true,
      data: [{ data: [] }, { error: 'denied' }, { data: [] }],
    });
    assert.equal(refused, 1);
  }
  const long = await several([list(1), list(2)], async (url) =>
    numberOf(url) === 2
      ? new Response(JSON.stringify(['x'.repeat(8 * 1024 * 1024)]))
      : response([]),
  );
  assert.deepEqual(long.data, [{ data: [] }, { error: 'denied' }]);
});

test('GitHub trouble that may pass is tried once more and then fails every list', async () => {
  const flaky = (failures, what) => {
    let sent = 0;
    return async (url) => {
      if (!url.includes(what) || ++sent > failures) return response([]);
      if (sent % 2) return response({}, 503);
      throw Error('secret');
    };
  };
  const paths = [list(1), list(2, 'dependencies/blocked_by')];
  const good = [{ data: [] }, { data: [] }];
  assert.deepEqual(await several(paths, flaky(1, 'sub_issues')), {
    ok: true,
    data: good,
  });
  assert.deepEqual(await several(paths, flaky(2, 'sub_issues')), {
    ok: false,
    error: 'offline',
  });
  assert.deepEqual(await several(paths, flaky(2, 'dependencies')), {
    ok: true,
    data: [good[0], { error: 'offline' }],
  });
  assert.deepEqual(await several(paths, async () => response({}, 401)), {
    ok: false,
    error: 'expired',
  });
});

test('a GitHub 403 that says nothing usable may pass', async () => {
  const cut = () =>
    new ReadableStream({
      pull: (controller) => controller.error(Error('secret')),
    });
  for (const body of [() => '', () => '<html>', () => '{}', cut]) {
    for (const failures of [1, 2]) {
      let sent = 0;
      const result = await several([list(1), list(2)], async (url) =>
        numberOf(url) === 2 && ++sent <= failures
          ? new Response(body(), { status: 403 })
          : response([]),
      );
      const whole = { ok: true, data: [{ data: [] }, { data: [] }] };
      assert.deepEqual(
        result,
        failures === 1 ? whole : { ok: false, error: 'offline' },
      );
    }
  }
});

test('a rate limit stops the other GitHub lists that are being read', async () => {
  const sent = [];
  const ended = [];
  const begun = Date.now();
  const result = await several(
    Array.from({ length: 30 }, (_, i) => list(i + 1)),
    async (url, { signal }) => {
      const n = numberOf(url);
      sent.push(n);
      if (n === 3) return response({}, 429, { 'retry-after': '90' });
      // An answer that is on its way already doesn't end the pause.
      if (n === 2) return sleep(50).then(() => response([]));
      await sleep(5000, undefined, { signal }).catch((error) => {
        ended.push(n);
        throw error;
      });
      return response([]);
    },
  );
  assert.deepEqual(result, {
    ok: false,
    error: 'limited',
    pause: { wait: 90_000 },
  });
  assert.deepEqual(sent, [1, 2, 3, 4, 5, 6]);
  assert.deepEqual(ended.sort(), [1, 4, 5, 6]);
  assert.ok(Date.now() - begun < 2000);
});

test('GitHub lists are read again by their tags', async () => {
  const memory = new Memory();
  const tags = [];
  const read = () =>
    several(
      [list(1), list(2)],
      async (url, init) => {
        const tag = `"${numberOf(url)}"`;
        tags.push(init.headers['If-None-Match']);
        return tags.at(-1) === tag
          ? new Response(null, { status: 304 })
          : response([numberOf(url)], 200, { etag: tag });
      },
      memory,
    );
  assert.deepEqual(await read(), await read());
  assert.deepEqual(tags, [undefined, undefined, '"1"', '"2"']);
});

test('one address outside the selected repositories keeps all of them unread', async () => {
  for (const paths of [
    [list(1), '/repos/owner/other/issues/1'],
    [list(1), list(1, 'comments', 11)],
    [list(1), null],
    Array(101).fill(list(1)),
    'x',
  ]) {
    let sent = 0;
    const result = await several(paths, async () => response([++sent]));
    assert.deepEqual(result, { ok: false, error: 'invalid' });
    assert.equal(sent, 0);
  }
});

test('a read ends at once when the app closes the input', async () => {
  // Never answers, and never sends anything.
  const network =
    'data:text/javascript,' +
    encodeURIComponent(
      `globalThis.fetch = (url, { signal }) => new Promise((_, stop) => {
        process.stderr.write('sent\\n');
        signal.addEventListener('abort', () => stop(signal.reason));
      })`,
    );
  const reader = spawn(process.execPath, [
    '--import',
    network,
    realpathSync(new URL('account-reader.mjs', import.meta.url)),
  ]);
  try {
    let said = '';
    reader.stdout.on('data', (data) => (said += data));
    const ended = once(reader, 'exit');
    reader.stdin.write(
      JSON.stringify({ action: 'github', account, paths: [list(1)] }) + '\n',
    );
    await once(reader.stderr, 'data');
    const begun = Date.now();
    reader.stdin.end();
    assert.deepEqual(await ended, [0, null]);
    assert.ok(Date.now() - begun < 2000);
    assert.deepEqual(JSON.parse(said), { ok: false, error: 'offline' });
  } finally {
    reader.kill();
  }
});

/** A Jira tree in which every issue except the root is under the parent that `parents` names. */
const wideJira = (parents, answer = () => undefined) => {
  const issue = (n) => ({
    id: String(n),
    key: 'A-' + n,
    fields: {
      summary: 'Issue ' + n,
      status: { name: 'Open', statusCategory: { key: 'new' } },
      parent: n === 1 ? null : { key: 'A-' + parents[n] },
      issuetype: { name: 'Task' },
      issuelinks: [],
    },
  });
  return async (url) => {
    const { pathname, searchParams } = new URL(url);
    if (pathname.endsWith('/comment'))
      return response({ startAt: 0, total: 0, comments: [] });
    if (pathname.endsWith('/issue/A-1')) return response(issue(1));
    const jql = searchParams.get('jql');
    if (!jql.startsWith('parent'))
      return response({ issues: [], isLast: true });
    const at = Number(searchParams.get('nextPageToken') ?? 0);
    const special = answer(jql, at, issue);
    if (special) return special;
    const found = Object.keys(parents)
      .map(Number)
      .filter((n) => jql.includes(`"A-${parents[n]}"`));
    const more = at + 100 < found.length;
    return response({
      issues: found.slice(at, at + 100).map(issue),
      isLast: !more,
      ...(more ? { nextPageToken: String(at + 100) } : {}),
    });
  };
};
const readWide = (transport) =>
  handle({ action: 'jira', account: jiraAccount, key: 'A-1' }, transport);
const marked = ({ data }) =>
  data.filter((row) => row.childrenIncomplete).map((row) => row.key);
/** `count` issues under the root. */
const flat = (count) =>
  Object.fromEntries(Array.from({ length: count - 1 }, (_, i) => [i + 2, 1]));

test('Jira opens a thousand issues, and the first thousand of more', async () => {
  const whole = await readWide(wideJira(flat(1000)));
  assert.equal(whole.data.length, 1000);
  assert.deepEqual(marked(whole), []);
  assert.equal(whole.data[0].more, false);
  const cut = await readWide(wideJira(flat(1001)));
  assert.equal(cut.data.length, 1000);
  assert.equal(cut.data[0].more, true);
  // Nobody asked what is under the others, so none of them counts as an issue without children.
  assert.equal(marked(cut).length, 1000);
});

test('a Jira list that is refused or cut off keeps what was read', async () => {
  const tree = { 2: 1, 3: 1, 4: 2 };
  const under2 = (jql) => jql.includes('"A-2"');
  for (const status of [403, 404, 410]) {
    const result = await readWide(
      wideJira(tree, (jql) => under2(jql) && response({}, status)),
    );
    assert.equal(result.ok, true, String(status));
    assert.deepEqual(marked(result), ['A-2', 'A-3']);
    assert.equal(result.data[0].more, false);
  }
  const secondPage = await readWide(
    wideJira(flat(151), (jql, at) => at === 100 && response({}, 403)),
  );
  assert.equal(secondPage.data.length, 101);
  assert.equal(marked(secondPage)[0], 'A-1');
});

test('Jira trouble that may pass is tried once more and then fails the tree', async () => {
  const tree = { 2: 1, 3: 2 };
  for (const [failures, status, error] of [
    [1, 503, undefined],
    [2, 503, 'offline'],
    [1, 429, 'limited'],
    [1, 401, 'expired'],
  ]) {
    let sent = 0;
    const result = await readWide(
      wideJira(
        tree,
        (jql) =>
          jql.includes('"A-3"') && ++sent <= failures && response({}, status),
      ),
    );
    assert.equal(result.error, error, String(status));
    if (!error) assert.deepEqual(marked(result), []);
    assert.equal(sent, status === 503 ? 2 : 1);
  }
});

test('a Jira answer that makes no sense fails the tree', async () => {
  for (const answer of [
    () => response({ errorMessages: ["'A-3' does not exist"] }, 400),
    () => response({ isLast: true }),
    () => response(null),
    () => new Response('{"issues": ['),
    () => response({ issues: [], isLast: false }),
  ]) {
    let sent = 0;
    const result = await readWide(
      wideJira({ 2: 1, 3: 1, 4: 2 }, (jql) => {
        if (jql.includes('"A-3"') && ++sent) return answer();
      }),
    );
    assert.deepEqual(result, { ok: false, error: 'offline' });
    assert.equal(sent, 1);
  }
});

test('a Jira list that is refused is no refusal while Jira asks for a pause', async () => {
  const result = await readWide(
    wideJira(
      { 2: 1, 3: 2 },
      (jql) =>
        jql.includes('"A-3"') && response({}, 403, { 'retry-after': '90' }),
    ),
  );
  assert.deepEqual(result, {
    ok: false,
    error: 'limited',
    pause: { wait: 90_000 },
  });
});

test('a Jira issue that turns up twice is shown once and marked where it is missing', async () => {
  const result = await readWide(
    wideJira({ 2: 1, 3: 2 }, (jql, at, issue) => {
      if (!jql.includes('"A-3"')) return undefined;
      const moved = issue(2);
      moved.fields.parent.key = 'A-3';
      return response({ issues: [moved], isLast: true });
    }),
  );
  assert.deepEqual(
    result.data.map((row) => row.key),
    ['A-1', 'A-2', 'A-3'],
  );
  assert.deepEqual(marked(result), ['A-3']);
});
