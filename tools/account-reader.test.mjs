import test from 'node:test';
import assert from 'node:assert/strict';
import { handle } from './account-reader.mjs';
const account = {
  provider: 'github',
  repositories: ['owner/repo'],
  token: 'secret',
};
const response = (data, status = 200) =>
  new Response(JSON.stringify(data), { status });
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
    [429, 'limited'],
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

const jiraAccount = {
  provider: 'jira',
  site: 'example.atlassian.net',
  email: 'me@example.com',
  token: 'secret',
  scoped: false,
};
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
  assert.deepEqual(
    await handle(
      { action: 'github', account, path: '/repos/owner/repo/issues/1' },
      async () => response({}, 403),
    ),
    { ok: false, error: 'denied' },
  );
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
