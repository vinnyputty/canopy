const { fork } = require('node:child_process');
const { lstatSync, mkdtempSync, rmSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { basename, dirname, join } = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');

function createProfile() {
  const directory = mkdtempSync(join(tmpdir(), 'canopy-review-'));
  try {
    const cleaner = fork(__filename, [directory, String(process.pid)], {
      cwd: directory,
      detached: true,
      execArgv: [],
      env: { TMPDIR: tmpdir(), ELECTRON_RUN_AS_NODE: '1' },
      stdio: ['ignore', 'ignore', 'inherit', 'ipc'],
    });
    if (!cleaner.pid) throw new Error('Could not start review profile cleanup');
    cleaner.unref();
    cleaner.channel.unref();
    return directory;
  } catch (error) {
    rmSync(directory, { recursive: true, force: true });
    throw error;
  }
}

// Chromium can write session state after Electron emits quit. The inherited
// working directory pins the original inode even if the path gets replaced.
async function cleanup(directory, owner) {
  while (process.ppid === owner) await delay(25);
  const original = lstatSync('.', { bigint: true });
  const current = lstatSync(directory, { bigint: true, throwIfNoEntry: false });
  if (!current) return;
  if (
    dirname(directory) !== tmpdir() ||
    !/^canopy-review-[A-Za-z0-9]{6}$/.test(basename(directory)) ||
    original.dev !== current.dev ||
    original.ino !== current.ino
  )
    throw new Error('Refusing to remove a different review directory');
  rmSync(directory, { recursive: true, force: true, maxRetries: 3 });
}

if (require.main === module) {
  process.once('disconnect', () =>
    cleanup(process.argv[2], Number(process.argv[3])),
  );
} else {
  module.exports = { createProfile };
}
