import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const apps = JSON.parse(readFileSync(join(here, '../default_apps.json')));

test('dev and package choose the app for the platform', () => {
  const native = { dev: '//native:app', package: '//native:package-app' };
  const electron = { dev: '//:electron_dev', package: '//:electron_package' };
  assert.deepEqual(apps, {
    apple_silicon_mac: native,
    x86_64_linux: native,
    intel_mac: electron,
    arm64_linux: electron,
    windows: electron,
  });
});
