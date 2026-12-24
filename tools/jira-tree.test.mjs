import test from 'node:test';
import assert from 'node:assert/strict';
import { readJira } from './jira-tree.mjs';
const args = ['jira', 'example.atlassian.net', 'A-1'];
const input = () => 'user@example.invalid\nfake';
const issue = (n) => ({
  id: String(n),
  key: 'A-' + n,
  fields: {
    summary: 'Issue ' + n,
    status: { name: 'Open', statusCategory: { key: 'new' } },
    parent: n === 1 ? null : { key: 'A-1' },
    issuetype: { name: 'Task' },
    issuelinks: [],
  },
});
test('Electron reads twice via GET with pagination and no ranking requests', async () => {
  const calls = [];
  const result = await readJira(args, input, async (url, options) => {
    const { origin, pathname, searchParams } = new URL(url);
    calls.push([origin, options.method ?? 'GET', options.redirect, pathname]);
    if (pathname.endsWith('issue/A-1')) return Response.json(issue(1));
    if (searchParams.get('nextPageToken') === 'next')
      return Response.json({ issues: [issue(3)], isLast: true });
    if (searchParams.get('jql').includes('"A-1"'))
      return Response.json({
        issues: [issue(2)],
        nextPageToken: 'next',
        isLast: false,
      });
    return Response.json({ issues: [], isLast: true });
  });
  assert.deepEqual(
    result.map((rows) => rows.map((r) => [r.key, r.parent])),
    Array(2).fill([
      ['A-1', null],
      ['A-2', 'A-1'],
      ['A-3', 'A-1'],
    ]),
  );
  assert.equal(calls.length, 8);
  for (const [origin, method, redirect, path] of calls) {
    assert.equal(origin, 'https://example.atlassian.net');
    assert.equal(method, 'GET');
    assert.equal(redirect, 'error');
    assert.ok(
      ['/rest/api/3/issue/A-1', '/rest/api/3/search/jql'].includes(path),
    );
  }
});
test('rejects a foreign host, absent credentials and invalid scoped cloud ID before authentication', async () => {
  let calls = 0;
  const fake = async (url, init) => {
    calls++;
    assert.equal(init.headers, undefined);
    return Response.json({ cloudId: 'wrong' });
  };
  await assert.rejects(
    readJira(
      ['jira', 'example.atlassian.net.evil.invalid', 'A-1'],
      input,
      fake,
    ),
    /expected jira/,
  );
  await assert.rejects(
    readJira(args, () => '', fake),
    /API token/,
  );
  await assert.rejects(
    readJira([...args, '--scoped'], input, fake),
    /cloud ID/,
  );
  assert.equal(calls, 1);
});
test('rate limits and incomplete search pages fail without returning provider text', async () => {
  await assert.rejects(
    readJira(
      args,
      input,
      async () => new Response('sensitive', { status: 429 }),
    ),
    { message: 'initial read Jira GET HTTP 429' },
  );
  await assert.rejects(
    readJira(args, input, async (url) =>
      Response.json(
        url.includes('search') ? { issues: [], isLast: false } : issue(1),
      ),
    ),
    /invalid Jira result/,
  );
});

test('scoped access discovers the site without credentials and sends only GETs to the verified API', async () => {
  const cloud = '00000000-0000-0000-0000-000000000001';
  const calls = [];
  const result = await readJira(
    [...args, '--scoped'],
    input,
    async (url, options) => {
      calls.push([url, options]);
      if (url.endsWith('/_edge/tenant_info'))
        return Response.json({ cloudId: cloud });
      if (url.includes('search/jql'))
        return Response.json({ isLast: true, issues: [] });
      return Response.json(issue(1));
    },
  );
  assert.deepEqual(
    result.map((rows) => rows.length),
    [1, 1],
  );
  const [tenant, options] = calls.shift();
  assert.equal(tenant, 'https://example.atlassian.net/_edge/tenant_info');
  assert.equal(options.headers, undefined);
  assert.equal(calls.length, 4);
  for (const [url, init] of calls) {
    assert.ok(
      url.startsWith(
        'https://api.atlassian.com/ex/jira/' + cloud + '/rest/api/3/',
      ),
    );
    assert.equal(init.method ?? 'GET', 'GET');
    assert.equal(init.redirect, 'error');
    assert.ok(init.headers.Authorization.startsWith('Basic '));
  }
});

test('pilot reads one snapshot per command with readable descriptions and recovers from failures', async () => {
  const { runJiraPilot } = await import('./jira-pilot.mjs');
  const { Readable } = await import('node:stream');
  const output = [];
  let calls = 0;
  await runJiraPilot(
    args,
    Readable.from(['user@example.invalid\nfake\nread\nread\n']),
    {
      write: (line) => output.push(JSON.parse(line)),
    },
    async (url, init) => {
      calls++;
      assert.equal(init.method ?? 'GET', 'GET');
      assert.ok(
        new URL(url).searchParams.get('fields').includes('description'),
      );
      if (calls === 1) return new Response('secret', { status: 429 });
      if (url.includes('search')) {
        const child = issue(2);
        child.fields.description = null;
        const first = new URL(url).searchParams.get('jql').includes('"A-1"');
        return Response.json({
          issues: first ? [child, issue(3)] : [],
          isLast: true,
        });
      }
      const raw = issue(1);
      raw.fields.description = {
        type: 'doc',
        content: [
          {
            type: 'paragraph',
            content: [{ type: 'text', text: 'Readable body' }],
          },
        ],
      };
      return Response.json(raw);
    },
  );
  assert.equal(calls, 7);
  assert.equal(output[1][1].body, '');
  assert.equal(output[1][2].body, undefined);
  assert.equal(output[0], null);
  assert.equal(output[1][0].body, 'Readable body');
});

test('pilot reads a validated cross-project root and refuses malformed commands', async () => {
  const { runJiraPilot } = await import('./jira-pilot.mjs');
  const { Readable } = await import('node:stream');
  const output = [];
  const calls = [];
  await runJiraPilot(
    args,
    Readable.from(['user@example.invalid\nfake\nread B-2\nread ../secret\n']),
    {
      write: (line) => output.push(JSON.parse(line)),
    },
    async (url) => {
      calls.push(url);
      if (url.includes('search'))
        return Response.json({ issues: [], isLast: true });
      const raw = issue(2);
      raw.key = 'B-2';
      raw.fields.parent = null;
      raw.fields.issuelinks = [
        {
          type: { outward: 'blocks', inward: 'is blocked by' },
          outwardIssue: {
            id: '3',
            key: 'C-3',
            fields: { summary: 'Linked issue' },
          },
        },
      ];
      return Response.json(raw);
    },
  );
  assert.equal(output[0][0].key, 'B-2');
  assert.deepEqual(output[0][0].links[0], {
    id: '3',
    key: 'C-3',
    title: 'Linked issue',
    label: 'blocks',
    done: null,
    direction: 'outward',
  });
  assert.equal(output[1], null);
  assert.equal(calls.length, 3);
  assert.ok(calls[0].includes('/issue/B-2?'));
});

test('native comment pagination retains earlier pages on failure and readable ADF', async () => {
  const offsets = [];
  const result = await readJira(
    args,
    input,
    async (url) => {
      const { pathname, searchParams } = new URL(url);
      if (pathname.endsWith('/comment')) {
        offsets.push(searchParams.get('startAt'));
        if (searchParams.get('startAt') === '1')
          return new Response('', { status: 403 });
        return Response.json({
          startAt: 0,
          total: 2,
          comments: [
            {
              author: { displayName: 'Reader' },
              created: 'today',
              body: {
                type: 'doc',
                content: [
                  {
                    type: 'paragraph',
                    content: [{ type: 'text', text: 'first' }],
                  },
                ],
              },
            },
          ],
        });
      }
      if (pathname.endsWith('/issue/A-1'))
        return Response.json({
          ...issue(1),
          fields: {
            ...issue(1).fields,
            description: {
              type: 'doc',
              content: [
                {
                  type: 'heading',
                  attrs: { level: 2 },
                  content: [{ type: 'text', text: 'Heading' }],
                },
              ],
            },
          },
        });
      return Response.json({ issues: [], isLast: true });
    },
    { single: true, descriptions: true },
  );
  assert.deepEqual(offsets, ['0', '1']);
  assert.equal(result[0][0].body, '## Heading');
  assert.deepEqual(result[0][0].comments, ['Reader · today\nfirst']);
  assert.equal(result[0][0].commentsIncomplete, true);
});
test('a direct read tells a refused list from trouble that may pass', async () => {
  const read = (answer) =>
    readJira(
      args,
      input,
      async (url) =>
        new URL(url).pathname.endsWith('issue/A-1')
          ? Response.json(issue(1))
          : answer(),
      { single: true, partial: true },
    );
  const refused = await read(() => new Response('', { status: 403 }));
  assert.deepEqual(
    refused[0].map((row) => [row.key, row.childrenIncomplete]),
    [['A-1', true]],
  );
  for (const answer of [
    () => new Response('', { status: 400 }),
    () => new Response('', { status: 403, headers: { 'retry-after': '9' } }),
    () => new Response('', { status: 503 }),
    () => Response.json({ isLast: true }),
  ])
    await assert.rejects(read(answer), { temporary: true });
});
