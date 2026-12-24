import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import {
  chmod,
  cp,
  mkdir,
  mkdtemp,
  readFile,
  realpath,
  rm,
  writeFile,
} from 'node:fs/promises';
import { delimiter, dirname, join } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
if (process.argv[2] === 'handoff-check')
  (await import('./handoff-audit.mjs')).requireHandoffLifecycle(
    process.argv.slice(3),
  );
const require = createRequire(import.meta.url);
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const mode = process.argv[2];
const reviewing = mode === 'review';
const largeTree = reviewing && !!process.env.CANOPY_LARGE_TREE;
const measuring = mode === 'footprint' || reviewing;
const workspace = measuring
  ? join(process.argv[3], 'work')
  : process.env.BUILD_WORKSPACE_DIRECTORY || process.cwd();
// Stage the hermetic bundle in a writable directory for Electron and packaging.
const cache = join(workspace, '.cache');
await mkdir(cache, { recursive: true });
const staging = await mkdtemp(join(cache, 'desktop-'));
const stagedDist = join(staging, 'dist');
await cp(join(root, 'dist'), stagedDist, {
  recursive: true,
  dereference: true,
});
await cp(join(root, 'assets/branding'), join(staging, 'assets/branding'), {
  recursive: true,
  dereference: true,
});
const manifest = JSON.parse(await readFile(join(root, 'package.json'), 'utf8'));
if (mode === 'smoke' || mode === 'branding-check')
  manifest.main = 'dist/smoke-main.cjs';
if (mode === 'window-check') manifest.main = 'dist/window-main.cjs';
if (mode === 'handoff-check') manifest.main = 'dist/handoff-audit-main.cjs';
if (reviewing) {
  manifest.name = 'canopy-electron-review';
  const helper = 'review-profile.cjs';
  await writeFile(
    join(staging, helper),
    await readFile(join(root, 'tools', helper)),
  );
  manifest.build.extraResources = [helper];
  if (largeTree) {
    await cp(process.env.CANOPY_LARGE_TREE, join(staging, 'large-tree.json'));
    manifest.build.extraResources.push('large-tree.json');
  }
  manifest.build.productName = 'Canopy Electron Review';
  manifest.build.appId = 'dev.local.canopy-electron-review';
  const entry = join(stagedDist, 'main.cjs');
  await chmod(stagedDist, 0o755);
  await rm(entry);
  await require('esbuild').build({
    absWorkingDir: process.env.BUILD_WORKSPACE_DIRECTORY,
    entryPoints: ['tests/fixtures/review-main.ts'],
    define: {
      'process.env.CANOPY_LARGE_TREE': JSON.stringify(largeTree ? '1' : '0'),
    },
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node22',
    external: ['electron'],
    nodePaths: [join(root, 'node_modules')],
    outfile: entry,
  });
}
delete manifest.dependencies;
delete manifest.devDependencies;
delete manifest.packageManager;
await writeFile(join(staging, 'package.json'), JSON.stringify(manifest));
if (
  mode === 'branding-check' ||
  mode === 'icons' ||
  mode === 'dev' ||
  mode === 'demo' ||
  mode === 'demo-check' ||
  mode === 'instance-check' ||
  mode === 'handoff-check' ||
  mode === 'smoke' ||
  mode === 'smoke-github' ||
  mode === 'window-check'
) {
  // Electron's platform archive is a runtime download, outside Bazel actions.
  const { downloadArtifact } = await import('@electron/get');
  const extract = require('extract-zip');
  const { version } = require('electron/package.json');
  const runtime = join(
    tmpdir(),
    `canopy-electron-${version}-${process.platform}-${process.arch}`,
  );
  const executable = join(
    runtime,
    process.platform === 'darwin'
      ? 'Electron.app/Contents/MacOS/Electron'
      : process.platform === 'win32'
        ? 'electron.exe'
        : 'electron',
  );
  const { existsSync } = require('node:fs');
  if (!existsSync(executable)) {
    const archive = await downloadArtifact({
      version,
      artifactName: 'electron',
      platform: process.platform,
      arch: process.arch,
    });
    await extract(archive, { dir: runtime });
  }
  const env = { ...process.env };
  delete env.ELECTRON_RUN_AS_NODE;
  const demoData =
    mode === 'demo' ? await mkdtemp(join(tmpdir(), 'canopy-demo-')) : null;
  const result =
    mode === 'smoke' ||
    mode === 'smoke-github' ||
    mode === 'demo-check' ||
    mode === 'instance-check' ||
    mode === 'window-check' ||
    mode === 'branding-check' ||
    mode === 'handoff-check'
      ? spawnSync(
          process.env.JS_BINARY__NODE_BINARY ?? process.execPath,
          [
            join(
              root,
              'tools',
              mode === 'branding-check'
                ? 'smoke-branding.mjs'
                : mode === 'window-check'
                  ? 'window-check.mjs'
                  : mode === 'smoke'
                    ? 'smoke.mjs'
                    : mode === 'demo-check'
                      ? 'demo-check.mjs'
                      : mode === 'handoff-check'
                        ? 'handoff-check.mjs'
                        : mode === 'instance-check'
                          ? 'instance-check.mjs'
                          : 'smoke-github-cli.mjs',
            ),
            ...(['instance-check', 'handoff-check'].includes(mode)
              ? process.argv.slice(3)
              : []),
          ],
          {
            stdio: 'inherit',
            cwd: root,
            env: {
              ...env,
              CANOPY_APP_PATH: staging,
              CANOPY_ELECTRON_PATH: executable,
            },
          },
        )
      : spawnSync(
          executable,
          mode === 'icons'
            ? [
                join(root, 'tools/render-icons.cjs'),
                join(workspace, 'assets/branding'),
              ]
            : [
                staging,
                ...(mode === 'demo' ? ['--canopy-demo'] : []),
                ...process.argv.slice(3),
              ],
          {
            stdio: 'inherit',
            env: demoData
              ? { ...env, CANOPY_USER_DATA: demoData, CANOPY_DEMO_TEMP: '1' }
              : env,
          },
        );
  if (demoData) await rm(demoData, { recursive: true, force: true });
  if (result.error) throw result.error;
  process.exit(result.status ?? 1);
} else {
  const nodeBinary = await realpath(
    process.env.JS_BINARY__NODE_BINARY ?? process.execPath,
  );
  process.env.PATH = `${dirname(nodeBinary)}${delimiter}${process.env.PATH ?? ''}`;
  const { build, Platform, Arch } = require('electron-builder');
  const { version } = require('electron/package.json');
  const footprint = measuring ? await import('./footprint.mjs') : undefined;
  const runtime = footprint?.localRuntime(
    version,
    require('electron/checksums.json'),
  );
  const installers = await build({
    ...(measuring && { targets: Platform.MAC.createTarget('dir', Arch.arm64) }),
    projectDir: staging,
    config: {
      ...manifest.build,
      electronVersion: version,
      ...(measuring && {
        electronDist: runtime.file,
        mac: { ...manifest.build.mac, identity: null },
        afterSign: null,
        forceCodeSigning: false,
      }),
      npmRebuild: false,
      directories: {
        ...manifest.build.directories,
        output: join(workspace, 'release'),
      },
    },
    publish: 'never',
  });
  if (reviewing) {
    const { prepare } = await import('./review-pair.mjs');
    prepare(process.argv[3], runtime, largeTree);
  } else if (measuring) footprint.measure(process.argv[3], runtime);
  else
    console.log(
      ['Canopy Electron installers:', ...installers]
        .filter((file) => !file.endsWith('.blockmap'))
        .join('\n'),
    );
}
