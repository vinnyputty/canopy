import * as authoringLifecycle from './audit-lifecycle.mjs';
import { auditInbox } from './smoke-inbox.mjs';
import { auditAuthoring } from './smoke-authoring.mjs';
import { _electron as electron, expect } from '@playwright/test';
import { auditAccessibility } from './smoke-accessibility.mjs';
import { auditSidebar } from './smoke-sidebar.mjs';
import { auditCloseLifecycle } from './smoke-close-lifecycle.mjs';
import { auditWorkspaceClose } from './smoke-close.mjs';
import { auditRefresh } from './smoke-refresh.mjs';
import { auditSearch } from './smoke-search.mjs';
import { auditPalette } from './smoke-palette.mjs';
import { auditPickers, auditSelfConnections } from './smoke-pickers.mjs';
import { auditWorkflow } from './smoke-workflow.mjs';
import { auditPreview, installPreviewHandlers } from './smoke-preview.mjs';
import { auditGithub } from './smoke-github.mjs';
import { auditRelationships } from './smoke-relationships.mjs';
import { auditBulk } from './smoke-bulk.mjs';
import { auditChildCreation } from './smoke-child.mjs';
import { createRequire } from 'node:module';
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { isAbsolute, join, resolve } from 'node:path';

const require = createRequire(import.meta.url);
const workspace = process.env.BUILD_WORKSPACE_DIRECTORY || process.cwd();
const suppliedApp = process.env.CANOPY_APP_PATH;
const appPath = suppliedApp
  ? isAbsolute(suppliedApp)
    ? suppliedApp
    : resolve(workspace, suppliedApp)
  : join(workspace, '.cache', 'desktop');
const screenshotPath = join(workspace, '.cache', 'tree.png');
const suppliedRuntime = process.argv[2] || process.env.CANOPY_ELECTRON_PATH;
const executablePath = suppliedRuntime
  ? isAbsolute(suppliedRuntime)
    ? suppliedRuntime
    : resolve(workspace, suppliedRuntime)
  : require('electron');
const userData = await mkdtemp(join(tmpdir(), 'canopy-smoke-'));
const env = {
  ...process.env,
  CANOPY_USER_DATA: userData,
  CANOPY_SMOKE_PREVIEW_FAILURE: '1',
};
delete env.ELECTRON_RUN_AS_NODE;
const modifier = process.platform === 'darwin' ? 'Meta' : 'Control';
const paletteShortcut =
  process.platform === 'darwin' ? 'Meta+Shift+K' : 'Control+Shift+K';
const paletteShortcutLabel =
  process.platform === 'darwin' ? '⌘⇧K' : 'Ctrl + Shift + K';

let app;
let page;
const pageErrors = [];
const recentOutput = [];
let smokeFailure;
let cleanupFailure;
async function auditOrdinalTabs(page, modifier) {
  const tabs = page.getByRole('tab');
  const roots = await tabs.locator('.tab-label b').allTextContents();
  expect(roots).toContain('CAN-100');
  expect(roots).toContain('CAN-200');
  expect(roots.length).toBeLessThan(9);
  for (const [shortcut, index] of [
    [1, 0],
    [9, 0],
    [2, 1],
  ]) {
    await page.keyboard.press(`${modifier}+${shortcut}`);
    await expect(tabs.locator('.tab-label b')).toHaveText(roots);
    await expect(tabs.nth(index)).toHaveAttribute('aria-selected', 'true');
    await expect(
      page.getByRole('tree', {
        name: `${roots[index]} issue tree`,
        exact: true,
      }),
    ).toBeVisible();
    await expect(page.locator('.issue-preview')).toHaveCount(0);
  }
}

async function retainAuditTabs(page) {
  const labels = page.getByRole('tab').locator('.tab-label b');
  const roots = await labels.allTextContents();
  expect(roots.filter((root) => root === 'CAN-100')).toHaveLength(1);
  expect(roots.filter((root) => root === 'CAN-200')).toHaveLength(1);
  // Earlier subtree navigation can retain an incidental root. The close/reopen
  // and reorder audit below explicitly starts with its two known roots.
  for (const root of roots.filter(
    (root) => !['CAN-100', 'CAN-200'].includes(root),
  ))
    await page
      .getByRole('button', { name: `Close ${root}`, exact: true })
      .click();
  await expect(labels).toHaveText(
    roots.filter((root) => ['CAN-100', 'CAN-200'].includes(root)),
  );
  await expect(page.getByRole('tab')).toHaveCount(2);
}

async function waitForSavedWorkspace(check) {
  await expect
    .poll(
      async () => {
        const saved = JSON.parse(
          await readFile(join(userData, 'workspace.json'), 'utf8'),
        );
        return check(saved);
      },
      { intervals: [25, 50, 100] },
    )
    .toBe(true);
}

function recordOutput(source, message) {
  recentOutput.push({
    time: new Date().toISOString(),
    source,
    message: String(message).slice(-2000),
  });
  if (recentOutput.length > 80) recentOutput.shift();
}
async function captureFailure(error) {
  const directory = join(workspace, '.cache', 'smoke-failure');
  await mkdir(directory, { recursive: true });
  const diagnostics = {
    error: error?.stack ?? String(error),
    platform: process.platform,
    arch: process.arch,
    node: process.version,
    commit: process.env.GITHUB_SHA,
    pageErrors: pageErrors.map((error) => error.stack ?? String(error)),
    recentOutput,
  };
  if (page && !page.isClosed()) {
    let timeout;
    try {
      diagnostics.window = await Promise.race([
        page.evaluate(() => ({
          url: location.href,
          title: document.title,
          alerts: [...document.querySelectorAll('[role="alert"]')].map(
            (element) => element.innerText,
          ),
          selectedTabs: [
            ...document.querySelectorAll('[role="tab"][aria-selected="true"]'),
          ].map((element) => element.innerText),
          focusedElement: document.activeElement?.outerHTML.slice(0, 1000),
          visibleText: document.body.innerText.slice(0, 16000),
        })),
        new Promise((_, reject) => {
          timeout = setTimeout(
            () => reject(new Error('Window diagnostics timed out')),
            3000,
          );
        }),
      ]);
    } catch (error) {
      diagnostics.windowError = String(error);
    } finally {
      clearTimeout(timeout);
    }
    try {
      await page.screenshot({
        path: join(directory, 'window.png'),
        timeout: 3000,
      });
    } catch (error) {
      diagnostics.screenshotError = String(error);
    }
  }
  await writeFile(
    join(directory, 'failure.json'),
    JSON.stringify(diagnostics, null, 2),
  );
  console.error(
    'Smoke failure diagnostics:',
    JSON.stringify(diagnostics, null, 2),
  );
  console.error(`Smoke failure artifacts: ${directory}`);
}

async function launch(production = false, fixtureEnv = {}) {
  app = await electron.launch({
    executablePath,
    args: [production ? join(appPath, 'dist/main.cjs') : appPath],
    env: { ...env, ...fixtureEnv },
  });
  recordOutput('launch', production ? 'production' : 'demo');
  app
    .process()
    .stderr?.on('data', (chunk) => recordOutput('main stderr', chunk));
  app
    .process()
    .stdout?.on('data', (chunk) => recordOutput('main stdout', chunk));
  page = await app.firstWindow();
  page.on('console', (message) =>
    recordOutput(`renderer ${message.type()}`, message.text()),
  );
  page.on('pageerror', (error) => pageErrors.push(error));
  await expect(page.getByText('Opening Canopy Electron…')).toBeHidden({
    timeout: 20_000,
  });
  await expect(
    page.getByRole('complementary', { name: 'Canopy Electron sidebar' }),
  ).toBeVisible();
}

async function close() {
  if (!app) return;
  if (smokeFailure) {
    // Failed fixtures may retain a crashed/hung renderer or a native close
    // warning. Preserve the assertion failure and terminate only this launch.
    const process = app.process();
    if (process.exitCode === null && process.signalCode === null)
      process.kill('SIGKILL');
    await expect
      .poll(() => process.exitCode !== null || process.signalCode !== null, {
        timeout: 5000,
      })
      .toBe(true);
  } else await app.close();
  app = undefined;
  page = undefined;
}

async function windowGeometry() {
  return app.evaluate(({ BrowserWindow, screen }) => {
    const window = BrowserWindow.getAllWindows()[0];
    return {
      bounds: window.getBounds(),
      normalBounds: window.getNormalBounds(),
      maximized: window.isMaximized(),
      displays: screen
        .getAllDisplays()
        .map(({ id, bounds, workArea, scaleFactor }) => ({
          id,
          bounds,
          workArea,
          scaleFactor,
        })),
    };
  });
}

async function resizeWindow(height) {
  await app.evaluate(({ BrowserWindow, screen }, requestedHeight) => {
    const window = BrowserWindow.getAllWindows()[0];
    const area = screen.getDisplayMatching(window.getBounds()).workArea;
    const width = Math.min(1100, area.width);
    const height = Math.min(Math.max(600, requestedHeight), area.height);
    window.setMinimumSize(
      Math.min(920, area.width),
      Math.min(600, area.height),
    );
    // CI desktops can be narrower than the preferred test window. Keep the
    // saved bounds on screen so restart tests exact restoration, not clamping.
    window.setBounds({
      x: area.x + Math.floor((area.width - width) / 2),
      y: area.y + Math.floor((area.height - height) / 2),
      width,
      height,
    });
  }, height);
  await expect
    .poll(() => page.evaluate(() => window.innerHeight))
    .toBeLessThanOrEqual(height);
}

async function setScrollbars(mode) {
  await page.evaluate((mode) => {
    let style = document.getElementById('smoke-scrollbars');
    if (!style) {
      style = document.createElement('style');
      style.id = 'smoke-scrollbars';
      document.head.append(style);
    }
    style.textContent = `.tree-scroll { scrollbar-width: ${mode}; }`;
  }, mode);
}

async function scrollGeometry() {
  return page.locator('.tree-scroll').evaluate((element) => {
    const offset = element.scrollTop;
    // Read Chromium's actual limit; scrollHeight/clientHeight round CSS pixels.
    element.scrollTop = 1e9;
    const maximum = element.scrollTop;
    element.scrollTop = offset;
    return {
      offset,
      maximum,
      scrollHeight: element.scrollHeight,
      clientHeight: element.clientHeight,
      viewportHeight: element.getBoundingClientRect().height,
      windowHeight: innerHeight,
      scale: devicePixelRatio,
      errorHeight:
        document.querySelector('.error-banner')?.getBoundingClientRect()
          .height ?? 0,
    };
  });
}

async function changeReading(label, value) {
  const viewWasOpen = await page.locator('.view-settings[open]').count();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByLabel(label, { exact: true }).selectOption(value);
  await page.getByRole('button', { name: 'Done', exact: true }).click();
  if (viewWasOpen) await page.locator('.view-settings > summary').click();
}
async function expectReading(label, value) {
  const viewWasOpen = await page.locator('.view-settings[open]').count();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.getByLabel(label, { exact: true })).toHaveValue(value);
  await page.getByRole('button', { name: 'Done', exact: true }).click();
  if (viewWasOpen) await page.locator('.view-settings > summary').click();
}
async function auditSettingsKeyboard() {
  const trigger = page.getByRole('button', { name: 'Settings', exact: true });
  const settings = page.getByRole('dialog', { name: 'Settings', exact: true });
  const open = async () => {
    await trigger.focus();
    await trigger.press('Enter');
    await expect(
      settings.getByRole('button', { name: 'Close dialog' }),
    ).toBeFocused();
  };
  await open();
  const controls = settings.locator(
    'button:not(:disabled), select:not(:disabled), input:not(:disabled)',
  );
  const count = await controls.count();
  await page.keyboard.press('Shift+Tab');
  await expect(
    settings.getByRole('button', { name: 'Done', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(controls.first()).toBeFocused();
  for (let index = 1; index <= count; index++) {
    await page.keyboard.press('Tab');
    await expect(controls.nth(index % count)).toBeFocused();
  }
  await page.keyboard.press('Escape');
  await expect(settings).toHaveCount(0);
  await expect(trigger).toBeFocused();
  await open();
  await settings.getByRole('button', { name: 'Close dialog' }).press('Enter');
  await expect(trigger).toBeFocused();
  await open();
  await settings.getByRole('button', { name: 'Done', exact: true }).click();
  await expect(trigger).toBeFocused();
  await open();
  await page.locator('.dialog-backdrop').click({ position: { x: 3, y: 3 } });
  await expect(trigger).toBeFocused();
  for (const [link, title] of [
    ['Appearance', 'Appearance'],
    ['Keyboard shortcuts', 'Keyboard shortcuts'],
    ['Connection setup', 'Connect Jira'],
  ]) {
    await open();
    await settings.getByRole('button', { name: link, exact: true }).click();
    const destination = page.getByRole('dialog', { name: title, exact: true });
    await expect(destination).toBeVisible();
    await expect
      .poll(() =>
        destination.evaluate((panel) => panel.contains(document.activeElement)),
      )
      .toBe(true);
    await expect(trigger).not.toBeFocused();
    await page.keyboard.press('Escape');
    await expect(destination).toHaveCount(0);
    await expect(trigger).toBeFocused();
  }
  console.log(
    'Settings keyboard checks passed: initial focus, Tab/Shift+Tab containment, close restoration, and destination focus.',
  );
}
async function auditTypography() {
  const evidence = join(workspace, '.cache', 'typography');
  await mkdir(evidence, { recursive: true });
  await launch(true);
  await expectReading('Text size', 'medium');
  await expectReading('Row spacing', 'comfortable');
  await close();
  const persisted = {
    tabs: [
      {
        id: 'sample',
        connectionId: 'demo',
        rootKey: 'CAN-100',
        expanded: ['CAN-100'],
        hideDone: false,
        scrollTop: 0,
      },
    ],
    activeTabId: 'sample',
    shortcuts: {},
    theme: 'light',
    sidebarCollapsed: false,
  };
  await writeFile(join(userData, 'workspace.json'), JSON.stringify(persisted));
  await launch();
  await expectReading('Row spacing', 'compact');
  await expect(page.locator('.issue-row').first()).toHaveCSS(
    'min-height',
    '30px',
  );
  await app.evaluate(async () => {
    await globalThis.canopySmoke.update('CAN-101', {
      summary:
        'Readable workspace — 日本語の課題 · العربية · Français · 한국어 · A long title with enough detail to exercise truncation and keep its actions reachable',
    });
  });
  await page.reload();
  await expect(page.locator('.issue-tree')).toBeVisible();
  const measurements = [];
  for (const textSize of ['small', 'medium', 'large']) {
    for (const spacing of ['compact', 'comfortable']) {
      await changeReading('Text size', textSize);
      await changeReading('Row spacing', spacing);
      await expect(page.locator('.issue-tree')).toHaveCSS(
        'font-size',
        `${{ small: 11, medium: 13, large: 15 }[textSize]}px`,
      );
      await expect(page.locator('.issue-row').first()).toHaveCSS(
        'min-height',
        spacing === 'compact' ? '30px' : '40px',
      );
      measurements.push(
        await page.locator('.issue-tree').evaluate(
          (tree, reading) => ({
            ...reading,
            fontFamily: getComputedStyle(tree).fontFamily,
            fontSize: getComputedStyle(tree).fontSize,
            rowHeight: getComputedStyle(tree.querySelector('.issue-row'))
              .height,
            text: tree.textContent,
          }),
          { textSize, spacing },
        ),
      );
      await page.screenshot({
        path: join(evidence, `${textSize}-${spacing}.png`),
      });
    }
  }
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByLabel('Row spacing', { exact: true }).focus();
  await page.screenshot({ path: join(evidence, 'settings-focus.png') });
  const session = await page.context().newCDPSession(page);
  try {
    await session.send('DOM.enable');
    await session.send('CSS.enable');
    const { root } = await session.send('DOM.getDocument');
    const fonts = [];
    for (const selector of [
      '.dialog > header h2',
      '.settings-content legend',
      '.settings-content select',
      '[data-tree-key="CAN-101"] .summary',
    ]) {
      const { nodeId } = await session.send('DOM.querySelector', {
        nodeId: root.nodeId,
        selector,
      });
      expect(nodeId, selector).toBeGreaterThan(0);
      const rendered = await session.send('CSS.getPlatformFontsForNode', {
        nodeId,
      });
      fonts.push({ selector, ...rendered });
      expect(
        rendered.fonts.some((font) => font.glyphCount > 0),
        selector,
      ).toBe(true);
      expect(
        rendered.fonts.some((font) => font.isCustomFont),
        selector,
      ).toBe(false);
      if (process.platform === 'darwin')
        expect(
          rendered.fonts.some((font) => /SF|AppleSystem/.test(font.familyName)),
          selector,
        ).toBe(true);
    }
    const controls = await page
      .getByLabel('Row spacing', { exact: true })
      .evaluate((control) => ({
        fontFamily: getComputedStyle(control).fontFamily,
        fontSize: getComputedStyle(control).fontSize,
        focusOutline: getComputedStyle(control).outline,
      }));
    expect(controls.fontFamily).toContain('system-ui');
    expect(controls.focusOutline).toContain('solid');
    await writeFile(
      join(evidence, 'measurements.json'),
      JSON.stringify(
        {
          platform: process.platform,
          arch: process.arch,
          measurements,
          fonts,
          controls,
        },
        null,
        2,
      ),
    );
  } finally {
    await session.detach();
  }
  await page.getByRole('button', { name: 'Done', exact: true }).click();
  await waitForSavedWorkspace(
    (saved) =>
      saved.reading?.textSize === 'large' &&
      saved.reading.spacing === 'comfortable',
  );
  await close();
  await launch();
  await expectReading('Text size', 'large');
  await expectReading('Row spacing', 'comfortable');
  console.log(
    'Typography Electron checks passed: fresh startup, implicit legacy Compact, all six reading combinations, multilingual content, native platform fonts, focus, and relaunch persistence.',
  );
}

async function auditReadingMigration() {
  const rootView = {
    columns: ['issue', 'priority', 'assignee', 'status'],
    widths: { issue: 480, priority: 104, assignee: 165, status: 128 },
    sort: { column: 'rank', direction: 'asc' },
    hideDone: true,
    filters: {},
    assumeMatchingStatusTransitions: true,
    textSize: 'small',
    spacing: 'compact',
  };
  const tabs = ['CAN-100', 'CAN-200'].map((rootKey) => ({
    id: rootKey,
    connectionId: 'demo',
    rootKey,
    expanded: [rootKey],
    hideDone: true,
    scrollTop: 0,
    view: rootView,
  }));
  await writeFile(
    join(userData, 'workspace.json'),
    JSON.stringify({
      tabs,
      activeTabId: 'CAN-200',
      closedTabs: [{ ...tabs[0], id: 'closed' }],
      theme: 'dark',
      sidebarCollapsed: false,
      shortcuts: {},
      rootViews: {
        '["demo","CAN-100"]': rootView,
        '["demo","CAN-200"]': {
          ...rootView,
          textSize: 'large',
          spacing: 'comfortable',
          columns: ['issue', 'status'],
          hideDone: false,
        },
      },
      viewDefaults: { demo: { ...rootView, textSize: 'medium' } },
    }),
  );
  await launch();
  await auditSettingsKeyboard();
  await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
  await expect(page.locator('.issue-row').first()).toHaveCSS(
    'min-height',
    '40px',
  );
  await expectReading('Text size', 'large');
  await expectReading('Row spacing', 'comfortable');
  await page.getByRole('tab', { name: /CAN-100/ }).click();
  await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
  await expect(page.locator('.issue-row').first()).toHaveCSS(
    'min-height',
    '40px',
  );
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  // Changing reading updates the tree behind the open dialog without Save.
  await page.getByLabel('Text size', { exact: true }).selectOption('small');
  await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '11px');
  await page.getByLabel('Row spacing', { exact: true }).selectOption('compact');
  await expect(page.locator('.issue-row').first()).toHaveCSS(
    'min-height',
    '30px',
  );
  await page.getByRole('button', { name: 'Appearance', exact: true }).click();
  const appearance = page.getByRole('dialog', { name: 'Appearance' });
  await appearance.getByRole('radio', { name: 'Ocean' }).check();
  await appearance.getByRole('button', { name: 'Reset appearance' }).click();
  await expect(appearance.getByRole('radio', { name: 'System' })).toBeChecked();
  await expect(
    appearance.getByRole('radio', { name: 'Default', exact: true }),
  ).toBeChecked();
  await appearance.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expectReading('Text size', 'small');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('button', { name: 'Keyboard shortcuts', exact: true })
    .click();
  const keyboard = page.getByRole('dialog', { name: 'Keyboard shortcuts' });
  await expect(keyboard).toBeVisible();
  await keyboard.getByRole('button', { name: 'Restore defaults' }).click();
  await keyboard.getByRole('button', { name: 'Cancel' }).click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('button', { name: 'Connection setup', exact: true })
    .click();
  await expect(
    page.getByRole('dialog', { name: 'Connect Jira' }),
  ).toBeVisible();
  await page.keyboard.press('Escape');
  await page.getByRole('tab', { name: /CAN-200/ }).click();
  await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '11px');
  await page.locator('.view-settings > summary').click();
  await page
    .getByRole('button', { name: 'Reset this root to default' })
    .click();
  await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '11px');
  await expect(
    page.getByRole('checkbox', { name: 'Hide done', exact: true }),
  ).toBeChecked();
  await page.locator('.view-settings > summary').click();
  await waitForSavedWorkspace(
    (saved) =>
      saved.reading?.textSize === 'small' &&
      saved.reading.spacing === 'compact' &&
      !Object.hasOwn(saved.rootViews, JSON.stringify(['demo', 'CAN-200'])) &&
      saved.tabs.some(
        (tab) =>
          tab.id === saved.activeTabId &&
          tab.rootKey === 'CAN-200' &&
          tab.hideDone,
      ),
  );
  const persisted = JSON.parse(
    await readFile(join(userData, 'workspace.json'), 'utf8'),
  );
  expect(persisted.reading).toEqual({ textSize: 'small', spacing: 'compact' });
  for (const view of [
    ...persisted.tabs.map((tab) => tab.view),
    ...persisted.closedTabs.map((tab) => tab.view),
    ...Object.values(persisted.rootViews),
    ...Object.values(persisted.viewDefaults),
  ]) {
    expect(view).not.toHaveProperty('textSize');
    expect(view).not.toHaveProperty('spacing');
  }
  // The save IPC rejects malformed enums and retains the last valid workspace.
  for (const reading of [
    { textSize: ['small'], spacing: 'compact' },
    { textSize: 'large', spacing: ['compact'] },
    { textSize: { toString: null }, spacing: 'compact' },
    { textSize: 'small', spacing: { toString: null } },
  ]) {
    const error = await page.evaluate(
      async ({ saved, reading }) => {
        try {
          await window.canopy.saveWorkspace({ ...saved, reading });
          return null;
        } catch (error) {
          return String(error);
        }
      },
      { saved: persisted, reading },
    );
    expect(error).toContain('Invalid reading settings.');
    expect(
      JSON.parse(await readFile(join(userData, 'workspace.json'), 'utf8')),
    ).toEqual(persisted);
  }
  await close();
  await launch();
  await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '11px');
  await expect(page.locator('.issue-row').first()).toHaveCSS(
    'min-height',
    '30px',
  );
  await expectReading('Text size', 'small');
  await close();
  await rm(join(userData, 'workspace.json'));
  console.log(
    'Reading migration/Settings check passed: active preference, immediate updates, scoped resets, destinations, legacy-copy removal, and relaunch.',
  );
}
async function auditGlobalReading() {
  await page.getByRole('button', { name: 'Create saved view' }).click();
  const saved = page.getByRole('region', { name: 'New view saved view' });
  await saved.locator('.saved-view-settings > summary').click();
  await saved
    .getByRole('checkbox', { name: /All configured roots on/ })
    .check();
  const result = saved.locator('.saved-view-choice').first();
  await expect(result).toBeVisible();
  await changeReading('Text size', 'small');
  await changeReading('Row spacing', 'compact');
  await expect(result).toHaveCSS('font-size', '11px');
  await expect(result).toHaveCSS('padding-top', '4px');
  await changeReading('Row spacing', 'comfortable');
  await expect(result).toHaveCSS('padding-top', '9px');
  await page.getByRole('tab', { name: /CAN-200/ }).click();
  await page.getByLabel('Filter assignee').selectOption('');
  await page.getByLabel('Filter status').selectOption('');
  await page.getByLabel('Filter priority').selectOption('');
  await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '11px');
  await expect(page.locator('.issue-row').first()).toHaveCSS(
    'min-height',
    '40px',
  );
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('button', {
      name: 'Reset reading to Medium / Comfortable',
      exact: true,
    })
    .click();
  await page.getByRole('button', { name: 'Done', exact: true }).click();
  await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '13px');
  await expect(page.locator('.issue-row').first()).toHaveCSS(
    'min-height',
    '40px',
  );
  await page
    .getByRole('button', { name: 'Saved view: New view', exact: true })
    .click();
  await expect(result).toHaveCSS('font-size', '13px');
  await expect(result).toHaveCSS('padding-top', '9px');
  await waitForSavedWorkspace(
    (saved) =>
      saved.reading?.textSize === 'medium' &&
      saved.reading.spacing === 'comfortable' &&
      saved.savedViews.some(
        (view) =>
          view.id === saved.activeSavedViewId &&
          view.name === 'New view' &&
          view.connectionIds.includes('demo'),
      ),
  );
  await close();
  await launch();
  await expect(
    page
      .getByRole('region', { name: 'New view saved view', exact: true })
      .locator('.saved-view-choice')
      .first(),
  ).toHaveCSS('font-size', '13px');
  await expectReading('Text size', 'medium');
  await expectReading('Row spacing', 'comfortable');
  await page.getByRole('tab', { name: /CAN-100/ }).click();
  await changeReading('Text size', 'large');
  await changeReading('Row spacing', 'comfortable');
  console.log(
    'Global reading check passed: saved-view font/spacing, tab propagation, reading reset, and relaunch.',
  );
}
async function auditAppearance() {
  const root = page.locator('html');
  await expect(root).toHaveAttribute('data-palette', 'default');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Appearance', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Appearance' });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole('radio', { name: 'Dark' })).toBeFocused();
  await dialog.getByRole('radio', { name: 'Ocean' }).check();
  await page.keyboard.press(`${modifier}+/`);
  await expect(
    page.getByRole('dialog', { name: 'Keyboard shortcuts' }),
  ).toBeVisible();
  await expect(root).toHaveAttribute('data-palette', 'default');
  await page
    .getByRole('dialog', { name: 'Keyboard shortcuts' })
    .getByRole('button', { name: 'Cancel' })
    .click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Appearance', exact: true }).click();
  for (const palette of ['Default', 'Ocean', 'Forest']) {
    await dialog.getByRole('radio', { name: palette }).check();
    for (const mode of ['Light', 'Dark']) {
      await dialog.getByRole('radio', { name: mode }).check();
      await expect(root).toHaveAttribute('data-palette', palette.toLowerCase());
      await expect(root).toHaveAttribute('data-theme', mode.toLowerCase());
      const contrast = await page.evaluate(() => {
        const style = getComputedStyle(document.documentElement);
        const token = (name) => style.getPropertyValue(`--${name}`).trim();
        const rgb = (value) => {
          const match = value.match(/^#([0-9a-f]{6})$/i);
          if (!match) throw new Error(`Unexpected color: ${value}`);
          return [0, 2, 4].map((offset) =>
            parseInt(match[1].slice(offset, offset + 2), 16),
          );
        };
        const luminance = (value) =>
          rgb(value)
            .map((component) => component / 255)
            .map((component) =>
              component <= 0.04045
                ? component / 12.92
                : ((component + 0.055) / 1.055) ** 2.4,
            )
            .reduce(
              (sum, component, index) =>
                sum + component * [0.2126, 0.7152, 0.0722][index],
              0,
            );
        const ratio = (left, right) => {
          const values = [luminance(left), luminance(right)].sort(
            (a, b) => b - a,
          );
          return (values[0] + 0.05) / (values[1] + 0.05);
        };
        return {
          text: Math.min(
            ...['bg', 'panel', 'panel-raised', 'selected'].map((surface) =>
              ratio(token('text'), token(surface)),
            ),
          ),
          muted: Math.min(
            ...['bg', 'panel', 'panel-raised'].map((surface) =>
              ratio(token('muted'), token(surface)),
            ),
          ),
          accent: ratio(token('accent'), token('bg')),
          focus: Math.min(
            ...['bg', 'panel-raised', 'selected'].map((surface) =>
              ratio(token('selected-border'), token(surface)),
            ),
          ),
          badge: Math.min(
            ...[
              '#2563a6',
              '#b45309',
              '#8749a8',
              '#be3a52',
              '#087f5b',
              '#687181',
            ].map((background) => ratio('#ffffff', background)),
          ),
        };
      });
      expect(contrast.text, `${palette} ${mode} text`).toBeGreaterThanOrEqual(
        4.5,
      );
      expect(
        contrast.muted,
        `${palette} ${mode} muted text`,
      ).toBeGreaterThanOrEqual(4.5);
      expect(
        contrast.accent,
        `${palette} ${mode} accent text`,
      ).toBeGreaterThanOrEqual(4.5);
      expect(contrast.focus, `${palette} ${mode} focus`).toBeGreaterThanOrEqual(
        3,
      );
      expect(
        contrast.badge,
        `${palette} ${mode} status badge`,
      ).toBeGreaterThanOrEqual(4.5);
    }
    await dialog.getByRole('radio', { name: 'System' }).check();
    await page.emulateMedia({ colorScheme: 'light' });
    const light = await root.evaluate((element) =>
      getComputedStyle(element).getPropertyValue('--bg'),
    );
    await page.emulateMedia({ colorScheme: 'dark' });
    const dark = await root.evaluate((element) =>
      getComputedStyle(element).getPropertyValue('--bg'),
    );
    expect(light).not.toBe(dark);
  }
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(root).toHaveAttribute('data-palette', 'default');
  await expect(root).toHaveAttribute('data-theme', 'dark');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Appearance', exact: true }).click();
  await dialog.getByRole('radio', { name: 'Forest' }).check();
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(root).toHaveAttribute('data-palette', 'forest');
  expect(
    await page.evaluate(
      async () => (await window.canopy.loadWorkspace())?.palette,
    ),
  ).toBe('forest');
  await close();
  await launch(true);
  await expect(page.locator('html')).toHaveAttribute('data-palette', 'forest');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
}

async function auditAppearanceSaveFailure() {
  const root = page.locator('html');
  const originalPalette = await root.getAttribute('data-palette');
  const targetPalette = originalPalette === 'forest' ? 'Ocean' : 'Forest';
  await app.evaluate(({ ipcMain }, target) => {
    const channel = 'canopy:saveWorkspace';
    const original = ipcMain._invokeHandlers.get(channel);
    if (!original) throw new Error('Workspace save handler is missing.');
    const audit = { original, release: null };
    globalThis.appearanceSaveFailure = audit;
    ipcMain.removeHandler(channel);
    ipcMain.handle(channel, (event, workspace) => {
      if (workspace.palette !== target) return original(event, workspace);
      return new Promise((_resolve, reject) => {
        audit.release = () =>
          reject(new Error('Injected appearance write failure'));
      });
    });
  }, targetPalette.toLowerCase());
  try {
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('button', { name: 'Appearance', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'Appearance' });
    await dialog.getByRole('radio', { name: targetPalette }).check();
    await dialog.getByRole('button', { name: 'Save' }).click();
    await expect
      .poll(() =>
        app.evaluate(() => !!globalThis.appearanceSaveFailure.release),
      )
      .toBe(true);
    await page.keyboard.press(`${modifier}+/`);
    await expect(dialog).toBeVisible();
    await expect(
      page.getByRole('dialog', { name: 'Keyboard shortcuts' }),
    ).toHaveCount(0);
    await app.evaluate(() => globalThis.appearanceSaveFailure.release());
    await expect(dialog.getByRole('alert')).toContainText(
      'Injected appearance write failure',
    );
    await expect(dialog).toBeVisible();
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(root).toHaveAttribute('data-palette', originalPalette);
  } finally {
    await app.evaluate(({ ipcMain }) => {
      const channel = 'canopy:saveWorkspace';
      const audit = globalThis.appearanceSaveFailure;
      audit.release?.();
      ipcMain.removeHandler(channel);
      ipcMain.handle(channel, audit.original);
      delete globalThis.appearanceSaveFailure;
    });
  }
}

async function auditAppearanceSaveOrdering() {
  await app.evaluate(({ ipcMain }) => {
    const channel = 'canopy:saveWorkspace';
    const original = ipcMain._invokeHandlers.get(channel);
    if (!original) throw new Error('Workspace save handler is missing.');
    const audit = { original, calls: [], release: null, pending: null };
    globalThis.appearanceSaveRace = audit;
    ipcMain.removeHandler(channel);
    ipcMain.handle(channel, (event, workspace) => {
      audit.calls.push(workspace);
      if (audit.calls.length !== 1) return original(event, workspace);
      return new Promise((resolve, reject) => {
        audit.release = () => {
          if (!audit.pending) {
            audit.pending = Promise.resolve().then(() =>
              original(event, workspace),
            );
            audit.pending.then(resolve, reject);
          }
          return audit.pending;
        };
      });
    });
  });
  try {
    const hideDone = page.getByRole('checkbox', { name: 'Hide done' });
    await hideDone.setChecked(!(await hideDone.isChecked()));
    await expect
      .poll(() =>
        app.evaluate(() => globalThis.appearanceSaveRace.calls.length),
      )
      .toBe(1);
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('button', { name: 'Appearance', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'Appearance' });
    await dialog.getByRole('radio', { name: 'Ocean' }).check();
    await dialog.getByRole('button', { name: 'Save' }).click();
    await expect(dialog.getByRole('button', { name: 'Save' })).toBeDisabled();
    await page.keyboard.press(`${modifier}+/`);
    await expect(dialog).toBeVisible();
    await expect(
      page.getByRole('dialog', { name: 'Keyboard shortcuts' }),
    ).toHaveCount(0);
    await page.waitForTimeout(250);
    expect(
      await app.evaluate(() => globalThis.appearanceSaveRace.calls.length),
    ).toBe(1);
    await app.evaluate(() => globalThis.appearanceSaveRace.release());
    await expect(dialog).toHaveCount(0);
    // An earlier workspace timer may flush a second default save before the
    // appearance save. The last persisted workspace must use the new palette.
    await expect
      .poll(() =>
        app.evaluate(() => globalThis.appearanceSaveRace.calls.at(-1)?.palette),
      )
      .toBe('ocean');
    await page.waitForTimeout(250);
    expect(
      await app.evaluate(
        () => globalThis.appearanceSaveRace.calls.at(-1)?.palette,
      ),
    ).toBe('ocean');
  } finally {
    await app.evaluate(async ({ ipcMain }) => {
      const channel = 'canopy:saveWorkspace';
      const audit = globalThis.appearanceSaveRace;
      try {
        await audit.release?.();
      } finally {
        ipcMain.removeHandler(channel);
        ipcMain.handle(channel, audit.original);
        delete globalThis.appearanceSaveRace;
      }
    });
  }
}

async function openIssue(key, expectTree = true) {
  await page.getByRole('button', { name: 'Open issue' }).first().click();
  const dialog = page.getByRole('dialog', { name: 'Open issue tree' });
  await expect(dialog).toBeVisible();
  await dialog
    .getByLabel('Issue key, uppercase project prefix, Jira URL, or summary')
    .fill(key);
  await dialog.getByRole('button', { name: 'Open tree' }).click();
  await expect(
    expectTree
      ? page.getByRole('tree', { name: `${key} issue tree` })
      : page.getByRole('heading', { name: 'No matching issues' }),
  ).toBeVisible();
}

function issue(key) {
  return page.locator(`[data-tree-key="${key}"]`);
}

async function expectIssueBefore(firstKey, secondKey) {
  await expect
    .poll(async () => {
      const [first, second] = await Promise.all([
        issue(firstKey).boundingBox(),
        issue(secondKey).boundingBox(),
      ]);
      return Boolean(first && second && first.y < second.y);
    })
    .toBe(true);
}

async function auditMutations() {
  const key = 'CAN-111';
  const input = () => page.getByLabel(`Summary for ${key}`);
  const summaryCell = () => issue(key).getByTitle(/Double-click to edit/);
  const fixture = (method, ...args) =>
    app.evaluate(
      (_electron, { method, args }) => globalThis.canopySmoke[method](...args),
      { method, args },
    );
  const hold = (id, operation = 'update', issueKey = key) =>
    fixture('hold', id, operation, issueKey);
  const started = (id) => expect.poll(() => fixture('started', id)).toBe(true);
  const release = (id, error) => fixture('release', id, error);
  const saved = (issueKey = key) =>
    expect(page.getByLabel(`Saving ${issueKey}`, { exact: true })).toHaveCount(
      0,
    );
  const edit = async (value) => {
    await summaryCell().press('Enter');
    await input().fill(value);
    await input().press('Enter');
  };
  const switchTab = (root) =>
    page.getByRole('tab', { name: new RegExp(root) }).click();
  const dismissError = async (text) => {
    await expect(page.getByRole('alert')).toContainText(text);
    await page
      .getByRole('alert')
      .getByRole('button', { name: 'Dismiss error', exact: true })
      .click();
  };
  const undo = async (name) => {
    const button = page.getByRole('button', { name, exact: true });
    await expect(button).toBeEnabled();
    await button.click();
  };
  const baseline = await summaryCell().innerText();
  await app.evaluate(() =>
    globalThis.canopySmoke.blockedTransitions.add('todo'),
  );
  await openIssue('CAN-110');
  await page.getByRole('checkbox', { name: 'Hide done' }).uncheck();

  // Pending and confirmed values propagate to another open tree immediately.
  await hold('summary');
  await edit('Optimistic across tabs');
  await started('summary');
  await expect(summaryCell()).toHaveText('Optimistic across tabs');
  await expect(page.getByLabel(`Saving ${key}`, { exact: true })).toBeVisible();
  await switchTab('CAN-100');
  await expect(summaryCell()).toHaveText('Optimistic across tabs');
  await expect(page.getByLabel(`Saving ${key}`, { exact: true })).toBeVisible();
  await release('summary');
  await saved();
  await undo(`Undo edit to ${key}`);
  await expect(summaryCell()).toHaveText(baseline);
  await switchTab('CAN-110');
  await expect(summaryCell()).toHaveText(baseline);

  // Every picker applies before the request resolves and rolls back on failure.
  await hold('priority');
  await issue(key).getByLabel(`Edit priority for ${key}`).press('Enter');
  await page.getByLabel('Choose value').selectOption({ label: 'Low' });
  await started('priority');
  await expect(issue(key).getByText('Low', { exact: true })).toBeVisible();
  await release('priority', 'Priority permission denied');
  await saved();
  await expect(issue(key).getByRole('alert')).toContainText(
    'This selection was rejected',
  );
  await issue(key).getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(issue(key).getByText('Highest', { exact: true })).toBeVisible();
  await dismissError('Priority permission denied');

  await hold('assignee');
  await issue(key).getByLabel(`Edit assignee for ${key}`).press('Enter');
  await page.getByLabel('Search assignees').press('ArrowDown');
  await expect(
    page.getByRole('button', { name: 'Assign to me', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(
    page.getByRole('button', { name: 'Unassigned', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('Enter');
  await started('assignee');
  await expect(
    issue(key).getByText('Unassigned', { exact: true }),
  ).toBeVisible();
  await release('assignee', 'Assignee permission denied');
  await saved();
  await expect(issue(key).getByRole('alert')).toContainText(
    'This selection was rejected',
  );
  await page.getByLabel('Search assignees').press('Escape');
  await expect(
    issue(key).getByText('Sam Rivera', { exact: true }),
  ).toBeVisible();
  await dismissError('Assignee permission denied');

  await hold('status');
  await issue(key).getByLabel(`Edit status for ${key}`).press('Enter');
  await expect(
    page.getByRole('menuitem', { name: 'To Do Requires fields', exact: true }),
  ).toBeDisabled();
  await expect(
    page.getByRole('menuitem', { name: 'In Progress', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(
    page.getByRole('menuitem', {
      name: `Open ${key} in Jira for To Do`,
      exact: true,
    }),
  ).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(
    page.getByRole('menuitem', { name: 'Done', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('Enter');
  await started('status');
  await expect(issue(key).getByText('Done', { exact: true })).toBeVisible();
  await release('status', 'Workflow changed');
  await saved();
  await expect(issue(key).getByRole('alert')).toContainText(
    'This selection was rejected',
  );
  await page.keyboard.press('Escape');
  await expect(
    issue(key).getByText('In Progress', { exact: true }),
  ).toBeVisible();
  await dismissError('Workflow changed');

  // Status undo revalidates the current reverse transition.
  await issue(key).getByLabel(`Edit status for ${key}`).press('Enter');
  await expect(
    page.getByRole('menuitem', { name: 'In Progress', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await saved();
  await expect(issue(key).getByText('Done', { exact: true })).toBeVisible();
  await undo(`Undo edit to ${key}`);
  await expect(
    issue(key).getByText('In Progress', { exact: true }),
  ).toBeVisible();

  // A rejection after navigating away must not install an invisible editor that blocks refresh.
  await hold('navigated-priority');
  await issue(key).getByLabel(`Edit priority for ${key}`).press('Enter');
  await page.getByLabel('Choose value').selectOption({ label: 'Low' });
  await started('navigated-priority');
  await switchTab('CAN-200');
  await release('navigated-priority', 'Navigated picker rejection');
  await saved();
  await dismissError('Navigated picker rejection');
  await hold('navigated-refresh', 'tree', 'CAN-200');
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await started('navigated-refresh');
  await release('navigated-refresh');
  await expect(page.getByText('Checking for changes')).toBeHidden();
  await switchTab('CAN-110');

  // A failed earlier write cannot erase a queued newer edit or its pending UI.
  await hold('first');
  await hold('second');
  await edit('First pending');
  await started('first');
  await edit('Newest pending');
  await expect(summaryCell()).toHaveText('Newest pending');
  await switchTab('CAN-100');
  await expect(summaryCell()).toHaveText('Newest pending');
  await release('first', 'First edit rejected');
  await started('second');
  await expect(summaryCell()).toHaveText('Newest pending');
  await expect(page.getByLabel(`Saving ${key}`, { exact: true })).toBeVisible();
  await dismissError('First edit rejected');
  await release('second');
  await saved();
  await expect(summaryCell()).toHaveText('Newest pending');

  // A response must not close a later active draft; focus refresh preserves it.
  await hold('under-draft');
  await edit('Confirmed under draft');
  await started('under-draft');
  await summaryCell().press('Enter');
  await input().fill('Unsaved active draft');
  await release('under-draft');
  await saved();
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(input()).toHaveValue('Unsaved active draft');
  await expect(input()).toBeFocused();
  await input().press('Escape');
  await expect(summaryCell()).toHaveText('Confirmed under draft');

  await hold('failed-under-draft');
  await edit('Will fail below draft');
  await started('failed-under-draft');
  await summaryCell().press('Enter');
  await input().fill('Draft survives failure');
  await release('failed-under-draft', 'Draft predecessor rejected');
  await saved();
  await expect(input()).toHaveValue('Draft survives failure');
  await expect(input()).toBeFocused();
  await input().press('Escape');
  await expect(summaryCell()).toHaveText('Confirmed under draft');
  await dismissError('Draft predecessor rejected');

  // An older refresh response cannot overwrite a mutation completed after it began.
  await expect(page.getByText('Checking for changes')).toBeHidden();
  await hold('stale-tree', 'tree', 'CAN-100');
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await started('stale-tree');
  await edit('Saved after refresh began');
  await saved();
  await release('stale-tree');
  await expect(page.getByText('Checking for changes')).toBeHidden();
  await expect(summaryCell()).toHaveText('Saved after refresh began');
  await switchTab('CAN-110');
  await expect(summaryCell()).toHaveText('Saved after refresh began');

  // An already-running refresh is also deferred when a draft opens afterward.
  await hold('draft-tree', 'tree', 'CAN-110');
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await started('draft-tree');
  await summaryCell().press('Enter');
  await input().fill('Draft above old refresh');
  await release('draft-tree');
  await expect(page.getByText('Checking for changes')).toBeHidden();
  await expect(input()).toHaveValue('Draft above old refresh');
  await expect(input()).toBeFocused();
  await input().press('Escape');

  // Row Enter, cell traversal in both directions, cancel, and native text undo.
  await issue(key).focus();
  await page.keyboard.press('Enter');
  await expect(input()).toBeFocused();
  await expect(issue(key)).toHaveAttribute('aria-selected', 'true');
  await input().press('Tab');
  await expect(page.getByLabel('Choose value')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByLabel('Search assignees')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(
    page.getByRole('menuitem', { name: 'In Progress', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(page.getByLabel('Search assignees')).toBeFocused();
  await page.keyboard.press('Escape');
  await summaryCell().press('Enter');
  await input().press('End');
  await input().pressSequentially('x');
  await input().press(`${modifier}+z`);
  await expect(input()).toHaveValue('Saved after refresh began');
  await input().press('Escape');
  await expect(summaryCell()).toHaveText('Saved after refresh began');

  // Tab crosses row boundaries and keeps the newly edited row in view.
  await issue('CAN-112').focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await expect(input()).toBeFocused();
  await expect(input()).toBeInViewport();
  await page.keyboard.press('Shift+Tab');
  await expect(
    issue('CAN-112').getByRole('menuitem', {
      name: 'In Progress',
      exact: true,
    }),
  ).toBeFocused();
  await page.keyboard.press('Escape');

  // Optimistic ranks roll back across tabs, and a successful rank has an inverse.
  await hold('rank-fail', 'rank');
  await page
    .getByRole('button', { name: /Reorder CAN-111/ })
    .press('Alt+ArrowUp');
  await started('rank-fail');
  await expectIssueBefore('CAN-111', 'CAN-112');
  await switchTab('CAN-100');
  await expectIssueBefore('CAN-111', 'CAN-112');
  await release('rank-fail', 'Rank permission denied');
  await saved();
  await expectIssueBefore('CAN-112', 'CAN-111');
  await dismissError('Rank permission denied');
  await page
    .getByRole('button', { name: /Reorder CAN-111/ })
    .press('Alt+ArrowUp');
  await saved();
  await expectIssueBefore('CAN-111', 'CAN-112');
  await undo(`Undo reorder of ${key}`);
  await expectIssueBefore('CAN-112', 'CAN-111');

  // Remote changes prevent undo from overwriting someone else's work.
  await edit('Local before remote');
  await saved();
  await fixture('remoteUpdate', key, { summary: 'Remote writer wins' });
  await undo(`Undo edit to ${key}`);
  await dismissError('The field changed in Jira');
  expect((await fixture('tree', key)).issues[0].summary).toBe(
    'Remote writer wins',
  );
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await expect(summaryCell()).toHaveText('Remote writer wins');
  await fixture('remoteUpdate', key, { summary: baseline });
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await expect(summaryCell()).toHaveText(baseline);
  console.log(
    'Optimistic mutation audit passed: pending, failures, rapid edits, overlapping trees/refreshes, keyboard pickers, and validated undo.',
  );
}

async function auditMutationViews() {
  const key = 'CAN-111';
  const fixture = (method, ...args) =>
    app.evaluate(
      (_electron, { method, args }) => globalThis.canopySmoke[method](...args),
      { method, args },
    );
  const hold = (id, operation = 'update', target = key) =>
    fixture('hold', id, operation, target);
  const started = (id) => expect.poll(() => fixture('started', id)).toBe(true);
  const release = (id, error) => fixture('release', id, error);
  const saved = () =>
    expect(page.getByLabel(`Saving ${key}`, { exact: true })).toHaveCount(0);
  const summary = () => issue(key).getByTitle(/Double-click to edit/);
  const input = () => page.getByLabel(`Summary for ${key}`);
  const view = async (fn) => {
    if (!(await page.getByRole('group', { name: 'Table view' }).isVisible()))
      await page.locator('.view-settings > summary').click();
    await fn();
    await page.locator('.view-settings > summary').click();
  };
  await openIssue('CAN-110');
  await page.getByLabel('Filter status').selectOption('');
  await page.getByLabel('Filter priority').selectOption('');
  await page.getByLabel('Filter assignee').selectOption('');
  await page
    .getByRole('checkbox', { name: 'Hide done', exact: true })
    .uncheck();
  await view(async () => {
    await page.getByLabel('Show Status column').check();
    await page.getByLabel('Show Assignee column').check();
    await page.getByLabel('Show Priority column').uncheck();
    while (await page.getByLabel('Move Status column left').isEnabled())
      await page.getByLabel('Move Status column left').click();
    await page.getByLabel('Sort by', { exact: true }).selectOption('issue');
  });
  await expectIssueBefore('CAN-111', 'CAN-112');
  await summary().press('Enter');
  await input().press('Tab');
  await expect(issue(key).getByRole('menuitem').first()).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByLabel('Search assignees')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByLabel('Summary for CAN-112')).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(page.getByLabel('Search assignees')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(page.getByLabel('Choose value')).toHaveCount(0);

  // A sorted row stays put while saving, and its newer draft survives settlement.
  const original = await summary().innerText();
  await hold('sorted-edit');
  await summary().press('Enter');
  await input().fill('ZZZ moves after its sibling');
  await input().press('Enter');
  await started('sorted-edit');
  await expectIssueBefore('CAN-111', 'CAN-112');
  await summary().press('Enter');
  await input().fill('Keep this draft');
  await release('sorted-edit');
  await saved();
  await expect(input()).toHaveValue('Keep this draft');
  await expect(input()).toBeFocused();
  await expectIssueBefore('CAN-111', 'CAN-112');
  await input().press('Escape');
  await expectIssueBefore('CAN-112', 'CAN-111');
  await fixture('remoteUpdate', key, { summary: original });
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await expect(summary()).toHaveText(original);

  // Matching filters and Hide done retain a pending issue and a later draft only.
  await page.getByLabel('Filter status').selectOption('progress');
  await page.getByRole('checkbox', { name: 'Hide done', exact: true }).check();
  await expect(issue('CAN-112')).toHaveCount(0);
  await hold('filtered-edit');
  await issue(key).getByLabel(`Edit status for ${key}`).click();
  await page.getByRole('menuitem', { name: 'Done', exact: true }).click();
  await started('filtered-edit');
  await expect(issue(key).getByText('Done', { exact: true })).toBeVisible();
  await summary().press('Enter');
  await input().fill('Draft in filtered row');
  await release('filtered-edit');
  await saved();
  await expect(input()).toHaveValue('Draft in filtered row');
  await expect(input()).toBeFocused();
  await expect(issue('CAN-112')).toHaveCount(0);
  await input().press('Escape');
  await expect(issue(key)).toHaveCount(0);
  await page.getByLabel('Filter status').selectOption('');
  await page
    .getByRole('checkbox', { name: 'Hide done', exact: true })
    .uncheck();
  await fixture('remoteUpdate', key, { transitionId: 'progress' });
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await expect(
    issue(key).getByText('In Progress', { exact: true }),
  ).toBeVisible();

  // Undo rank remains available while another display sort disables direct ranking.
  await view(async () =>
    page.getByLabel('Sort by', { exact: true }).selectOption('rank'),
  );
  await expectIssueBefore('CAN-112', 'CAN-111');
  await page
    .getByRole('button', { name: /Reorder CAN-111/ })
    .press('Alt+ArrowUp');
  await saved();
  await expectIssueBefore('CAN-111', 'CAN-112');
  await view(async () =>
    page.getByLabel('Sort by', { exact: true }).selectOption('issue'),
  );
  await expect(
    page.getByRole('button', { name: /Reorder CAN-111/ }),
  ).toBeDisabled();
  await page
    .getByRole('button', { name: `Undo reorder of ${key}`, exact: true })
    .click();
  await saved();
  await expect
    .poll(async () =>
      (await fixture('tree', 'CAN-110')).issues
        .filter((value) => value.parentKey === 'CAN-110')
        .map((value) => value.key),
    )
    .toEqual(['CAN-112', 'CAN-111']);
  await view(async () =>
    page.getByLabel('Sort by', { exact: true }).selectOption('rank'),
  );
  await page
    .getByRole('button', { name: /Reorder CAN-111/ })
    .press('Alt+ArrowUp');
  await saved();
  const rankCalls = await app.evaluate(
    () =>
      globalThis.canopySmoke.calls.filter((call) => call.operation === 'rank')
        .length,
  );
  await app.evaluate(() => {
    globalThis.canopySmoke.rankingState = 'unknown';
  });
  await page
    .getByRole('button', { name: `Undo reorder of ${key}`, exact: true })
    .click();
  await expect(page.getByRole('alert')).toContainText(
    'Ranking is no longer available',
  );
  expect(
    await app.evaluate(
      () =>
        globalThis.canopySmoke.calls.filter((call) => call.operation === 'rank')
          .length,
    ),
  ).toBe(rankCalls);
  await page
    .getByRole('alert')
    .getByRole('button', { name: 'Dismiss error', exact: true })
    .click();
  await app.evaluate(() => {
    globalThis.canopySmoke.rankingState = undefined;
  });

  // Closing and reopening a tab while both a write and older refresh are pending
  // must restore its view and ignore the old request's completion.
  await expect(page.getByText('Checking for changes')).toBeHidden();
  await hold('closed-tree', 'tree', 'CAN-110');
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await started('closed-tree');
  await hold('closed-write');
  await summary().press('Enter');
  await input().fill('Saved after reopening');
  await input().press('Enter');
  await started('closed-write');
  await page
    .getByRole('button', { name: 'Close CAN-110', exact: true })
    .click();
  await page.keyboard.press(`${modifier}+Shift+t`);
  await expect(
    page.getByRole('tree', { name: 'CAN-110 issue tree' }),
  ).toHaveCount(0);
  await hold('reopened-tree', 'tree', 'CAN-110');
  await release('closed-write');
  await started('reopened-tree');
  await expect(page.getByText('Checking for changes')).toBeVisible();
  await release('closed-tree');
  // The older generation cannot resurrect its snapshot or clear the new load.
  await expect(
    page.getByRole('tree', { name: 'CAN-110 issue tree' }),
  ).toHaveCount(0);
  await expect(page.getByText('Checking for changes')).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Refresh', exact: true }),
  ).toBeDisabled();
  await release('reopened-tree');
  await expect(
    page.getByRole('tree', { name: 'CAN-110 issue tree' }),
  ).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Sort by Priority', exact: true }),
  ).toHaveCount(0);
  await expect(summary()).toHaveText('Saved after reopening');
  await saved();
  await expect(page.getByText('Checking for changes')).toBeHidden();
  console.log(
    'Mutation/table/workspace integration passed: visible columns, sorted and filtered drafts, rank capability, and pending close/reopen.',
  );
}

async function auditSidebarSample() {
  await close();
  await rm(userData, { recursive: true, force: true });
  await mkdir(userData, { recursive: true });
  const sidebarTabs = ['CAN-100', 'CAN-200'].map((rootKey) => ({
    id: rootKey,
    connectionId: 'demo',
    rootKey,
    expanded: [rootKey],
    selectedKey: rootKey,
    hideDone: true,
    scrollTop: 0,
  }));
  const sidebarRoots = sidebarTabs.map(({ connectionId, rootKey }) => ({
    connectionId,
    rootKey,
  }));
  await writeFile(
    join(userData, 'workspace.json'),
    JSON.stringify({
      tabs: sidebarTabs,
      activeTabId: 'CAN-100',
      rootViews: {
        '["demo","CAN-100"]': JSON.parse(
          await readFile(
            new URL(
              '../tests/fixtures/sidebar-root-view.json',
              import.meta.url,
            ),
            'utf8',
          ),
        ),
      },
      pinnedRoots: sidebarRoots,
      recentRoots: sidebarRoots,
      savedViews: [
        {
          id: 'sidebar-sample',
          name: 'Sidebar sample',
          roots: sidebarRoots,
          connectionIds: [],
          filters: {
            assignee: 'any',
            statuses: [],
            priority: '',
            hideDone: true,
          },
          sort: { column: 'key', direction: 'asc' },
        },
      ],
      theme: 'system',
      sidebarCollapsed: false,
      shortcuts: {},
    }),
  );
  await launch();
  await auditSidebar(app, page, waitForSavedWorkspace);
}

try {
  await rm(join(workspace, '.cache', 'smoke-failure'), {
    recursive: true,
    force: true,
  });
  if (process.env.CANOPY_SMOKE_TYPOGRAPHY_ONLY === '1') {
    await auditTypography();
    expect(pageErrors, pageErrors.map(String).join('\n')).toEqual([]);
    await close();
    await rm(userData, { recursive: true, force: true });
    process.exit(0);
  }
  if (process.env.CANOPY_SMOKE_ACCESSIBILITY_ONLY === '1') {
    await launch();
    await auditAccessibility(
      app,
      page,
      join(workspace, '.cache', 'accessibility'),
    );
    expect(pageErrors, pageErrors.map(String).join('\n')).toEqual([]);
    await close();
    await rm(userData, { recursive: true, force: true });
    console.log(
      'Canopy observed accessibility barrier regressions passed. Native qualification remains separate.',
    );
    process.exit(0);
  }
  if (process.env.CANOPY_SMOKE_SIDEBAR_ONLY === '1') {
    await auditSidebarSample();
    expect(pageErrors, pageErrors.map(String).join('\n')).toEqual([]);
    await close();
    await rm(userData, { recursive: true, force: true });
    console.log(
      'Canopy sidebar Electron keyboard and accessibility checks passed.',
    );
    process.exit(0);
  }
  await auditReadingMigration();
  await launch();
  if (process.env.CANOPY_SMOKE_TEST_DIAGNOSTICS === '1') {
    await page.evaluate(() => {
      const alert = document.createElement('div');
      alert.setAttribute('role', 'alert');
      alert.textContent = 'Injected smoke diagnostic failure';
      document.body.append(alert);
      console.error('Injected renderer diagnostic');
    });
    throw new Error('Injected smoke diagnostic failure');
  }
  await expect(
    page.getByRole('heading', { name: 'See the whole tree.' }),
  ).toBeVisible();

  await app.evaluate(({ ipcMain }) => {
    ipcMain.removeHandler('canopy:currentUser');
    let calls = 0;
    ipcMain.handle('canopy:currentUser', () => {
      if (++calls === 1) throw new Error('Temporary identity failure');
      return { id: 'alex', name: 'Alex Morgan' };
    });
  });
  await openIssue('CAN-100');
  await expect(page.locator('.identity-hint')).toContainText(
    'Temporary identity failure',
  );
  await page
    .getByRole('button', { name: 'Edit assignee for CAN-100', exact: true })
    .click();
  await expect(
    page.getByRole('button', { name: 'Assign to me', exact: true }),
  ).toBeDisabled();
  await page.getByLabel('Search assignees').press('Escape');
  await page.getByRole('button', { name: 'Retry account lookup' }).click();
  await expect(
    page.getByRole('button', { name: 'Retry account lookup' }),
  ).toHaveCount(0);
  await expect(
    page.getByLabel('Filter assignee').locator('option[value="me"]'),
  ).toBeEnabled();
  const tree = page.getByRole('tree', { name: 'CAN-100 issue tree' });
  await expect(tree.getByRole('treeitem')).toHaveCount(4);
  await tree.getByRole('treeitem').nth(1).locator('.issue-row').click();
  await page.locator('.tree-view-menu summary').click();
  await page.getByRole('button', { name: 'Focus selected subtree' }).click();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await page
    .getByRole('button', { name: 'Saved view: Assigned to me' })
    .click();
  const savedList = page.getByRole('list', {
    name: 'Assigned to me results',
  });
  const savedOpen = savedList.getByRole('button', {
    name: 'Open CAN-100 in tree',
  });
  const savedRoot = savedOpen.locator('..');
  await expect(savedRoot).toContainText('Canopy demo · CAN-100');
  await savedOpen.press('Enter');
  await expect(
    tree.getByRole('treeitem', { name: /CAN-100:/ }),
  ).toHaveAttribute('aria-selected', 'true');
  await expect(
    page.getByRole('navigation', { name: 'Issue ancestry' }),
  ).not.toContainText('Focused subtree');
  await page
    .getByRole('button', { name: 'Saved view: Assigned to me' })
    .click();
  await page.getByRole('button', { name: 'Close CAN-100' }).click();
  await savedOpen.press('Enter');
  await expect(tree.getByRole('treeitem', { name: /CAN-100:/ })).toBeFocused();
  await page
    .getByRole('button', { name: 'Saved view: Assigned to me' })
    .click();
  await page.getByRole('button', { name: 'Close CAN-100' }).click();
  await page.keyboard.press(`${modifier}+Shift+t`);
  await expect(tree).toBeVisible();
  await auditPickers(app, page);
  await auditBulk(app, page, modifier);
  await auditSelfConnections(app, page);
  await page.getByRole('tab', { name: /CAN-100/ }).click();
  const rootSummary = 'A calmer place to get things done';
  const rootTitle = `CAN-100: ${rootSummary} · Canopy demo`;
  const rootTab = page.locator(`[role="tab"][title="${rootTitle}"]`);
  const rootSidebar = page
    .getByRole('navigation', { name: 'Active tabs', exact: true })
    .locator(`.side-tab[title="${rootTitle}"]`);
  await expect(rootSidebar).toHaveCount(1);
  await expect(rootSidebar.locator('small.root-context')).toHaveText(
    'Jira · Canopy demo',
  );
  for (const label of [rootTab, rootSidebar]) {
    await expect(label).toHaveAttribute('title', rootTitle);
    const subtitle = label.locator('small:not(.root-context)');
    await expect(subtitle).toHaveCount(1);
    await expect(subtitle).toHaveText(rootSummary);
    await expect(subtitle).toHaveCSS('text-overflow', 'ellipsis');
    await expect(subtitle).toHaveCSS('overflow-x', 'hidden');
    await expect(subtitle).toHaveCSS('white-space', 'nowrap');
    expect(
      await subtitle.evaluate((element) => {
        const previous = element.style.maxWidth;
        element.style.maxWidth = '80px';
        try {
          return element.scrollWidth > element.clientWidth;
        } finally {
          element.style.maxWidth = previous;
        }
      }),
    ).toBe(true);
  }

  await page.getByRole('button', { name: 'Expand', exact: true }).click();
  await expect(issue('CAN-108')).toBeVisible();
  await expect(issue('CAN-102')).toHaveCount(0);

  await page.getByRole('checkbox', { name: 'Hide done' }).uncheck();
  await expect(tree.getByRole('treeitem')).toHaveCount(15);
  await expect(issue('CAN-102')).toBeVisible();

  await page.getByRole('button', { name: 'Collapse', exact: true }).click();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await page.getByRole('button', { name: 'Expand', exact: true }).click();
  await expect(tree.getByRole('treeitem')).toHaveCount(15);

  await page.getByRole('button', { name: 'Next tasks' }).click();
  const nextTasks = page.getByRole('region', { name: 'Next tasks' });
  await expect(nextTasks).toBeVisible();
  await expect(
    nextTasks.getByRole('button', { name: 'Show CAN-102 in tree' }),
  ).toHaveCount(0);
  await nextTasks.getByLabel('Order next tasks by').selectOption('priority');
  await expect(nextTasks).toContainText('Jira priority');
  await nextTasks.getByRole('checkbox', { name: 'Assigned to me' }).check();
  await expect(
    nextTasks.getByRole('button', { name: 'Show CAN-108 in tree' }),
  ).toHaveCount(0);
  await nextTasks.getByRole('checkbox', { name: 'Assigned to me' }).uncheck();
  await nextTasks.getByRole('button', { name: 'Show CAN-108 in tree' }).click();
  await expect(issue('CAN-108')).toHaveAttribute('aria-selected', 'true');
  await page.getByRole('button', { name: 'Next tasks' }).click();

  expect(
    await app.evaluate(() => globalThis.canopyPreviewTest.requests),
  ).toEqual([]);

  // Preview leaves the tree mounted and keeps its selection, focus, and scroll.
  await app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows()[0].setSize(1240, 600),
  );
  await page.locator('.tree-scroll').evaluate((element) => {
    element.scrollTop = 120;
  });
  await issue('CAN-108').focus();
  const scrollBeforePreview = await page
    .locator('.tree-scroll')
    .evaluate((element) => element.scrollTop);
  expect(scrollBeforePreview).toBeGreaterThan(0);
  await page.keyboard.press('Space');
  const preview = page.getByRole('complementary', {
    name: 'Preview CAN-108',
    exact: true,
  });
  await expect(preview).toBeVisible();
  await preview.getByRole('button', { name: 'Copy key and summary' }).click();
  await expect
    .poll(() => app.evaluate(({ clipboard }) => clipboard.readText()))
    .toBe('CAN-108 Keep unfinished descendants visible');
  await expect(
    preview.getByText('Comments temporarily unavailable.'),
  ).toBeVisible();
  await expect(
    preview.getByText(
      'A completed parent can still contain work in progress.',
      { exact: false },
    ),
  ).toBeVisible();
  await preview.getByRole('button', { name: 'Retry', exact: true }).click();
  await expect(preview.getByText('Retrying comments…')).toBeVisible();
  await expect(
    preview.getByText(
      'A completed parent can still contain work in progress.',
      { exact: false },
    ),
  ).toBeVisible();
  await expect(
    preview.getByText(
      'The tree now retains the parent path while hiding completed sibling work.',
    ),
  ).toBeVisible();
  await preview
    .getByRole('button', { name: 'Inspect relationships', exact: true })
    .click();
  await expect(
    preview.getByText('CAN-108 blocks CAN-101', { exact: true }),
  ).toBeVisible();
  await expect(
    preview.getByText('CAN-108 is blocked by CAN-102', { exact: true }),
  ).toBeVisible();
  await expect(
    preview.getByRole('heading', { name: 'Issue relationships', exact: true }),
  ).toBeVisible();
  await expect(
    preview.getByText(/inaccessible issues may be omitted/),
  ).toBeVisible();
  await expect(tree.getByRole('treeitem')).toHaveCount(15);
  await expect(issue('CAN-200')).toHaveCount(0);
  await mkdir(join(workspace, '.cache'), { recursive: true });
  await page.screenshot({
    path: join(workspace, '.cache', 'preview.png'),
    fullPage: true,
  });
  await expect(issue('CAN-108')).toHaveAttribute('aria-selected', 'true');
  expect(
    await page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
  ).toBe(scrollBeforePreview);
  await preview
    .getByRole('button', { name: 'Preview CAN-200', exact: true })
    .click();
  await expect(
    page.getByRole('complementary', { name: 'Preview CAN-200', exact: true }),
  ).toBeVisible();
  // Selecting another row must discard the linked preview even when returning
  // to the row that originally opened it: A -> linked B -> C -> A.
  await issue('CAN-109').evaluate((row) => row.focus({ preventScroll: true }));
  await expect(page.locator('.issue-preview')).toHaveAttribute(
    'aria-label',
    'Preview CAN-109',
  );
  await issue('CAN-108').evaluate((row) => row.focus({ preventScroll: true }));
  await expect(preview).toBeVisible();
  await expect(issue('CAN-108')).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('Escape');
  await expect(issue('CAN-108')).toBeFocused();
  expect(
    await page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
  ).toBe(scrollBeforePreview);
  await page.keyboard.press('Space');
  await expect(preview).toBeVisible();
  await page.keyboard.press('ArrowDown');
  await expect(
    page.getByRole('complementary', { name: 'Preview CAN-109', exact: true }),
  ).toBeVisible();
  await page.keyboard.press('Shift+F10');
  const rowMenu = page.getByRole('menu', { name: 'Actions for CAN-109' });
  await expect(rowMenu).toBeVisible();
  const menuBounds = await rowMenu.boundingBox();
  expect(menuBounds.y + menuBounds.height).toBeLessThanOrEqual(
    await page.evaluate(() => window.innerHeight),
  );
  await page.keyboard.press('Escape');
  await expect(rowMenu).toBeHidden();
  await expect(
    page.getByRole('complementary', { name: 'Preview CAN-109', exact: true }),
  ).toBeVisible();
  await expect(issue('CAN-109')).toBeFocused();
  await page.keyboard.press('Shift+F10');
  await rowMenu
    .getByRole('menuitem', { name: 'Copy key', exact: true })
    .click();
  expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toBe(
    'CAN-109',
  );
  await page.keyboard.press('Shift+F10');
  await rowMenu
    .getByRole('menuitem', { name: 'Copy title', exact: true })
    .click();
  expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toBe(
    'Add linked issue references',
  );
  await page.keyboard.press('Shift+F10');
  await rowMenu
    .getByRole('menuitem', { name: 'Copy key and summary', exact: true })
    .click();
  expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toBe(
    'CAN-109 Add linked issue references',
  );
  await page.keyboard.press('Shift+F10');
  await rowMenu
    .getByRole('menuitem', { name: 'Copy link', exact: true })
    .click();
  expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toBe(
    'https://example.invalid/browse/CAN-109',
  );
  // All entry points expose the same menu and its keyboard navigation.
  await issue('CAN-109').locator('.summary').click({ button: 'right' });
  await expect(
    rowMenu.getByRole('menuitem', { name: 'Copy key', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('End');
  await expect(
    rowMenu.getByRole('menuitem', { name: 'Create child issue', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(
    rowMenu.getByRole('menuitem', { name: 'Copy key', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(
    rowMenu.getByRole('menuitem', { name: 'Create child issue', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Enter');
  await expect(page.locator('.error-banner')).toContainText(
    'Demo issues exist only in Canopy Electron.',
  );
  await expect(issue('CAN-109')).toBeFocused();
  await issue('CAN-109')
    .getByRole('button', { name: 'Actions for CAN-109', exact: true })
    .click();
  await expect(rowMenu).toBeVisible();
  const rowTrigger = issue('CAN-109').getByRole('button', {
    name: 'Actions for CAN-109',
    exact: true,
  });
  await expect(rowTrigger).toHaveAttribute('aria-expanded', 'true');
  await rowTrigger.locator('svg').click();
  await expect(rowMenu).toBeHidden();
  await expect(rowTrigger).toHaveAttribute('aria-expanded', 'false');
  await rowTrigger.press('Enter');
  await expect(rowMenu).toBeVisible();
  await rowTrigger.press('Space');
  await expect(rowMenu).toBeHidden();
  await rowTrigger.click();
  const otherTrigger = issue('CAN-108').getByRole('button', {
    name: 'Actions for CAN-108',
    exact: true,
  });
  await otherTrigger.click();
  await expect(
    page.getByRole('menu', { name: 'Actions for CAN-108' }),
  ).toBeVisible();
  await expect(rowMenu).toBeHidden();
  await expect(otherTrigger).toHaveAttribute('aria-expanded', 'true');
  await expect(rowTrigger).toHaveAttribute('aria-expanded', 'false');
  await rowTrigger.press('Enter');
  await expect(
    rowMenu.getByRole('menuitem', { name: 'Copy key', exact: true }),
  ).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(rowMenu).toBeHidden();
  await expect(rowTrigger).toBeFocused();
  await rowTrigger.press('Enter');
  await rowMenu
    .getByRole('menuitem', { name: 'Copy key', exact: true })
    .press('Escape');
  await expect(rowMenu).toBeHidden();
  await expect(rowTrigger).toBeFocused();
  const title = issue('CAN-109').locator('.summary');
  // Force truncation independently of platform fonts and window geometry.
  const previousMaxWidth = await title.evaluate((element) => {
    const previous = element.style.maxWidth;
    element.style.maxWidth = '80px';
    return previous;
  });
  await expect(title).toHaveCSS('text-overflow', 'ellipsis');
  await expect(title).toHaveCSS('overflow', 'hidden');
  await expect(title).toHaveCSS('white-space', 'nowrap');
  await expect(title).toHaveAttribute(
    'title',
    'Add linked issue references — Double-click to edit',
  );
  await expect(title).toHaveAccessibleName('Add linked issue references');
  await expect(issue('CAN-109')).toHaveAccessibleName(
    'CAN-109: Add linked issue references',
  );
  expect(
    await title.evaluate(
      (element) => element.scrollWidth > element.clientWidth,
    ),
  ).toBe(true);
  await title.evaluate((element, value) => {
    element.style.maxWidth = value;
  }, previousMaxWidth);

  const resize = page.getByRole('separator', { name: 'Resize issue preview' });
  await resize.focus();
  await page.keyboard.press('ArrowLeft');
  await expect(resize).toHaveAttribute('aria-valuenow', '440');
  const resizeBox = await resize.boundingBox();
  await page.mouse.move(resizeBox.x + 3, resizeBox.y + 30);
  await page.mouse.down();
  await page.mouse.move(resizeBox.x - 27, resizeBox.y + 30);
  await page.mouse.up();
  await expect(resize).toHaveAttribute('aria-valuenow', '470');
  await resize.focus();
  await page.keyboard.press('End');
  await expect(resize).toHaveAttribute('aria-valuenow', '720');
  const paneBox = await page.locator('.issue-preview').boundingBox();
  const contentBox = await page.locator('.tree-with-preview').boundingBox();
  expect(paneBox.width).toBeLessThanOrEqual(contentBox.width - 120);
  await page.keyboard.press('Home');
  for (let step = 0; step < 7; step++) await page.keyboard.press('ArrowLeft');
  await expect(resize).toHaveAttribute('aria-valuenow', '440');

  await page.keyboard.press('Escape');
  await expect(issue('CAN-109')).toBeFocused();
  await expect(page.locator('.issue-preview')).toHaveCount(0);
  await issue('CAN-109')
    .getByRole('button', { name: 'Add linked issue references', exact: true })
    .focus();
  await page.keyboard.press('Space');
  await expect(page.locator('.issue-preview')).toHaveCount(0);

  // Customized wide columns retain horizontal and vertical position across menus/previews.
  const issueColumnResize = page.getByRole('separator', {
    name: 'Resize Issue column',
  });
  const initialIssueWidth = Number(
    await issueColumnResize.getAttribute('aria-valuenow'),
  );
  for (let step = 0; step < 40; step++)
    await issueColumnResize.press('ArrowRight');
  await expect(issueColumnResize).toHaveAttribute(
    'aria-valuenow',
    String(initialIssueWidth + 400),
  );
  await issue('CAN-109').focus();
  await page.keyboard.press('Space');
  await page.locator('.tree-scroll').evaluate((element) => {
    element.scrollLeft = 100;
    element.scrollTop = 120;
  });
  const scrolledPosition = await page
    .locator('.tree-scroll')
    .evaluate((element) => ({ x: element.scrollLeft, y: element.scrollTop }));
  expect(scrolledPosition.x).toBeGreaterThan(0);
  expect(scrolledPosition.y).toBeGreaterThan(0);
  await page.keyboard.press('Shift+F10');
  await expect(rowMenu).toBeVisible();
  await page.keyboard.press('Escape');
  expect(
    await page
      .locator('.tree-scroll')
      .evaluate((element) => ({ x: element.scrollLeft, y: element.scrollTop })),
  ).toEqual(scrolledPosition);
  await page.keyboard.press('Escape');
  await expect(page.locator('.issue-preview')).toHaveCount(0);
  expect(
    await page
      .locator('.tree-scroll')
      .evaluate((element) => ({ x: element.scrollLeft, y: element.scrollTop })),
  ).toEqual(scrolledPosition);
  for (let step = 0; step < 40; step++)
    await issueColumnResize.press('ArrowLeft');
  await expect(issueColumnResize).toHaveAttribute(
    'aria-valuenow',
    String(initialIssueWidth),
  );

  // A late request must never replace a newly selected preview or reopen a closed pane.
  await app.evaluate(() => {
    globalThis.canopyPreviewTest.hold = ['CAN-101'];
  });
  await issue('CAN-101').focus();
  await page.keyboard.press('Space');
  await expect(page.locator('.issue-preview')).toContainText(
    'Loading issue preview…',
  );
  await expect
    .poll(() =>
      app.evaluate(() =>
        Boolean(globalThis.canopyPreviewTest.release['CAN-101']),
      ),
    )
    .toBe(true);
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('.issue-preview h2')).toHaveText(
    'Design the navigation shell',
  );
  await app.evaluate(() => globalThis.canopyPreviewTest.release['CAN-101']());
  await expect
    .poll(() =>
      app.evaluate(() =>
        globalThis.canopyPreviewTest.completed.includes('CAN-101'),
      ),
    )
    .toBe(true);
  await expect(page.locator('.issue-preview h2')).toHaveText(
    'Design the navigation shell',
  );
  await page.keyboard.press('Escape');
  await app.evaluate(() => {
    globalThis.canopyPreviewTest.hold = ['CAN-103'];
    globalThis.canopyPreviewTest.completed = [];
  });
  await issue('CAN-103').focus();
  await page.keyboard.press('Space');
  await expect
    .poll(() =>
      app.evaluate(() =>
        Boolean(globalThis.canopyPreviewTest.release['CAN-103']),
      ),
    )
    .toBe(true);
  await page.keyboard.press('Escape');
  await app.evaluate(() => globalThis.canopyPreviewTest.release['CAN-103']());
  await expect
    .poll(() =>
      app.evaluate(() =>
        globalThis.canopyPreviewTest.completed.includes('CAN-103'),
      ),
    )
    .toBe(true);
  await expect(page.locator('.issue-preview')).toHaveCount(0);
  await expect(issue('CAN-103')).toBeFocused();

  // Full fetch errors can retry into explicit empty states without editable controls.
  await app.evaluate(() => {
    globalThis.canopyPreviewTest.hold = [];
    globalThis.canopyPreviewTest.fail = ['CAN-103'];
  });
  await page.keyboard.press('Space');
  await expect(page.locator('.issue-preview')).toContainText(
    'Preview temporarily unavailable.',
  );
  await app.evaluate(() => {
    globalThis.canopyPreviewTest.fail = [];
    globalThis.canopyPreviewTest.empty = ['CAN-103'];
  });
  await page
    .locator('.issue-preview')
    .getByRole('button', { name: 'Retry', exact: true })
    .click();
  await expect(page.locator('.issue-preview')).toContainText('No description.');
  await expect(page.locator('.issue-preview')).toContainText('No comments.');
  await expect(page.locator('.issue-preview')).toContainText(
    'Relationships have not been inspected.',
  );
  await expect(
    page.locator(
      '.issue-preview input, .issue-preview textarea, .issue-preview [contenteditable=true]',
    ),
  ).toHaveCount(0);
  await page.keyboard.press('Escape');

  // Search preserves the saved hierarchy expansion and reveals ancestor context.
  await page.getByRole('button', { name: 'Collapse', exact: true }).click();
  await page.keyboard.press(`${modifier}+f`);
  await expect(
    page.getByRole('textbox', { name: 'Find in tree' }),
  ).toBeFocused();
  await page.getByRole('textbox', { name: 'Find in tree' }).fill('CAN-108');
  await expect(tree.getByRole('treeitem')).toHaveCount(4);
  await expect(issue('CAN-108')).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Collapse CAN-100', exact: true }),
  ).toBeDisabled();
  await expect(
    page.getByRole('button', { name: 'Collapse', exact: true }),
  ).toBeDisabled();
  await page.getByRole('button', { name: 'Clear tree search' }).click();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await expect(
    issue('CAN-100').getByText('3/4 children', { exact: true }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Expand', exact: true }).dblclick();
  await expect(page.locator('.linked-panel')).toBeVisible();
  await page.getByRole('button', { name: 'Collapse', exact: true }).click();
  await expect(page.locator('.linked-panel')).toHaveCount(0);
  await expect(tree.getByRole('treeitem')).toHaveCount(15);
  await page.getByRole('button', { name: 'Collapse', exact: true }).click();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await page.locator('.tree-view-menu summary').click();
  await page.locator('.tree-view-menu summary').press('Escape');
  await expect(page.locator('.tree-view-menu summary')).toBeFocused();
  await page.locator('.tree-view-menu summary').click();
  await page
    .getByRole('button', { name: 'Expand two levels', exact: true })
    .click();
  await expect(issue('CAN-107')).toBeVisible();
  await expect(issue('CAN-108')).toHaveCount(0);
  await page
    .getByRole('button', { name: 'Expand all descendants', exact: true })
    .click();
  await issue('CAN-108')
    .getByTitle(/Double-click to edit/)
    .click();
  await page.locator('.tree-view-menu summary').click();
  await page.getByRole('button', { name: 'Focus selected subtree' }).click();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await expect(
    page.getByRole('navigation', { name: 'Issue ancestry' }),
  ).toContainText('CAN-100');
  await page.getByRole('button', { name: 'Back to root', exact: true }).click();
  await issue('CAN-108')
    .getByTitle(/Double-click to edit/)
    .click();
  await page
    .getByRole('textbox', { name: 'Find in tree' })
    .fill('no such issue');
  await expect(
    page.getByRole('heading', { name: 'No matching issues' }),
  ).toBeVisible();
  await page.locator('.tree-view-menu summary').click();
  await page
    .getByRole('button', { name: 'Reveal selection', exact: true })
    .click();
  await expect(issue('CAN-108')).toBeVisible();
  await expect(issue('CAN-108').locator(':scope > .issue-row')).toHaveClass(
    /revealed/,
  );
  await page.getByRole('button', { name: 'Clear tree search' }).click();
  await page.getByLabel('Filter assignee').selectOption('me');
  await expect(issue('CAN-109')).toBeVisible();
  await expect(issue('CAN-108')).toHaveCount(0);
  await page.getByLabel('Filter assignee').selectOption('');
  await page.locator('.tree-view-menu summary').click();

  // Exercise every tree-control path, including partial expansion and saved view restoration.
  const expand = page.getByRole('button', { name: 'Expand', exact: true });
  const collapse = page.getByRole('button', { name: 'Collapse', exact: true });
  const actions = page.locator('.tree-view-menu summary');
  const searchTree = page.getByRole('textbox', { name: 'Find in tree' });
  await collapse.click();
  await searchTree.fill('unfinished descendants');
  await expect(tree.getByRole('treeitem')).toHaveCount(4);
  for (const key of ['CAN-100', 'CAN-106', 'CAN-107', 'CAN-108'])
    await expect(issue(key)).toBeVisible();
  await searchTree.press('Escape');
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await expect(
    issue('CAN-100').getByText('3/4 children', { exact: true }),
  ).toHaveAttribute(
    'title',
    '3 open / 4 total direct children; 14 total descendants',
  );

  await expand.click({ modifiers: ['Alt'] });
  await expect(page.locator('.linked-panel')).toBeVisible();
  await collapse.click({ modifiers: ['Alt'] });
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await expect(page.locator('.linked-panel')).toHaveCount(0);
  await expand.dblclick();
  await collapse.dblclick();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await expect(page.locator('.linked-panel')).toHaveCount(0);
  await actions.click();
  await page
    .getByRole('button', {
      name: 'Expand hierarchy and linked issues',
      exact: true,
    })
    .click();
  await expect(page.locator('.linked-panel')).toBeVisible();
  await page
    .getByRole('button', {
      name: 'Collapse hierarchy and linked issues',
      exact: true,
    })
    .click();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await page
    .getByRole('button', { name: 'Expand immediate children', exact: true })
    .click();
  await expect(tree.getByRole('treeitem')).toHaveCount(5);
  await actions.click();
  await collapse.click();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await expand.click();
  await expect(page.locator('.linked-panel')).toHaveCount(0);
  await issue('CAN-106')
    .getByRole('button', { name: 'Collapse CAN-106', exact: true })
    .click();
  await collapse.click();
  await expect(tree.getByRole('treeitem')).toHaveCount(1);
  await expand.click();
  await issue('CAN-106')
    .getByTitle(/Double-click to edit/)
    .first()
    .click();
  await actions.click();
  await page
    .getByRole('button', { name: 'Collapse selected branch', exact: true })
    .click();
  await expect(issue('CAN-107')).toHaveCount(0);
  await expect(issue('CAN-105')).toBeVisible();
  await page
    .getByRole('button', { name: 'Expand selected branch', exact: true })
    .click();
  await expect(issue('CAN-108')).toBeVisible();
  await page
    .getByRole('button', { name: 'Focus selected subtree', exact: true })
    .click();
  await expect(tree.getByRole('treeitem')).toHaveCount(4);
  await page
    .getByRole('navigation', { name: 'Issue ancestry' })
    .getByRole('button', { name: 'CAN-100', exact: true })
    .click();
  await expect(tree.getByRole('treeitem')).toHaveCount(15);
  await actions.click();

  await issue('CAN-109').getByLabel('Edit assignee for CAN-109').click();
  await page.getByRole('button', { name: 'Unassigned', exact: true }).click();
  await expect(
    issue('CAN-109').getByText('Unassigned', { exact: true }),
  ).toBeVisible();
  await page.getByLabel('Filter assignee').selectOption('unassigned');
  await expect(tree.getByRole('treeitem')).toHaveCount(3);
  await expect(issue('CAN-109')).toBeVisible();
  await expect(issue('CAN-108')).toHaveCount(0);
  await page.getByLabel('Filter status').selectOption('todo');
  await page.getByLabel('Filter priority').selectOption('4');
  await expect(issue('CAN-109')).toBeVisible();
  await page.getByLabel('Filter priority').selectOption('1');
  await expect(
    page.getByRole('heading', { name: 'No matching issues' }),
  ).toBeVisible();
  await page.getByLabel('Filter priority').selectOption('4');
  await openIssue('CAN-200');
  await expect(page.getByLabel('Filter assignee')).toHaveValue('');
  await expect(page.getByLabel('Filter status')).toHaveValue('');
  await expect(page.getByLabel('Filter priority')).toHaveValue('');
  await page.getByRole('tab', { name: /CAN-100/ }).click();
  await expect(page.getByLabel('Filter assignee')).toHaveValue('unassigned');
  await expect(page.getByLabel('Filter status')).toHaveValue('todo');
  await expect(page.getByLabel('Filter priority')).toHaveValue('4');
  await expect(issue('CAN-109')).toBeVisible();
  await page.getByLabel('Filter assignee').selectOption('');
  await page.getByLabel('Filter status').selectOption('');
  await page.getByLabel('Filter priority').selectOption('');
  await issue('CAN-109').getByLabel('Edit assignee for CAN-109').click();
  await page.getByRole('button', { name: /Alex Morgan/ }).click();

  // Reveal must scroll an off-screen selection into view after both collapse and refresh.
  const originalBounds = await app.evaluate(({ BrowserWindow }) => {
    const window = BrowserWindow.getAllWindows()[0];
    const bounds = window.getBounds();
    window.setMinimumSize(800, 480);
    window.setSize(1100, 560);
    return bounds;
  });
  await issue('CAN-114')
    .getByTitle(/Double-click to edit/)
    .click();
  await expect(
    page.getByRole('navigation', { name: 'Issue ancestry' }),
  ).toContainText('CAN-113');
  const branchLine = await page
    .locator('.tree-branch')
    .first()
    .evaluate((element) => {
      const style = getComputedStyle(element, '::before');
      return {
        style: style.borderLeftStyle,
        physicalWidth: parseFloat(style.borderLeftWidth) * devicePixelRatio,
        expectedWidth: Math.max(1, Math.floor(devicePixelRatio)),
      };
    });
  expect(branchLine.style).toBe('solid');
  expect(branchLine.physicalWidth).toBeCloseTo(branchLine.expectedWidth, 4);
  await collapse.click();
  await actions.click();
  await page
    .getByRole('button', { name: 'Reveal selection', exact: true })
    .click();
  await expect(issue('CAN-114').locator(':scope > .issue-row')).toHaveClass(
    /revealed/,
  );
  const selectionInViewport = () =>
    page.evaluate(() => {
      const row = document
        .querySelector('[data-tree-key="CAN-114"] > .issue-row')
        .getBoundingClientRect();
      const viewport = document
        .querySelector('.tree-scroll')
        .getBoundingClientRect();
      return row.top >= viewport.top && row.bottom <= viewport.bottom;
    });
  await expect.poll(selectionInViewport).toBe(true);
  await expand.click();
  await page.locator('.tree-scroll').evaluate((element) => {
    element.scrollTop = 0;
  });
  await expect.poll(selectionInViewport).toBe(false);
  await page.locator('.tree-view-menu summary').click();
  await page
    .getByRole('button', { name: 'Reveal selection', exact: true })
    .click();
  await expect.poll(selectionInViewport).toBe(true);
  await expect
    .poll(() =>
      page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
    )
    .toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Refresh', exact: true }).click();
  await expect(
    page.getByRole('button', { name: 'Refresh', exact: true }),
  ).toBeEnabled();
  await expect.poll(selectionInViewport).toBe(true);
  await page.getByLabel('Filter priority').focus();
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(page.getByText('Checking for changes')).toBeHidden();
  await expect(page.getByLabel('Filter priority')).toBeFocused();
  await issue('CAN-114')
    .getByTitle(/Double-click to edit/)
    .dblclick();
  const revealedDraft = page.getByLabel('Summary for CAN-114');
  await revealedDraft.fill('Unsaved revealed issue draft');
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(page.getByText('Checking for changes')).toBeHidden();
  await expect(revealedDraft).toBeFocused();
  await expect(revealedDraft).toHaveValue('Unsaved revealed issue draft');
  await revealedDraft.press('Escape');
  await page.locator('.tree-view-menu summary').click();
  await page.getByRole('button', { name: 'Back to root', exact: true }).click();
  await expect(issue('CAN-114').locator(':scope > .issue-row')).not.toHaveClass(
    /revealed/,
  );
  await expect
    .poll(() =>
      page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
    )
    .toBe(0);
  await page.locator('.tree-scroll').evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  await page
    .getByRole('button', { name: 'Reveal selection', exact: true })
    .click();
  await expect
    .poll(() =>
      page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
    )
    .toBe(0);
  await actions.click();
  await app.evaluate(
    ({ BrowserWindow }, bounds) =>
      BrowserWindow.getAllWindows()[0].setBounds(bounds),
    originalBounds,
  );
  await expand.click();
  await page
    .getByRole('tab', { name: /CAN-200/ })
    .getByRole('button', { name: 'Close CAN-200' })
    .click();

  await expectIssueBefore('CAN-111', 'CAN-112');
  await page
    .getByRole('button', { name: /Reorder CAN-112/ })
    .press('Alt+ArrowUp');
  await expectIssueBefore('CAN-112', 'CAN-111');

  const summary = 'Edit an issue from the Canopy tree';
  await issue('CAN-111')
    .getByTitle(/Double-click to edit/)
    .dblclick();
  const summaryInput = page.getByLabel('Summary for CAN-111');
  await summaryInput.fill(summary);

  // A focus-triggered background poll must not replace an in-progress draft.
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect(summaryInput).toHaveValue(summary);
  await expect(page.getByText('Checking for changes')).toBeHidden();
  await expect(summaryInput).toHaveValue(summary);
  await summaryInput.press('Enter');
  await expect(issue('CAN-111').getByText(summary)).toBeVisible();

  await issue('CAN-111').getByLabel('Edit priority for CAN-111').click();
  await page.getByLabel('Choose value').selectOption({ label: 'Highest' });
  await expect(issue('CAN-111').getByText('Highest')).toBeVisible();

  await issue('CAN-111').getByLabel('Edit assignee for CAN-111').click();
  await page.getByRole('button', { name: /Sam Rivera/ }).click();
  await expect(issue('CAN-111').getByText('Sam Rivera')).toBeVisible();

  await expect(page.locator('.statusbar .sr-only[role="status"]')).toHaveText(
    '',
  );
  await app.evaluate(() =>
    globalThis.canopySmoke.hold('late-status-picker', 'update', 'CAN-111'),
  );
  await issue('CAN-111').getByLabel('Edit status for CAN-111').click();
  await page
    .getByRole('menuitem', { name: 'In Progress', exact: true })
    .click();
  await expect(
    issue('CAN-111').getByRole('button', {
      name: 'Edit status for CAN-111',
      exact: true,
    }),
  ).toHaveText('In Progress');
  await expect
    .poll(() =>
      app.evaluate(() => globalThis.canopySmoke.started('late-status-picker')),
    )
    .toBe(true);

  // Enter edits a focused summary; Escape cancels without saving on blur.
  await issue('CAN-111')
    .getByTitle(/Double-click to edit/)
    .press('Enter');
  await summaryInput.fill('Cancelled draft');
  await summaryInput.press('Escape');
  await expect(issue('CAN-111').getByText(summary)).toBeVisible();
  await issue('CAN-111')
    .getByTitle(/Double-click to edit/)
    .press('Enter');
  await summaryInput.fill('Keyboard draft');
  await summaryInput.press('Tab');
  await expect(page.getByLabel('Choose value')).toBeFocused();
  await app.evaluate(() => {
    globalThis.canopySmoke.hold(
      'late-status-priorities',
      'priorities',
      'CAN-111',
    );
    globalThis.canopySmoke.release('late-status-picker');
  });
  await expect
    .poll(() =>
      app.evaluate(() =>
        globalThis.canopySmoke.started('late-status-priorities'),
      ),
    )
    .toBe(true);
  await expect(page.locator('.priority-editor .choice-loading')).toBeVisible();
  await app.evaluate(() =>
    globalThis.canopySmoke.release('late-status-priorities'),
  );
  await expect(page.getByLabel('Choose value')).toBeFocused();
  await page.getByLabel('Choose value').press('Escape');
  await expect(issue('CAN-111').getByText('Keyboard draft')).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Undo edit to CAN-111' }),
  ).toBeEnabled();
  await page.keyboard.press(`${modifier}+z`);
  await expect(issue('CAN-111').getByText(summary)).toBeVisible();

  await mkdir(join(workspace, '.cache'), { recursive: true });
  await page.screenshot({ path: screenshotPath, fullPage: true });

  const linkedIssue = tree.getByTitle('1 linked issue');
  await linkedIssue.click();
  const links = linkedIssue.locator(
    'xpath=ancestor::div[contains(@class,"issue-row")]/following-sibling::div[contains(@class,"linked-panel")]',
  );
  await expect(links.getByText('CAN-200')).toBeVisible();
  await issue('CAN-108').focus();
  await page.keyboard.press('Space');
  await expect(page.locator('.issue-preview')).toBeVisible();
  await resizeWindow(600);
  await links.getByRole('button', { name: 'Open tree' }).focus();
  await page.locator('.tree-scroll').evaluate((element) => {
    element.scrollTop = 100;
  });
  await links
    .getByRole('button', { name: 'Open tree' })
    .scrollIntoViewIfNeeded();
  const linkedSourceScroll = await page
    .locator('.tree-scroll')
    .evaluate(
      (element) =>
        new Promise((resolve) =>
          requestAnimationFrame(() => resolve(element.scrollTop)),
        ),
    );
  expect(linkedSourceScroll).toBeGreaterThan(0);
  await links.getByRole('button', { name: 'Open tree' }).click();
  await expect(page.locator('.issue-preview')).toHaveAttribute(
    'aria-label',
    'Preview CAN-200',
  );
  await expect(
    page.getByRole('tree', { name: 'CAN-200 issue tree' }),
  ).toBeVisible();
  await expect(page.getByRole('tab', { name: /CAN-100/ })).toBeVisible();
  await expect(page.getByRole('tab', { name: /CAN-200/ })).toBeVisible();

  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await expect(issue('CAN-108')).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('.issue-preview')).toHaveAttribute(
    'aria-label',
    'Preview CAN-108',
  );
  await expect(links.getByText('CAN-200')).toBeVisible();
  await expect
    .poll(() =>
      page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
    )
    .toBe(linkedSourceScroll);
  await page.getByRole('button', { name: 'Forward', exact: true }).click();
  await expect(page.getByRole('tab', { name: /CAN-200/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );

  await expect(page.locator('.issue-preview')).toHaveAttribute(
    'aria-label',
    'Preview CAN-200',
  );
  await page.keyboard.press('Escape');
  await expect(issue('CAN-200')).toBeFocused();
  await auditOrdinalTabs(page, modifier);
  await page.getByRole('tab', { name: /CAN-200/ }).click();
  await expect(
    page.getByRole('tree', { name: 'CAN-200 issue tree' }),
  ).toBeVisible();
  await page.keyboard.press(`${modifier}+b`);
  await expect(page.locator('.app')).toHaveClass(/sidebar-is-collapsed/);
  await page.keyboard.press(`${modifier}+b`);
  await expect(page.locator('.app')).not.toHaveClass(/sidebar-is-collapsed/);

  await page
    .getByRole('button', { name: 'Copy link to CAN-200' })
    .first()
    .click();
  expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toBe(
    'https://example.invalid/browse/CAN-200',
  );

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('button', { name: 'Keyboard shortcuts', exact: true })
    .click();
  const shortcuts = page.getByRole('dialog', { name: 'Keyboard shortcuts' });
  const paletteRow = shortcuts.locator('.shortcut-row').filter({
    hasText: 'Show command palette',
  });
  await paletteRow.getByRole('button').click();
  await page.keyboard.press(paletteShortcut);
  await expect(paletteRow.getByRole('button')).toHaveText(paletteShortcutLabel);
  await shortcuts.getByRole('button', { name: 'Save' }).click();

  await page.keyboard.press(paletteShortcut);
  await expect(
    page.getByRole('dialog', { name: 'Command palette' }),
  ).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(
    page.getByRole('dialog', { name: 'Command palette' }),
  ).toBeHidden();

  // Favorites are independent from open tabs; reopening retains complete state.
  await retainAuditTabs(page);
  const firstTab = page.getByRole('tab', { name: /CAN-100/ });
  const secondTab = page.getByRole('tab', { name: /CAN-200/ });
  await firstTab.click();
  await issue('CAN-111').focus();
  await firstTab.click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Pin root', exact: true }).click();
  const pinnedRoots = page.getByRole('navigation', { name: 'Pinned roots' });
  await expect(
    pinnedRoots.getByRole('button', { name: /^Open CAN-100.*A calmer/ }),
  ).toBeVisible();
  await firstTab.click({ button: 'middle' });
  await expect(firstTab).toHaveCount(0);
  await expect(page.getByRole('tab').locator('.tab-label b')).toHaveText([
    'CAN-200',
  ]);
  await expect(pinnedRoots).toBeVisible();
  await page.keyboard.press(`${modifier}+Shift+t`);
  await expect(firstTab).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('tab').locator('.tab-label b')).toHaveText([
    'CAN-200',
    'CAN-100',
  ]);
  await expect(issue('CAN-111')).toHaveAttribute('aria-selected', 'true');
  await expect(
    page.locator('.linked-panel').getByText('CAN-200'),
  ).toBeVisible();
  await expect(
    page.getByRole('checkbox', { name: 'Hide done' }),
  ).not.toBeChecked();

  // Drag order is durable; keyboard reordering is also available.
  await firstTab.dragTo(secondTab);
  await expect(page.getByRole('tab').locator('.tab-label b')).toHaveText([
    'CAN-100',
    'CAN-200',
  ]);
  await expect(page.getByRole('tab').first()).toContainText('CAN-100');
  await firstTab.focus();
  await page.keyboard.press('Alt+Shift+ArrowRight');
  await expect(page.getByRole('tab').last()).toContainText('CAN-100');
  await page.keyboard.press('Alt+Shift+ArrowLeft');
  await expect(page.getByRole('tab').first()).toContainText('CAN-100');

  await resizeWindow(600);
  // History restores selection and scroll rather than the destination's latest state.
  await issue('CAN-111').focus();
  await page.locator('.tree-scroll').evaluate((element) => {
    element.scrollTop = 100;
  });
  const savedScroll = await page
    .locator('.tree-scroll')
    .evaluate((element) => element.scrollTop);
  expect(savedScroll).toBeGreaterThan(0);
  await secondTab.click();
  await issue('CAN-200').focus();
  await page.keyboard.press('Alt+Shift+ArrowLeft');
  await expect(secondTab).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('Alt+ArrowLeft');
  await expect(firstTab).toHaveAttribute('aria-selected', 'true');
  await expect(issue('CAN-111')).toHaveAttribute('aria-selected', 'true');
  await expect
    .poll(() =>
      page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
    )
    .toBe(savedScroll);
  await page.getByRole('button', { name: 'Forward', exact: true }).click();
  await expect(secondTab).toHaveAttribute('aria-selected', 'true');

  const divider = page.getByRole('separator', { name: 'Sidebar width' });
  const dividerBounds = await divider.boundingBox();
  await page.mouse.move(
    dividerBounds.x + dividerBounds.width / 2,
    dividerBounds.y + 40,
  );
  await page.mouse.down();
  await page.mouse.move(300, dividerBounds.y + 40);
  await page.mouse.up();
  await expect(divider).toHaveAttribute('aria-valuenow', '300');
  expect((await page.locator('.sidebar').boundingBox()).width).toBe(300);
  await divider.focus();
  await page.keyboard.press('Home');
  await expect(divider).toHaveAttribute('aria-valuenow', '180');
  await page.keyboard.press('ArrowRight');
  await expect(divider).toHaveAttribute('aria-valuenow', '190');
  await page.keyboard.press('End');
  await expect(divider).toHaveAttribute('aria-valuenow', '400');
  // Save a genuinely changed drag order, rather than the original open order.
  await firstTab.dragTo(secondTab);
  await expect(page.getByRole('tab').first()).toContainText('CAN-200');
  await resizeWindow(700);
  const savedWindowGeometry = await windowGeometry();
  const savedWindowBounds = savedWindowGeometry.normalBounds;
  await page
    .getByRole('button', { name: 'Open issue', exact: true })
    .first()
    .click();
  await expect(
    page.getByRole('dialog').getByText('Recent roots'),
  ).toBeVisible();
  const pickerInput = page
    .getByRole('dialog')
    .getByLabel('Issue key, uppercase project prefix, Jira URL, or summary');
  await pickerInput.fill('CAN-100');
  await pickerInput.press('Alt+ArrowLeft');
  await expect(secondTab).toHaveAttribute('aria-selected', 'true');
  await expect(pickerInput).toHaveValue('CAN-100');
  await pickerInput.fill('');
  await page
    .getByRole('dialog')
    .getByRole('option', { name: /CAN-100 A calmer/ })
    .click();
  await expect(firstTab).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('tab')).toHaveCount(2);
  await secondTab.click();

  await page.getByLabel('Filter status').selectOption('todo');
  await expect(issue('CAN-202')).toBeVisible();
  await issue('CAN-202')
    .getByTitle(/Double-click to edit/)
    .click();
  await page.locator('.tree-view-menu summary').click();
  await page.getByRole('button', { name: 'Focus selected subtree' }).click();
  await expect(page.getByRole('tree').getByRole('treeitem')).toHaveCount(1);
  await page.getByLabel('Filter priority').selectOption('3');
  await page.getByRole('textbox', { name: 'Find in tree' }).fill('arrow keys');
  await secondTab.click({ button: 'middle' });
  await page.keyboard.press(`${modifier}+Shift+t`);
  await expect(secondTab).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByLabel('Filter status')).toHaveValue('todo');
  await expect(page.getByLabel('Filter priority')).toHaveValue('3');
  await expect(page.getByRole('textbox', { name: 'Find in tree' })).toHaveValue(
    '',
  );
  await expect(page.getByRole('tree').getByRole('treeitem')).toHaveCount(1);
  await expect(issue('CAN-202')).toHaveAttribute('aria-selected', 'true');
  // History restores its captured filtered subtree, rather than a later edit to that tab.
  await firstTab.click();
  await secondTab.click();
  await page.getByLabel('Filter status').selectOption('');
  await page.getByLabel('Filter priority').selectOption('');
  await page.locator('.tree-view-menu summary').click();
  await page.getByRole('button', { name: 'Back to root', exact: true }).click();
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await expect(secondTab).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByLabel('Filter status')).toHaveValue('todo');
  await expect(page.getByLabel('Filter priority')).toHaveValue('3');
  await expect(page.getByRole('tree').getByRole('treeitem')).toHaveCount(1);
  await expect(issue('CAN-202')).toHaveAttribute('aria-selected', 'true');
  // Restore the previously saved drag order after reopening appended the tab.
  await secondTab.dragTo(firstTab);

  await waitForSavedWorkspace((saved) => {
    const tab = saved.tabs[0];
    return (
      saved.previewWidth === 440 &&
      saved.sidebarWidth === 400 &&
      tab?.rootKey === 'CAN-200' &&
      tab.id === saved.activeTabId &&
      tab.filters?.status === 'todo' &&
      tab.filters.priority === '3' &&
      tab.selectedKey === 'CAN-202'
    );
  });
  const closingWindowGeometry = await windowGeometry();
  await close();
  const persistedWindowState = JSON.parse(
    await readFile(join(userData, 'window.json'), 'utf8'),
  );
  // A resized preview persists its width; loaded workspace widths are honored.
  const savedWorkspace = JSON.parse(
    await readFile(join(userData, 'workspace.json'), 'utf8'),
  );
  expect(savedWorkspace.previewWidth).toBe(440);
  savedWorkspace.previewWidth = 560;
  await writeFile(
    join(userData, 'workspace.json'),
    JSON.stringify(savedWorkspace),
  );
  await launch();

  await expect(page.getByRole('tab').first()).toContainText('CAN-200');
  await expect(
    page.getByRole('navigation', { name: 'Pinned roots' }),
  ).toBeVisible();
  await expect(
    page.getByRole('separator', { name: 'Sidebar width' }),
  ).toHaveAttribute('aria-valuenow', '400');
  const restoredWindowGeometry = await windowGeometry();
  console.log(
    'Window restoration evidence:',
    JSON.stringify({
      captured: savedWindowGeometry,
      beforeClose: closingWindowGeometry,
      persisted: persistedWindowState,
      restored: restoredWindowGeometry,
    }),
  );
  expect(restoredWindowGeometry.normalBounds).toEqual(savedWindowBounds);
  await expect(page.getByRole('tab', { name: /CAN-100/ })).toBeVisible();
  await expect(page.getByRole('tab', { name: /CAN-200/ })).toBeVisible();
  await expect(
    page.getByRole('tree', { name: 'CAN-200 issue tree' }),
  ).toBeVisible();
  await expect(page.getByLabel('Filter status')).toHaveValue('todo');
  await expect(page.getByRole('tree').getByRole('treeitem')).toHaveCount(1);
  await expect(issue('CAN-202')).toBeVisible();
  await page.keyboard.press(paletteShortcut);
  await expect(
    page.getByRole('dialog', { name: 'Command palette' }),
  ).toBeVisible();
  await page.keyboard.press('Escape');

  const reloadedWorkspace = await page.evaluate(() =>
    window.canopy.loadWorkspace(),
  );
  expect(reloadedWorkspace.previewWidth).toBe(560);
  for (const [field, value] of [
    ['sidebarWidth', 179],
    ['sidebarWidth', 401],
    ['previewWidth', 299],
    ['previewWidth', 721],
  ]) {
    const error = await page.evaluate(
      async ({ field, value }) => {
        const workspace = await window.canopy.loadWorkspace();
        try {
          await window.canopy.saveWorkspace({ ...workspace, [field]: value });
          return '';
        } catch (error) {
          return error.message;
        }
      },
      { field, value },
    );
    expect(error).toContain('Invalid pane width');
  }
  // Closed destinations can be revisited; forward then returns to the source.
  await page.getByRole('tab', { name: /CAN-100/ }).click();
  await page.getByRole('tab', { name: /CAN-200/ }).click();
  await page.getByRole('tab', { name: /CAN-100/ }).click({ button: 'middle' });
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await expect(page.getByRole('tab', { name: /CAN-100/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  await page.getByRole('button', { name: 'Forward', exact: true }).click();
  await expect(page.getByRole('tab', { name: /CAN-200/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  await page.getByRole('tab', { name: /CAN-100/ }).focus();
  await page.keyboard.press('Alt+Shift+ArrowLeft');
  await expect(page.getByRole('tab').first()).toContainText('CAN-100');
  await page.getByRole('tab', { name: /CAN-100/ }).click();
  await expect(page.locator('.linked-panel')).toBeVisible();
  await issue('CAN-110').focus();
  await page.keyboard.press('Space');
  await expect(
    page.getByRole('separator', { name: 'Resize issue preview' }),
  ).toHaveAttribute('aria-valuenow', '560');
  await page
    .getByRole('button', { name: 'Close issue preview', exact: true })
    .click();
  await expect(issue('CAN-110')).toBeFocused();
  await expect(issue('CAN-111').getByText(summary)).toBeVisible();
  await expect(issue('CAN-111').getByText('Highest')).toBeVisible();
  await expect(issue('CAN-111').getByText('Sam Rivera')).toBeVisible();
  await expect(issue('CAN-111').getByText('In Progress')).toBeVisible();
  await expectIssueBefore('CAN-112', 'CAN-111');

  await auditMutations();

  await page.getByTitle('Open in Jira', { exact: true }).first().click();
  const errorText = page.locator('.error-banner span').first();
  await expect(errorText).toContainText(
    'Demo issues exist only in Canopy Electron.',
  );
  await expect(errorText).toHaveCSS('user-select', 'text');
  await errorText.selectText();
  await page.keyboard.press(`${modifier}+c`);
  expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toContain(
    'Demo issues exist only in Canopy Electron.',
  );

  // Context actions operate on the clicked tab, including inactive tabs.
  await openIssue('CAN-101');
  await page.getByRole('tab', { name: /CAN-200/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Close to the right' }).click();
  await expect(page.getByRole('tab', { name: /CAN-101/ })).toHaveCount(0);
  await page.keyboard.press(`${modifier}+Shift+t`);
  await expect(page.getByRole('tab', { name: /CAN-101/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  await page.getByRole('tab', { name: /CAN-100/ }).click({ button: 'right' });
  await page
    .getByRole('menuitem', { name: 'Open in Jira', exact: true })
    .click();
  await expect(page.locator('.error-banner')).toContainText(
    'Couldn’t open CAN-100:',
  );
  await expect(page.locator('.error-banner')).toContainText(
    'Demo issues exist only in Canopy Electron.',
  );
  await page.getByRole('tab', { name: /CAN-100/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Copy root link' }).click();
  expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toBe(
    'https://example.invalid/browse/CAN-100',
  );
  await page.getByRole('tab', { name: /CAN-100/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Close others' }).click();
  await expect(page.getByRole('tab')).toHaveCount(1);
  await resizeWindow(600);
  // The earlier error assertion is complete. Its banner is transient across
  // restart, so remove it before testing restoration under an unchanged layout.
  await page
    .getByRole('button', { name: 'Dismiss error', exact: true })
    .click();
  await expect(page.locator('.error-banner')).toHaveCount(0);
  // Exercise the gutter-free geometry used by overlay scrollbars on macOS.
  await setScrollbars('none');
  await issue('CAN-111').focus();
  const beforeClose = await scrollGeometry();
  expect(beforeClose.maximum, JSON.stringify(beforeClose)).toBeGreaterThan(2);
  await page.locator('.tree-scroll').evaluate(
    (element, target) => {
      element.scrollTop = target;
    },
    Math.min(120, Math.floor(beforeClose.maximum / 2)),
  );
  const closedScroll = await page
    .locator('.tree-scroll')
    .evaluate((element) => element.scrollTop);
  expect(closedScroll).toBeGreaterThan(0);
  expect(beforeClose.maximum - closedScroll).toBeGreaterThanOrEqual(
    closedScroll,
  );
  // Setting scrollTop queues a browser scroll event. Wait for the renderer's
  // saved view before closing so the fixture does not race that event.
  await expect
    .poll(() =>
      page.evaluate(async () => {
        const workspace = await window.canopy.loadWorkspace();
        return workspace.tabs.find((tab) => tab.rootKey === 'CAN-100')
          ?.scrollTop;
      }),
    )
    .toBe(closedScroll);
  const restoreSnapshot = await page.evaluate(() =>
    window.canopy.tree('demo', 'CAN-100'),
  );
  await page.getByRole('tab', { name: /CAN-100/ }).click({ button: 'middle' });
  await expect(page.getByRole('tab')).toHaveCount(0);
  await expect
    .poll(() =>
      page.evaluate(async () => {
        const workspace = await window.canopy.loadWorkspace();
        return workspace.closedTabs.find((tab) => tab.rootKey === 'CAN-100')
          ?.scrollTop;
      }),
    )
    .toBe(closedScroll);
  await expect(
    page.getByRole('navigation', { name: 'Pinned roots' }),
  ).toBeVisible();
  await waitForSavedWorkspace((saved) => saved.tabs.length === 0);
  await close();
  await launch();
  await setScrollbars('none');
  await expect(page.getByRole('tab')).toHaveCount(0);
  // Hold the initial tree response to cover restoration into a still-loading favorite.
  await app.evaluate(({ ipcMain }, snapshot) => {
    let release;
    const loaded = new Promise((resolve) => {
      release = resolve;
    });
    globalThis.releaseRestoreTree = release;
    ipcMain.removeHandler('canopy:tree');
    ipcMain.handle('canopy:tree', async (_event, connectionId, rootKey) => {
      if (connectionId !== 'demo' || rootKey !== snapshot.rootKey)
        throw new Error('Unexpected root in delayed restoration fixture');
      await loaded;
      return snapshot;
    });
  }, restoreSnapshot);
  // A favorite opens a closed root; reopen restores into that existing tab.
  await page
    .getByRole('navigation', { name: 'Pinned roots' })
    .getByRole('button', { name: /^Open CAN-100.*A calmer/ })
    .click();
  await expect(page.getByRole('tab')).toHaveCount(1);
  await page.keyboard.press(`${modifier}+Shift+t`);
  await expect(page.getByRole('tab')).toHaveCount(1);
  await expect(page.getByRole('tree')).toHaveCount(0);
  await expect
    .poll(() =>
      page.evaluate(async () => {
        const workspace = await window.canopy.loadWorkspace();
        const restored = workspace.tabs.find(
          (tab) => tab.rootKey === 'CAN-100',
        );
        return {
          selectedKey: restored?.selectedKey,
          scrollTop: restored?.scrollTop,
        };
      }),
    )
    .toEqual({ selectedKey: 'CAN-111', scrollTop: closedScroll });
  // A loading placeholder can emit scroll events while the saved tree is absent.
  await page.locator('.tree-scroll').dispatchEvent('scroll');
  // Allow the 180ms persistence debounce to expose any overwrite rather than
  // accepting a stale saved value from before the placeholder event.
  await page.waitForTimeout(350);
  await expect
    .poll(() =>
      page.evaluate(async () => {
        const workspace = await window.canopy.loadWorkspace();
        return workspace.tabs.find((tab) => tab.rootKey === 'CAN-100')
          ?.scrollTop;
      }),
    )
    .toBe(closedScroll);
  await app.evaluate(() => globalThis.releaseRestoreTree());
  await expect(
    page.getByRole('tree', { name: 'CAN-100 issue tree' }),
  ).toBeVisible();
  const afterRestore = await scrollGeometry();
  const restoreGeometry = JSON.stringify({
    beforeClose,
    afterRestore,
    closedScroll,
  });
  expect(closedScroll, restoreGeometry).toBeLessThanOrEqual(
    afterRestore.maximum,
  );
  await expect
    .poll(
      () =>
        page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
      { message: restoreGeometry },
    )
    .toBe(closedScroll);
  await expect(page.getByRole('tab', { name: /CAN-100/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  await expect(issue('CAN-111')).toHaveAttribute('aria-selected', 'true');
  await expect(
    page.locator('.linked-panel').getByText('CAN-200'),
  ).toBeVisible();
  await expect(
    page.getByRole('checkbox', { name: 'Hide done' }),
  ).not.toBeChecked();

  // A saved offset can become infeasible when the viewport grows. Reopening
  // must restore to the native maximum, not to zero or the old unreachable value.
  for (const scrollbarMode of ['auto', 'none']) {
    await setScrollbars(scrollbarMode);
    const normal = await scrollGeometry();
    await page.locator('.tree-scroll').evaluate((element) => {
      element.style.flex = '0 0 120px';
      element.style.maxHeight = '120px';
      element.scrollTop = 1e9;
    });
    const narrowed = await scrollGeometry();
    expect(
      narrowed.offset,
      JSON.stringify({ scrollbarMode, normal, narrowed }),
    ).toBeGreaterThan(normal.maximum);
    await expect
      .poll(() =>
        page.evaluate(
          async () =>
            (await window.canopy.loadWorkspace()).tabs.find(
              (tab) => tab.rootKey === 'CAN-100',
            )?.scrollTop,
        ),
      )
      .toBe(narrowed.offset);
    await page
      .getByRole('tab', { name: /CAN-100/ })
      .click({ button: 'middle' });
    await expect(page.getByRole('tab')).toHaveCount(0);
    // Native scroll events may be coalesced while restoration is guarded.
    // Persisting the clamped offset must not depend on receiving that event.
    await page.evaluate(() => {
      window.suppressRestoreScroll = (event) => {
        if (
          event.target instanceof Element &&
          event.target.matches('.tree-scroll')
        )
          event.stopImmediatePropagation();
      };
      window.addEventListener('scroll', window.suppressRestoreScroll, true);
    });
    await page.keyboard.press(`${modifier}+Shift+t`);
    await expect(
      page.getByRole('tree', { name: 'CAN-100 issue tree' }),
    ).toBeVisible();
    const expanded = await scrollGeometry();
    const geometry = JSON.stringify({
      scrollbarMode,
      normal,
      narrowed,
      expanded,
    });
    expect(expanded.maximum, geometry).toBeGreaterThan(0);
    expect(expanded.maximum, geometry).toBeLessThan(narrowed.offset);
    await expect
      .poll(
        () =>
          page.locator('.tree-scroll').evaluate((element) => element.scrollTop),
        { message: geometry },
      )
      .toBe(expanded.maximum);
    await expect
      .poll(
        () =>
          page.evaluate(
            async () =>
              (await window.canopy.loadWorkspace()).tabs.find(
                (tab) => tab.rootKey === 'CAN-100',
              )?.scrollTop,
          ),
        { message: geometry },
      )
      .toBe(expanded.maximum);
    await page.evaluate(() => {
      window.removeEventListener('scroll', window.suppressRestoreScroll, true);
      delete window.suppressRestoreScroll;
    });
  }
  await page
    .locator('#smoke-scrollbars')
    .evaluate((element) => element.remove());

  expect(
    (await page.evaluate(() => window.canopy.loadWorkspace())).previewWidth,
  ).toBe(560);
  await page
    .getByRole('navigation', { name: 'Pinned roots', exact: true })
    .getByRole('button', { name: /^Unpin CAN-100/ })
    .click();
  await expect(
    page.getByRole('navigation', { name: 'Pinned roots' }).locator('li'),
  ).toHaveCount(0);
  await expect(page.getByRole('tab')).toHaveCount(1);
  await page.getByRole('tab', { name: /CAN-100/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Pin root', exact: true }).click();
  await page.getByRole('tab', { name: /CAN-100/ }).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Unpin root', exact: true }).click();
  await expect(
    page.getByRole('navigation', { name: 'Pinned roots' }).locator('li'),
  ).toHaveCount(0);

  // Run table scenarios after the workspace held-load fixture has completed.
  {
    await waitForSavedWorkspace((saved) => saved.pinnedRoots?.length === 0);
    await close();
    await launch();
    await openIssue('CAN-100');
    await page.getByLabel('Filter status').selectOption('');
    await page.getByLabel('Filter priority').selectOption('');
    await page.getByLabel('Filter assignee').selectOption('');
    if (
      await page
        .getByRole('button', { name: 'Back to root', exact: true })
        .isVisible()
    )
      await page
        .getByRole('button', { name: 'Back to root', exact: true })
        .click();
    await page
      .getByRole('checkbox', { name: 'Hide done', exact: true })
      .uncheck();
    await page.getByRole('button', { name: 'Expand', exact: true }).click();
    await openIssue('CAN-200');
    const statusResize = page.getByRole('separator', {
      name: 'Resize Status column',
    });
    await expect(statusResize).toHaveAttribute('aria-valuenow', '128');
    const statusFits = () =>
      page
        .locator('.issue-row .status')
        .first()
        .evaluate((badge) => {
          const original = badge.textContent;
          try {
            return ['In Progress', 'Not Started'].every((label) => {
              badge.textContent = label;
              return badge.scrollWidth <= badge.clientWidth;
            });
          } finally {
            badge.textContent = original;
          }
        });
    expect(await statusFits()).toBe(true);
    await app.evaluate(({ BrowserWindow }) => {
      const window = BrowserWindow.getAllWindows()[0];
      window.setSize(920, window.getSize()[1]);
    });
    await expect
      .poll(() =>
        page
          .locator('.tree-scroll')
          .evaluate((tree) => tree.scrollWidth > tree.clientWidth),
      )
      .toBe(true);
    expect(await statusFits()).toBe(true);
    await resizeWindow(600);
    // Root columns and filters persist independently of app-wide reading.
    await page.locator('.view-settings > summary').click();
    await changeReading('Text size', 'large');
    await changeReading('Row spacing', 'comfortable');
    await page.getByLabel('Show Priority column').uncheck();
    await page.getByLabel('Move Status column left').click();
    await page.getByLabel('Sort by', { exact: true }).selectOption('status');
    await page.getByLabel('Sort direction').selectOption('desc');
    await page
      .getByRole('checkbox', { name: 'Hide done', exact: true })
      .uncheck();
    await page.locator('.view-settings > summary').click();
    await expect(page.locator('.column-heading').nth(1)).toHaveAttribute(
      'data-column',
      'status',
    );
    await expect(
      page.getByRole('button', { name: 'Sort by Priority', exact: true }),
    ).toHaveCount(0);
    await statusResize.press('ArrowRight');
    await expect(statusResize).toHaveAttribute('aria-valuenow', '138');
    await statusResize.scrollIntoViewIfNeeded();
    const divider = await statusResize.boundingBox();
    await page.mouse.move(
      divider.x + divider.width / 2,
      divider.y + divider.height / 2,
    );
    await page.mouse.down();
    await page.mouse.move(
      divider.x + divider.width / 2 + 20,
      divider.y + divider.height / 2,
    );
    await page.mouse.up();
    await expect(statusResize).toHaveAttribute('aria-valuenow', '158');
    await statusResize.dblclick();
    await expect(statusResize).toHaveAttribute('aria-valuenow', '128');
    await statusResize.press('ArrowRight');
    const statusHeader = page.getByRole('button', {
      name: 'Sort by Status',
      exact: true,
    });
    const assigneeHeader = page.getByRole('button', {
      name: 'Sort by Assignee',
      exact: true,
    });
    await assigneeHeader.dragTo(statusHeader);
    await expect(page.locator('.column-heading').nth(1)).toHaveAttribute(
      'data-column',
      'assignee',
    );
    await statusHeader.dragTo(assigneeHeader);
    await expect(page.locator('.column-heading').nth(1)).toHaveAttribute(
      'data-column',
      'status',
    );
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
    await expect(page.locator('.issue-row').first()).toHaveCSS(
      'min-height',
      '40px',
    );
    await page.keyboard.press(`${modifier}+w`);
    await openIssue('CAN-200');
    await expect(
      page.getByRole('separator', { name: 'Resize Status column' }),
    ).toHaveAttribute('aria-valuenow', '138');
    await expect(page.locator('.column-heading').nth(1)).toHaveAttribute(
      'data-column',
      'status',
    );

    await waitForSavedWorkspace((saved) => {
      const view = saved.rootViews?.[JSON.stringify(['demo', 'CAN-200'])];
      return (
        view?.widths.status === 138 &&
        view.columns[1] === 'status' &&
        saved.reading?.textSize === 'large' &&
        saved.reading.spacing === 'comfortable' &&
        saved.tabs.some((tab) => tab.rootKey === 'CAN-100') &&
        saved.tabs.some(
          (tab) => tab.rootKey === 'CAN-200' && tab.id === saved.activeTabId,
        )
      );
    });
    await close();
    await launch();

    await expect(page.getByRole('tab', { name: /CAN-100/ })).toBeVisible();
    await expect(page.getByRole('tab', { name: /CAN-200/ })).toBeVisible();
    await expect(
      page.getByRole('tree', { name: 'CAN-200 issue tree' }),
    ).toBeVisible();
    await page.keyboard.press(paletteShortcut);
    await expect(
      page.getByRole('dialog', { name: 'Command palette' }),
    ).toBeVisible();
    await page.keyboard.press('Escape');

    await expect(
      page.getByRole('separator', { name: 'Resize Status column' }),
    ).toHaveAttribute('aria-valuenow', '138');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
    await page.locator('.view-settings > summary').click();
    await expect(page.getByLabel('Sort by', { exact: true })).toHaveValue(
      'status',
    );
    await expect(page.getByLabel('Sort direction')).toHaveValue('desc');
    await expect(
      page.getByRole('checkbox', { name: 'Hide done', exact: true }),
    ).not.toBeChecked();
    await expectReading('Row spacing', 'comfortable');
    await expect(page.getByLabel('Show Priority column')).not.toBeChecked();
    // Text size and row spacing remain independent in every combination used here.
    await changeReading('Text size', 'small');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '11px');
    await expect(page.locator('.issue-row').first()).toHaveCSS(
      'min-height',
      '40px',
    );
    await changeReading('Row spacing', 'compact');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '11px');
    await expect(page.locator('.issue-row').first()).toHaveCSS(
      'min-height',
      '30px',
    );
    await changeReading('Text size', 'large');
    await changeReading('Row spacing', 'comfortable');
    await page
      .getByRole('button', { name: 'Use as connection default' })
      .click();
    await changeReading('Text size', 'small');
    await page
      .getByRole('button', { name: 'Reset this root to default' })
      .click();
    await expectReading('Text size', 'small');
    await page.locator('.view-settings > summary').click();

    await changeReading('Text size', 'large');
    // An uncustomized root inherits the saved connection view, including Hide done.
    await openIssue('CAN-201');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
    await expect(
      page.getByRole('checkbox', { name: 'Hide done', exact: true }),
    ).not.toBeChecked();
    await expect(
      page.getByRole('button', { name: 'Sort by Priority', exact: true }),
    ).toHaveCount(0);
    await page.keyboard.press(`${modifier}+w`);

    await page.getByRole('tab', { name: /CAN-100/ }).click();
    await expect(issue('CAN-111').getByText(summary)).toBeVisible();
    await expect(issue('CAN-111').getByText('Highest')).toBeVisible();
    await expect(issue('CAN-111').getByText('Sam Rivera')).toBeVisible();
    await expect(issue('CAN-111').getByText('In Progress')).toBeVisible();
    await expectIssueBefore('CAN-112', 'CAN-111');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
    await expect(
      issue('CAN-100').locator(':scope > .issue-row .grab'),
    ).toHaveCount(0);
    await page
      .getByRole('button', { name: 'Sort by Priority', exact: true })
      .click();
    await expect(
      page.getByText('Loading Jira priority order…', { exact: false }),
    ).toHaveCount(0);
    await expect(
      page.getByRole('button', { name: /Reorder CAN-111/ }),
    ).toBeDisabled();
    await expect(
      page.getByText('Ranking is disabled while a column sort is active.', {
        exact: false,
      }),
    ).toBeVisible();
    await expectIssueBefore('CAN-111', 'CAN-112');
    const rankAttempts = await readFile(
      join(userData, 'rank-attempts.json'),
      'utf8',
    );
    const disabledHandle = page.getByRole('button', {
      name: /Reorder CAN-111/,
    });
    await expect(disabledHandle).toHaveAttribute('draggable', 'false');
    // Dispatch a shortcut directly too: the handler and write guard must reject it.
    await disabledHandle.dispatchEvent('keydown', {
      key: 'ArrowDown',
      altKey: true,
      bubbles: true,
    });
    await disabledHandle.dispatchEvent('dragstart', { bubbles: true });
    await issue('CAN-112')
      .locator(':scope > .issue-row')
      .dispatchEvent('drop', { bubbles: true });
    await page.waitForTimeout(100);
    expect(await readFile(join(userData, 'rank-attempts.json'), 'utf8')).toBe(
      rankAttempts,
    );
    await expectIssueBefore('CAN-111', 'CAN-112');
    for (const [name, first, second] of [
      ['Issue summary', 'CAN-111', 'CAN-112'],
      ['Assignee', 'CAN-112', 'CAN-111'],
      ['Status', 'CAN-111', 'CAN-112'],
    ]) {
      const header = page.getByRole('button', {
        name: `Sort by ${name}`,
        exact: true,
      });
      await header.click();
      await expectIssueBefore(first, second);
      await header.click();
      await expectIssueBefore(second, first);
      await expect(issue('CAN-111')).toHaveAttribute(
        'data-tree-parent',
        'CAN-110',
      );
      await expect(issue('CAN-111')).toBeVisible();
    }
    await page.locator('.view-settings > summary').click();
    await page.getByLabel('Sort by', { exact: true }).selectOption('rank');
    await page.locator('.view-settings > summary').click();
    await expectIssueBefore('CAN-112', 'CAN-111');
    const headerTop = (await page.locator('.column-head').boundingBox()).y;
    await page.locator('.tree-scroll').evaluate((element) => {
      element.style.maxHeight = '180px';
      element.scrollTop = 200;
    });
    expect(
      Math.abs(
        (await page.locator('.column-head').boundingBox()).y - headerTop,
      ),
    ).toBeLessThan(1);
    await page.locator('.tree-scroll').evaluate((element) => {
      element.style.maxHeight = '';
      element.scrollTop = 0;
    });

    await page.getByTitle('Open in Jira', { exact: true }).first().click();
    const errorText = page.locator('.error-banner span').first();
    await expect(errorText).toContainText(
      'Demo issues exist only in Canopy Electron.',
    );
    await expect(errorText).toHaveCSS('user-select', 'text');
    await errorText.selectText();
    await page.keyboard.press(`${modifier}+c`);
    expect(
      await app.evaluate(({ clipboard }) => clipboard.readText()),
    ).toContain('Demo issues exist only in Canopy Electron.');

    // Actual navigation filters participate in root views, defaults and history.
    await page.getByRole('tab', { name: /CAN-200/ }).click();
    await page.getByLabel('Filter priority').selectOption('3');
    await page.getByLabel('Filter status').selectOption('todo');
    await page.getByLabel('Filter assignee').selectOption('');
    await page.locator('.view-settings > summary').click();
    await changeReading('Text size', 'medium');
    await page.locator('.view-settings > summary').click();
    await page.getByRole('tab', { name: /CAN-100/ }).click();
    await page.getByLabel('Filter assignee').selectOption('me');
    await page.getByLabel('Filter status').selectOption('progress');
    await page.getByLabel('Filter priority').selectOption('2');
    await page
      .getByRole('checkbox', { name: 'Hide done', exact: true })
      .check();
    await page.locator('.view-settings > summary').click();
    await changeReading('Text size', 'small');
    await page
      .getByRole('button', { name: 'Use as connection default' })
      .click();
    await page.locator('.view-settings > summary').click();
    await page.getByRole('tab', { name: /CAN-200/ }).click();
    await expect(page.getByLabel('Filter priority')).toHaveValue('3');
    await expect(page.getByLabel('Filter status')).toHaveValue('todo');
    await expect(
      page.getByRole('checkbox', { name: 'Hide done', exact: true }),
    ).not.toBeChecked();
    await page.locator('.view-settings > summary').click();
    await page
      .getByRole('button', { name: 'Reset this root to default' })
      .click();
    await page.locator('.view-settings > summary').click();
    await expect(page.getByLabel('Filter assignee')).toHaveValue('me');
    await expect(page.getByLabel('Filter status')).toHaveValue('progress');
    await expect(page.getByLabel('Filter priority')).toHaveValue('2');
    await expect(
      page.getByRole('checkbox', { name: 'Hide done', exact: true }),
    ).toBeChecked();
    // A default can refer to a value absent from this root; show the active filter.
    await expect(
      page.getByLabel('Filter priority').locator('option:checked'),
    ).toContainText('not in this tree');
    await openIssue('CAN-201', false);
    await expect(page.getByLabel('Filter priority')).toHaveValue('2');
    await expect(page.getByLabel('Filter assignee')).toHaveValue('me');
    await page.keyboard.press(`${modifier}+w`);
    await page.getByRole('tab', { name: /CAN-100/ }).click();
    await page.getByLabel('Filter assignee').selectOption('');
    await page.getByLabel('Filter status').selectOption('');
    await page.getByLabel('Filter priority').selectOption('3');
    await page.getByRole('tab', { name: /CAN-200/ }).click();
    await page.getByRole('tab', { name: /CAN-100/ }).click();
    await page.getByLabel('Filter priority').selectOption('4');
    await page
      .getByRole('checkbox', { name: 'Hide done', exact: true })
      .uncheck();
    await page.locator('.view-settings > summary').click();
    await changeReading('Text size', 'large');
    await page.locator('.view-settings > summary').click();
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    await page.getByRole('button', { name: 'Back', exact: true }).click();
    await expect(page.getByLabel('Filter priority')).toHaveValue('3');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
    await expect(
      page.getByRole('checkbox', { name: 'Hide done', exact: true }),
    ).toBeChecked();
    // An unrelated root change must not replace the restored override.
    await page.getByRole('tab', { name: /CAN-200/ }).click();
    await page.locator('.view-settings > summary').click();
    await changeReading('Text size', 'large');
    await page.locator('.view-settings > summary').click();
    await page.getByRole('tab', { name: /CAN-100/ }).click();
    await expect(page.getByLabel('Filter priority')).toHaveValue('3');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
    await page
      .getByRole('tab', { name: /CAN-100/ })
      .click({ button: 'middle' });
    await page.keyboard.press(`${modifier}+Shift+t`);
    await expect(page.getByLabel('Filter priority')).toHaveValue('3');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
    await waitForSavedWorkspace((saved) => {
      const view = saved.rootViews?.[JSON.stringify(['demo', 'CAN-100'])];
      return (
        saved.tabs.some(
          (tab) => tab.rootKey === 'CAN-100' && tab.id === saved.activeTabId,
        ) &&
        view?.filters.priority === '3' &&
        saved.reading?.textSize === 'large' &&
        saved.reading.spacing === 'comfortable' &&
        !Object.hasOwn(view, 'textSize') &&
        !Object.hasOwn(view, 'spacing') &&
        view.hideDone
      );
    });
    await close();
    await launch();
    await expect(page.getByLabel('Filter priority')).toHaveValue('3');
    await expect(page.locator('.issue-tree')).toHaveCSS('font-size', '15px');
    await expect(
      page.getByRole('checkbox', { name: 'Hide done', exact: true }),
    ).toBeChecked();
    await auditGlobalReading();
    await page.getByLabel('Filter priority').selectOption('');
    await page
      .getByRole('checkbox', { name: 'Hide done', exact: true })
      .uncheck();
    await page.getByRole('button', { name: 'Expand', exact: true }).click();

    // Capability failures keep the tree readable and remove every rank action.
    await waitForSavedWorkspace((saved) =>
      saved.tabs.some(
        (tab) =>
          tab.rootKey === 'CAN-100' &&
          !tab.hideDone &&
          tab.expanded.includes('CAN-110'),
      ),
    );
    for (const state of ['unsupported', 'unknown']) {
      await close();
      await launch(false, { CANOPY_SMOKE_RANKING: state });
      await expect(
        page.getByRole('tree', { name: 'CAN-100 issue tree' }),
      ).toBeVisible();
      await expect(page.locator('.grab')).toHaveCount(0);
      await expect(
        page.getByText(
          state === 'unsupported'
            ? 'Jira Rank is unavailable for this tree.'
            : 'Ranking permissions could not be verified. Refresh to try again.',
          { exact: true },
        ),
      ).toBeVisible();
      await issue('CAN-111').dispatchEvent('keydown', {
        key: 'ArrowUp',
        altKey: true,
        bubbles: true,
      });
      await page.waitForTimeout(100);
      expect(
        JSON.parse(
          await readFile(join(userData, 'rank-attempts.json'), 'utf8'),
        ),
      ).toBe(0);
    }
    await close();
    await launch(false, { CANOPY_SMOKE_PRIORITY_FAILURES: '1' });
    await page.getByRole('button', { name: 'Next tasks' }).click();
    const priorityNextTasks = page.getByRole('region', { name: 'Next tasks' });
    await priorityNextTasks
      .getByLabel('Order next tasks by')
      .selectOption('priority');
    await priorityNextTasks
      .getByRole('button', { name: 'Retry priority order' })
      .click();
    await expect(
      priorityNextTasks.getByRole('button', { name: 'Retry priority order' }),
    ).toHaveCount(0);
    await close();
    await launch(false, { CANOPY_SMOKE_PRIORITY_FAILURES: '1' });
    await expect(
      page.getByRole('button', { name: /Reorder CAN-111/ }),
    ).toBeEnabled();
    await page
      .getByRole('button', { name: 'Sort by Priority', exact: true })
      .click();
    await expect(
      page.getByText('Priority order could not be loaded:', { exact: false }),
    ).toBeVisible();
    await expectIssueBefore('CAN-112', 'CAN-111');
    await expect(
      page.getByRole('button', { name: /Reorder CAN-111/ }),
    ).toBeDisabled();
    await page.getByRole('button', { name: 'Retry priority sort' }).click();
    await expect(
      page.getByText('Priority order could not be loaded:', { exact: false }),
    ).toHaveCount(0);
    await expectIssueBefore('CAN-111', 'CAN-112');
    await expect(issue('CAN-111')).toHaveAttribute(
      'data-tree-parent',
      'CAN-110',
    );
    await expect(issue('CAN-111')).toBeVisible();
    expect(
      JSON.parse(await readFile(join(userData, 'rank-attempts.json'), 'utf8')),
    ).toBe(0);
  }

  await auditMutationViews();

  await close();
  await writeFile(
    join(userData, 'workspace.json'),
    JSON.stringify({
      tabs: ['CAN-100', 'CAN-200'].map((rootKey) => ({
        id: `refresh-${rootKey}`,
        connectionId: 'demo',
        rootKey,
        expanded: [rootKey],
        hideDone: false,
        scrollTop: 0,
      })),
      activeTabId: 'refresh-CAN-200',
      shortcuts: {},
      theme: 'system',
      sidebarCollapsed: false,
    }),
  );
  await launch();
  await auditPalette(app, page);
  await auditSearch(app, page);
  // Search ends on a missing root. Persist the refresh fixture's active tab
  // before its reload rather than relying on an unfinished debounce.
  await page.getByRole('tab', { name: /CAN-200/ }).click();
  await expect(page.getByRole('tab', { name: /CAN-200/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );
  await page.evaluate(() => window.canopy.flushWorkspace());
  await waitForSavedWorkspace((saved) =>
    saved.tabs.some(
      (tab) => tab.id === saved.activeTabId && tab.rootKey === 'CAN-200',
    ),
  );
  await auditRefresh(app, page, resizeWindow);

  await page.getByTitle('Disconnect Canopy demo').click();
  await expect(page.getByText('Canopy demo', { exact: true })).toHaveCount(0);
  await expect(page.getByRole('tab')).toHaveCount(0);
  await waitForSavedWorkspace((saved) => saved.tabs.length === 0);
  await close();
  await launch();
  await expect(page.getByText('Canopy demo', { exact: true })).toHaveCount(0);
  await expect(page.getByRole('tab')).toHaveCount(0);
  const quittingProcess = app.process();
  // Native menu shortcuts need Electron input; CDP keyboard events bypass it.
  await app.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0].webContents.sendInputEvent({
      type: 'keyDown',
      keyCode: 'Q',
      modifiers: [process.platform === 'darwin' ? 'meta' : 'control'],
    });
  });
  await expect.poll(() => quittingProcess.exitCode).toBe(0);
  app = undefined;
  page = undefined;

  // An upgrade must discard persisted demo tabs while retaining preferences.
  await writeFile(
    join(userData, 'workspace.json'),
    JSON.stringify({
      tabs: [
        {
          id: 'legacy-demo',
          connectionId: 'demo',
          rootKey: 'CAN-100',
          expanded: [],
          hideDone: true,
          scrollTop: 0,
        },
      ],
      pinnedRoots: [{ connectionId: 'demo', rootKey: 'CAN-100' }],
      recentRoots: [{ connectionId: 'demo', rootKey: 'CAN-100' }],
      closedTabs: [
        {
          id: 'legacy-closed',
          connectionId: 'demo',
          rootKey: 'CAN-200',
          expanded: [],
          hideDone: true,
          scrollTop: 0,
        },
      ],
      activeTabId: 'legacy-demo',
      shortcuts: {},
      theme: 'dark',
      sidebarCollapsed: false,
    }),
  );
  await launch(true);
  expect(await page.evaluate(() => window.canopy.connections())).toEqual([]);
  await expect(page.getByRole('tab')).toHaveCount(0);
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await auditAppearance();
  await expect(
    page.getByRole('navigation', { name: 'Pinned roots' }).locator('li'),
  ).toHaveCount(0);
  await page.keyboard.press(`${modifier}+Shift+t`);
  await expect(page.getByRole('tab')).toHaveCount(0);

  await auditGithub(app, page);

  await auditRelationships(app, page);
  await auditInbox(app, page);

  await auditWorkflow(app, page);

  await auditPreview(
    app,
    page,
    async (savedWorkspace, currentIssue, created) => {
      await close();
      await launch(true);
      await installPreviewHandlers(app, true, currentIssue, created);
      await writeFile(
        join(userData, 'workspace.json'),
        JSON.stringify(savedWorkspace),
      );
      await page.reload();
      return { app, page };
    },
  );

  await auditAppearanceSaveOrdering();
  await auditAppearanceSaveFailure();

  await auditSidebarSample();

  await auditChildCreation(appPath, executablePath, env);
  await auditWorkspaceClose({
    launch,
    close,
    current: () => ({ app, page }),
    userData,
  });

  await auditCloseLifecycle({
    launch,
    close,
    current: () => ({ app, page }),
    userData,
  });
  await auditAuthoring(appPath, executablePath, env, authoringLifecycle);

  expect(pageErrors, pageErrors.map(String).join('\n')).toEqual([]);
  console.log(
    `Canopy Electron smoke test passed. Screenshot: ${screenshotPath}`,
  );
} catch (error) {
  smokeFailure = error;
  try {
    await captureFailure(error);
  } catch (diagnosticError) {
    console.error('Could not capture smoke diagnostics:', diagnosticError);
  }
} finally {
  for (const cleanup of [
    close,
    () => rm(userData, { recursive: true, force: true }),
  ]) {
    try {
      await cleanup();
    } catch (error) {
      if (smokeFailure) console.error('Smoke cleanup also failed:', error);
      else cleanupFailure ??= error;
    }
  }
}

if (smokeFailure) throw smokeFailure;
if (cleanupFailure) throw cleanupFailure;
