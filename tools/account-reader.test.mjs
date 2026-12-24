import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { createServer } from 'node:http';
import { handle, Memory } from './account-reader.mjs';
const account = {
  provider: 'github',
  repositories: ['owner/repo'],
  token: 'secret',
};
const response = (data, status = 200, headers = {}) =>
  new Response(JSON.stringify(data), { status, headers });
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
      await handle({ action: 'verify', account }, async () =>
        response({ token: 'secret' }, status),
      ),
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
        async () => response({}, status),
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
        async () => response({}, status),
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
    assert.deepEqual(seen.splice(0), [['from', children]]);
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
          return init.method ? response({}, 403) : response(issue('Old'));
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
          fake.before[step] = () => response({ secret: 1 }, status, headers);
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
        () => response({}, 403),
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
      fake.before.list = () => response({ secret: 1 }, status);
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
    () => response({}, 403),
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
    () => response({}, 403),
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
