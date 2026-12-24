/** Writes a made-up profile with Canopy Electron's own code, or checks that it still opens. */
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createRequire, Module } from 'node:module';
import 'tsx/cjs';

const safeStorage = {
  isEncryptionAvailable: () => true,
  getSelectedStorageBackend: () => 'gnome_libsecret',
  encryptString: (text) => Buffer.from(text).map((byte) => byte ^ 0x5a),
  decryptString: (bytes) => bytes.map((byte) => byte ^ 0x5a).toString(),
};
const load = Module._load;
Module._load = (name, ...rest) =>
  name === 'electron' ? { safeStorage } : load(name, ...rest);

const require = createRequire(import.meta.url);
const { Storage } = require('../src/main/storage.ts');
const {
  connections,
  jiraWorkspace,
} = require('../tests/fixtures/native-import.ts');

const [mode, folder, address, person] = process.argv.slice(2);
const accounts = await connections();
const id = createHash('sha256').update(`${address}:${person}`).digest('hex');
const jira = { ...accounts.jira, url: address, id: `token:${id.slice(0, 24)}` };
const workspace = jiraWorkspace({ ...accounts, jira });
const signIns = { version: 1, connections: [jira], token: 'made-up-token' };
const storage = new Storage(folder);
const saved = (value) => JSON.parse(JSON.stringify(value));

if (mode === 'write') {
  await storage.write('workspace', workspace);
  await storage.writeSecrets(signIns);
} else {
  assert.equal(mode, 'check');
  const opened = await storage.read('workspace');
  assert.deepEqual(opened, saved(workspace));
  assert.deepEqual(await storage.readSecrets(), signIns);
  const next = { ...opened, sidebarWidth: opened.sidebarWidth + 1 };
  await storage.replaceWorkspace(opened, next);
  assert.deepEqual(await new Storage(folder).read('workspace'), next);
}
