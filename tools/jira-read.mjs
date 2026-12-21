import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { readJira } from './jira-tree.mjs';

const snapshots = await readJira(
  process.argv.slice(2),
  () => (process.stdin.isTTY ? '' : readFileSync(0, 'utf8')),
  fetch,
).catch((error) => {
  console.error('Live read failed: ' + error.message);
  process.exitCode = 1;
});

if (snapshots) {
  const binary = join(
    process.env.BUILD_WORKSPACE_DIRECTORY,
    'native/target/release/check-live',
  );
  const result = spawnSync(binary, ['jira'], {
    input: JSON.stringify(snapshots),
    stdio: ['pipe', 'inherit', 'inherit'],
  });
  if (result.status === null)
    console.error('Live read failed: native model unavailable');
  process.exitCode = result.status ?? 1;
}
