import { build } from 'esbuild';
import { cp, mkdir, writeFile } from 'node:fs/promises';

await mkdir('dist/renderer', { recursive: true });
await cp('assets/branding', 'dist/branding', { recursive: true });
await cp('assets/branding/icon.svg', 'dist/renderer/icon.svg');
await Promise.all([
  build({
    entryPoints: ['src/main/index.ts'],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node22',
    external: ['electron'],
    outfile: 'dist/main.cjs',
  }),
  build({
    entryPoints: ['tests/fixtures/main.ts'],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node22',
    external: ['electron'],
    outfile: 'dist/smoke-main.cjs',
  }),
  build({
    entryPoints: ['tests/fixtures/update-main.ts'],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node22',
    external: ['electron'],
    outfile: 'dist/update-audit-main.cjs',
  }),
  build({
    entryPoints: ['tests/fixtures/window-main.ts'],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node22',
    external: ['electron'],
    outfile: 'dist/window-main.cjs',
  }),
  build({
    entryPoints: ['tests/fixtures/performance-main.ts'],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node22',
    external: ['electron'],
    outfile: 'dist/performance-main.cjs',
  }),
  build({
    entryPoints: ['tests/fixtures/handoff-main.ts'],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node22',
    external: ['electron'],
    outfile: 'dist/handoff-audit-main.cjs',
  }),
  build({
    entryPoints: ['src/main/preload.ts'],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    external: ['electron'],
    outfile: 'dist/preload.cjs',
  }),
  build({
    entryPoints: ['src/renderer/main.tsx'],
    bundle: true,
    platform: 'browser',
    format: 'iife',
    target: 'chrome130',
    outfile: 'dist/renderer/app.js',
    define: { 'process.env.NODE_ENV': '"production"' },
    minify: true,
  }),
  build({
    entryPoints: ['broker/server.ts'],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node22',
    outfile: 'dist/broker.cjs',
  }),
]);
await writeFile(
  'dist/renderer/index.html',
  `<!doctype html>
<html lang="en"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'"><title>Canopy Electron</title><link rel="stylesheet" href="app.css"></head><body><div id="root"></div><script src="app.js"></script></body></html>`,
);
