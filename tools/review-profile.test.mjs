import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const helper =
  process.argv[2] ??
  fileURLToPath(new URL('./review-profile.cjs', import.meta.url));

function run(t, action) {
  const root = mkdtempSync(join(tmpdir(), 'canopy-profile-check-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const child = spawnSync(
    process.env.JS_BINARY__NODE_BINARY ?? process.execPath,
    [
      '-e',
      `
    const fs=require('node:fs');
    const {createProfile}=require(process.argv[1]);
    const directory=createProfile();
    console.log(directory);
    fs.writeFileSync(directory+'/session','active');
    ${action}
  `,
      helper,
    ],
    { env: { TMPDIR: root }, encoding: 'utf8', timeout: 10000 },
  );
  if (child.error) throw child.error;
  assert.equal(child.status, 0, child.stderr);
  return { root, directory: child.stdout.trim(), errors: child.stderr };
}

test('review profile cleanup includes writes during shutdown', (t) => {
  const { root, errors } = run(
    t,
    `
    process.on('exit',()=>fs.writeFileSync(directory+'/late','last write'));
  `,
  );
  assert.equal(errors, '');
  assert.deepEqual(readdirSync(root), []);
});

test('review cleanup leaves a replaced directory alone', (t) => {
  const { directory, errors } = run(
    t,
    `
    fs.renameSync(directory,directory+'.original');
    fs.mkdirSync(directory);
    fs.writeFileSync(directory+'/session','unrelated');
  `,
  );
  assert.match(errors, /Refusing to remove a different review directory/);
  assert.equal(readFileSync(join(directory, 'session'), 'utf8'), 'unrelated');
});

test('review cleanup tolerates an already removed directory', (t) => {
  const { root, errors } = run(t, 'fs.rmSync(directory,{recursive:true});');
  assert.equal(errors, '');
  assert.deepEqual(readdirSync(root), []);
});
