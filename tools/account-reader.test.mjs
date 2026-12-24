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
