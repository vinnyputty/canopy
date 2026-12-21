import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { readFileSync, renameSync, writeFileSync, lstatSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inventory } from './footprint.mjs';

const names = ['Canopy Electron Review.app', 'Canopy Native Review.app'];
const hash = (file) =>
  createHash('sha256').update(readFileSync(file)).digest('hex');
const fixture = () =>
  join(process.env.BUILD_WORKSPACE_DIRECTORY, 'native/fixtures/github.json');

export function verify(file, digest, fixturePath = fixture()) {
  if (!/^[a-f0-9]{64}$/.test(digest) || hash(file) !== digest)
    throw new Error('manifest SHA-256 mismatch');
  const manifest = JSON.parse(readFileSync(file, 'utf8'));
  if (manifest.format !== 'canopy-review-v1')
    throw new Error('unsupported review manifest');
  if (manifest.largeTree === true)
    fixturePath = join(dirname(file), 'large-tree.json');
  if (hash(fixturePath) !== manifest.fixtureSha256)
    throw new Error('GitHub fixture mismatch');
  for (const name of names) {
    const app = join(dirname(file), name);
    if (
      manifest.largeTree === true &&
      hash(join(app, 'Contents/Resources/large-tree.json')) !==
        manifest.fixtureSha256
    )
      throw new Error(name + ' large fixture mismatch');
    if (
      !lstatSync(app).isDirectory() ||
      inventory(app).sha256 !== manifest.bundles[name]?.sha256
    )
      throw new Error(name + ' inventory mismatch');
  }
}

export function prepare(output, runtime, largeTree = false) {
  renameSync(
    join(output, 'work/release/mac-arm64', names[0]),
    join(output, names[0]),
  );
  execFileSync('codesign', [
    '--force',
    '--deep',
    '--sign',
    '-',
    join(output, names[0]),
  ]);
  execFileSync(
    process.execPath,
    [
      fileURLToPath(new URL('./review-profile.test.mjs', import.meta.url)),
      join(output, names[0], 'Contents/Resources/review-profile.cjs'),
    ],
    { stdio: 'inherit' },
  );
  const bundles = {};
  for (const name of names) {
    const app = join(output, name);
    execFileSync('codesign', ['--verify', '--deep', '--strict', app]);
    const executable = join(
      app,
      'Contents/MacOS',
      name === names[0] ? 'Canopy Electron Review' : 'Canopy',
    );
    const arch = execFileSync('lipo', ['-archs', executable], {
      encoding: 'utf8',
    }).trim();
    if (arch !== 'arm64')
      throw new Error(name + ' expected arm64, got ' + arch);
    bundles[name] = inventory(app);
  }
  const head = execFileSync('git', ['rev-parse', 'HEAD'], {
    cwd: process.env.BUILD_WORKSPACE_DIRECTORY,
    encoding: 'utf8',
  }).trim();
  const file = join(output, 'manifest.json');
  writeFileSync(
    file,
    JSON.stringify(
      {
        format: 'canopy-review-v1',
        baseCommit: head,
        runtimeSha256: runtime.sha256,
        arch: 'arm64',
        electron: runtime.version,
        ...(largeTree ? { largeTree, interactions: true } : {}),
        fixtureSha256: hash(
          largeTree ? join(output, 'large-tree.json') : fixture(),
        ),
        bundles,
      },
      null,
      2,
    ) + '\n',
  );
  const digest = hash(file);
  verify(file, digest);
  writeFileSync(
    join(output, 'summary'),
    [
      'Review pair prepared',
      ...names.map((name) => join(output, name)),
      'Manifest: ' + file,
      'SHA-256: ' + digest,
      '',
    ].join('\n'),
  );
}
