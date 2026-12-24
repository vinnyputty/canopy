import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  lstatSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  writeFileSync,
} from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

function digest(data) {
  return createHash('sha256').update(data).digest('hex');
}

export function localRuntime(
  version,
  checksums,
  cache = process.env.electron_config_cache ||
    join(homedir(), 'Library/Caches/electron'),
) {
  const name = `electron-v${version}-darwin-arm64.zip`;
  const files = [join(cache, name)];
  if (existsSync(cache))
    for (const dir of readdirSync(cache)) files.push(join(cache, dir, name));
  const file = files.find(existsSync);
  if (!file) throw new Error(`Missing cached ${name} under ${cache}`);
  const sha256 = digest(readFileSync(file));
  if (sha256 !== checksums[name])
    throw new Error(`Checksum mismatch for ${name}`);
  return { file, sha256, version };
}

export function inventory(bundle) {
  let bytes = 0;
  const entries = [];
  function visit(path) {
    const file = join(bundle, path);
    const stat = lstatSync(file);
    if (stat.isDirectory()) {
      for (const child of readdirSync(file).sort()) visit(join(path, child));
    } else {
      const link = stat.isSymbolicLink();
      if (!link && !stat.isFile())
        throw new Error('Unexpected bundle entry ' + path);
      bytes += stat.size;
      entries.push([
        path,
        stat.mode,
        stat.size,
        link ? readlinkSync(file) : digest(readFileSync(file)),
      ]);
    }
  }
  visit('');
  return { bytes, sha256: digest(JSON.stringify(entries)) };
}

export function measure(output, runtime) {
  const work = join(output, 'work');
  const report = {
    head: execFileSync('git', ['rev-parse', 'HEAD'], {
      cwd: process.env.BUILD_WORKSPACE_DIRECTORY,
      encoding: 'utf8',
    }).trim(),
    os: execFileSync('sw_vers', ['-buildVersion'], { encoding: 'utf8' }).trim(),
    arch: 'arm64',
    electronVersion: runtime.version,
    runtimeSha256: runtime.sha256,
    artifacts: {},
  };
  for (const [name, dir, product] of [
    ['Electron', 'release/mac-arm64', 'Canopy Electron'],
    ['Native', 'native', 'Canopy'],
  ]) {
    const app = join(work, dir, `${product}.app`);
    const executable = join(app, 'Contents/MacOS', product);
    const arch = execFileSync('lipo', ['-archs', executable], {
      encoding: 'utf8',
    }).trim();
    if (arch !== 'arm64') throw new Error(`${name} architecture is ${arch}`);
    const bundle = inventory(app);
    const zip = join(output, name + '.zip');
    execFileSync('ditto', [
      '-c',
      '-k',
      '--norsrc',
      '--keepParent',
      '--zlibCompressionLevel',
      '6',
      app,
      zip,
    ]);
    const restored = join(work, 'restore-' + name);
    execFileSync('ditto', ['-x', '-k', zip, restored]);
    if (inventory(join(restored, `${product}.app`)).sha256 !== bundle.sha256)
      throw new Error(name + ' archive round trip failed');
    report.artifacts[name] = {
      bundle,
      executableSha256: digest(readFileSync(executable)),
      zip: { bytes: lstatSync(zip).size, sha256: digest(readFileSync(zip)) },
    };
  }
  const path = join(output, 'report.json');
  writeFileSync(path, JSON.stringify(report, null, 2) + '\n');
  const lines = Object.entries(report.artifacts).map(
    ([name, { bundle, zip }]) =>
      `${name} bundle ${bundle.bytes} bytes, ZIP ${zip.bytes} bytes`,
  );
  writeFileSync(
    join(output, 'summary'),
    [...lines, 'Report: ' + path, ''].join('\n'),
  );
}
