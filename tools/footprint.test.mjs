import { createHash } from 'node:crypto';
import { verify } from './review-pair.mjs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  mkdtempSync,
  mkdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
  unlinkSync,
  chmodSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { inventory, localRuntime } from './footprint.mjs';

function scratch(t) {
  const dir = mkdtempSync(join(tmpdir(), 'canopy-footprint-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

test('a cached Electron archive must match the pinned build and digest', (t) => {
  const dir = scratch(t);
  const name = 'electron-v1-darwin-arm64.zip';
  const checksums = {
    [name]: 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
  };
  assert.throws(() => localRuntime('1', checksums, dir), /Missing cached/);
  const nested = join(dir, 'cache-key');
  mkdirSync(nested);
  const file = join(nested, name);
  writeFileSync(file, 'abc');
  assert.equal(localRuntime('1', checksums, dir).file, file);
  assert.throws(() => localRuntime('2', checksums, dir), /Missing cached/);
  writeFileSync(file, 'bad');
  assert.throws(() => localRuntime('1', checksums, dir), /Checksum mismatch/);
});

test(
  'bundle bytes include link text once and round-trip identity covers modes, content and targets',
  { skip: process.platform === 'win32' },
  (t) => {
    const dir = scratch(t);
    const file = join(dir, 'binary'),
      link = join(dir, 'alias');
    writeFileSync(file, 'abc', { mode: 0o600 });
    symlinkSync('binary', link);
    const before = inventory(dir);
    assert.equal(before.bytes, 9);
    chmodSync(file, 0o700);
    assert.notEqual(inventory(dir).sha256, before.sha256);
    chmodSync(file, 0o600);
    writeFileSync(file, 'xyz');
    assert.notEqual(inventory(dir).sha256, before.sha256);
    writeFileSync(file, 'abc');
    unlinkSync(link);
    symlinkSync('absent', link);
    assert.notEqual(inventory(dir).sha256, before.sha256);
  },
);

test('review verification pins the manifest, fixture and both apps', (t) => {
  const dir = scratch(t);
  const file = join(dir, 'manifest.json');
  const fixture = join(dir, 'github.json');
  const hash = (text) => createHash('sha256').update(text).digest('hex');
  writeFileSync(fixture, '{}');
  const bundles = {};
  for (const name of [
    'Canopy Electron Review.app',
    'Canopy Native Review.app',
  ]) {
    const app = join(dir, name);
    mkdirSync(app);
    writeFileSync(join(app, 'binary'), 'abc');
    bundles[name] = inventory(app);
  }
  const text = JSON.stringify({
    format: 'canopy-review-v1',
    fixtureSha256: hash('{}'),
    bundles,
  });
  writeFileSync(file, text);
  const check = () => verify(file, hash(text), fixture);
  check();
  writeFileSync(file, text + ' ');
  assert.throws(check, /manifest SHA-256 mismatch/);
  writeFileSync(file, text);
  writeFileSync(fixture, '[]');
  assert.throws(check, /fixture mismatch/);
  writeFileSync(fixture, '{}');
  for (const name of Object.keys(bundles)) {
    const app = join(dir, name);
    writeFileSync(join(app, 'binary'), 'abd');
    assert.throws(check, /inventory mismatch/);
    writeFileSync(join(app, 'binary'), 'abc');
    check();
  }
  rmSync(join(dir, 'Canopy Native Review.app'), { recursive: true });
  assert.throws(check, /ENOENT/);
});

test('large review verification checks the generated fixture and each packaged copy', (t) => {
  const dir = scratch(t);
  const file = join(dir, 'manifest.json');
  const source = join(dir, 'large-tree.json');
  const hash = (text) => createHash('sha256').update(text).digest('hex');
  writeFileSync(source, 'tree');
  const bundles = {};
  for (const name of [
    'Canopy Electron Review.app',
    'Canopy Native Review.app',
  ]) {
    const app = join(dir, name);
    mkdirSync(join(app, 'Contents/Resources'), { recursive: true });
    writeFileSync(join(app, 'Contents/Resources/large-tree.json'), 'tree');
    bundles[name] = inventory(app);
  }
  const manifest = JSON.stringify({
    format: 'canopy-review-v1',
    largeTree: true,
    fixtureSha256: hash('tree'),
    bundles,
  });
  writeFileSync(file, manifest);
  const check = () => verify(file, hash(manifest), join(dir, 'github.json'));
  check();
  writeFileSync(source, 'bad');
  assert.throws(check, /fixture mismatch/);
  writeFileSync(source, 'tree');
  for (const name of Object.keys(bundles)) {
    const copy = join(dir, name, 'Contents/Resources/large-tree.json');
    writeFileSync(copy, 'bad');
    assert.throws(check, /large fixture mismatch/);
    writeFileSync(copy, 'tree');
  }
  check();
});
