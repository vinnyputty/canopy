// Memory of the packaged account reader before and after a GitHub tree of 1,000 made-up issues.
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';

const resources = join(process.argv[2], 'Contents/Resources');
const provider = `globalThis.fetch = async (address) => {
  const url = new URL(address);
  const page = Number(url.searchParams.get('page'));
  const list = (item) => Array.from({ length: 100 }, (_, i) => item((page - 1) * 100 + i));
  const issue = (n) => ({ id: 1000 + n, number: n + 1, title: 'Issue ' + n, state: 'open',
    html_url: 'https://github.com/team/app/issues/' + (n + 1), body: 'x'.repeat(1024),
    user: { login: 'sample', id: 1 }, labels: [], assignees: [], comments: n % 3 ? 0 : 1 });
  const answer = url.pathname.endsWith('/sub_issues') ? list(issue)
    : url.pathname.endsWith('/comments') ? [{ id: 1, body: 'y'.repeat(1024), user: { login: 'sample' } }]
    : issue(0);
  return Response.json(answer, { headers: { etag: '"1"' } });
};`;
const account = {
  provider: 'github',
  token: 'made-up',
  owner: 'team',
  repositories: ['team/app'],
};
const issue = (n) => `/repos/team/app/issues/${n}`;
const requests = [
  [issue(1)],
  Array.from(
    { length: 10 },
    (_, i) => `${issue(1)}/sub_issues?per_page=100&page=${i + 1}`,
  ),
  ...Array.from({ length: 4 }, (_, batch) =>
    Array.from(
      { length: batch === 3 ? 33 : 100 },
      (_, i) =>
        `${issue((batch * 100 + i) * 3 + 1)}/comments?per_page=100&page=1`,
    ),
  ),
];

const runs = [];
for (let run = 0; run < 5; run++) {
  const reader = spawn(
    join(resources, 'node'),
    [
      '--import',
      'data:text/javascript,' + encodeURIComponent(provider),
      join(resources, 'account-reader.mjs'),
    ],
    { stdio: ['pipe', 'pipe', 'inherit'] },
  );
  const answers = createInterface({ input: reader.stdout });
  const ask = async (request) => {
    reader.stdin.write(JSON.stringify(request) + '\n');
    return JSON.parse((await once(answers, 'line'))[0]);
  };
  const memory = async () => {
    await sleep(3000);
    const kib = execFileSync('/bin/ps', ['-o', 'rss=', '-p', reader.pid]);
    return Number(kib) / 1024;
  };
  try {
    await ask({});
    const started = await memory();
    for (const paths of requests) {
      const { ok, data } = await ask({ action: 'github', account, paths });
      if (!ok || data.some((answer) => !answer.data))
        throw new Error('The reader refused a made-up answer');
    }
    runs.push([started, await memory()]);
  } finally {
    reader.stdin.end();
    await once(reader, 'exit');
  }
}
const summary = (values) => {
  const sorted = values.toSorted((a, b) => a - b);
  const [median, low, high] = [sorted[2], sorted[0], sorted[4]];
  return `${median.toFixed(1)} (${low.toFixed(1)}–${high.toFixed(1)}) MiB`;
};
console.log(`Account reader, median and range of ${runs.length} runs`);
console.log('Waiting for its first request: ' + summary(runs.map(([a]) => a)));
console.log('After 1,000 GitHub issues: ' + summary(runs.map(([, b]) => b)));
