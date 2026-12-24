import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { it } from 'node:test';
import { compatibleAsset } from '../src/main/releases';

const allowed: Record<string, string[]> = {
  'src/main/app.ts': ["app.setName('Canopy')"],
  'src/main/auth.ts': ['your Canopy OAuth service'],
  'src/main/demo.ts': ["name: 'Canopy demo'"],
  'src/main/demo-provider.ts': ['belongs to the Canopy desktop workspace'],
  'src/main/releases.ts': ["'User-Agent': 'Canopy-release-discovery'"],
  'broker/server.ts': ['Canopy OAuth broker listening'],
};
// The native app shows the messages in these files too.
const shared = ['src/main/authoring.ts', 'src/main/jira.ts'];

function shortNames(file: string, text: string) {
  for (const phrase of allowed[file] ?? []) {
    assert.ok(text.includes(phrase), `${file} no longer has: ${phrase}`);
    text = text.replaceAll(phrase, '');
  }
  return [...text.matchAll(/.*\bCanopy\b(?!(?:\s+|-)Electron\b).*/g)].map(
    ([line]) => `${file}: ${line.trim()}`,
  );
}

it('says Canopy Electron wherever the app shows its name', () => {
  assert.deepEqual(shortNames('x', '<h3>Canopy</h3>'), ['x: <h3>Canopy</h3>']);
  assert.deepEqual(shortNames('x', 'Quit Canopy\n Electron, CanopyAPI'), []);
  const files = [
    ...['src/main', 'src/renderer', 'broker'].flatMap((directory) =>
      readdirSync(directory).map((name) => `${directory}/${name}`),
    ),
    'tools/build.mjs',
  ].filter((file) => /\.(?:tsx?|mjs)$/.test(file) && !shared.includes(file));
  assert.ok(files.includes('src/renderer/App.tsx'));
  assert.deepEqual(
    files.flatMap((file) => shortNames(file, readFileSync(file, 'utf8'))),
    [],
  );
});

it('names installers the way the update check looks for them', () => {
  const { build } = JSON.parse(readFileSync('package.json', 'utf8'));
  for (const [platform, arch, os, builderArch, ext] of [
    ['darwin', 'arm64', 'mac', 'arm64', 'dmg'],
    ['darwin', 'x64', 'mac', 'x64', 'zip'],
    ['win32', 'x64', 'win', 'x64', 'exe'],
    ['linux', 'x64', 'linux', 'x86_64', 'AppImage'],
    ['linux', 'x64', 'linux', 'amd64', 'deb'],
  ]) {
    const name = build.artifactName
      .replace('${version}', '1.2.3')
      .replace('${os}', os)
      .replace('${arch}', builderArch)
      .replace('${ext}', ext);
    assert.ok(compatibleAsset(name, '1.2.3', platform, arch), name);
  }
});
