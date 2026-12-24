import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';
import { readJira } from './jira-tree.mjs';

export async function runJiraPilot(args, input, output, fetcher = fetch) {
  const lines = createInterface({ input, crlfDelay: Infinity });
  let email;
  let token;
  for await (const line of lines) {
    if (email === undefined) {
      email = line;
      continue;
    }
    if (token === undefined) {
      token = line;
      continue;
    }
    let rows = null;
    if (line === 'read' || /^read [A-Z][A-Z0-9_]*-[1-9]\d*$/.test(line)) {
      try {
        const requestArgs = [...args];
        if (line !== 'read') requestArgs[2] = line.slice(5);
        [rows] = await readJira(
          requestArgs,
          () => email + '\n' + token,
          fetcher,
          {
            single: true,
            descriptions: true,
            partial: true,
          },
        );
      } catch {}
    }
    output.write(JSON.stringify(rows) + '\n');
  }
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  await runJiraPilot(process.argv.slice(2), process.stdin, process.stdout);
}
