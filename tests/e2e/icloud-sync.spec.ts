import { expect, type Page, test } from '@playwright/test';

const status = {
  available: true,
  enabled: true,
  informed: false,
  paused: null,
  account: 'available',
  busy: false,
  error: null,
  syncedAt: Date.now(),
  pending: 0,
  held: 0,
  replaced: 0,
};
/** Stands in for the app's native side. `window.sync` holds its state and the commands it got. */
async function open(page: Page, overrides = {}) {
  await page.addInitScript(
    (initial) => {
      const sync = { status: initial, calls: [] as string[], changed: [] as string[], names: [] };
      Object.assign(window, { sync, isTauri: true });
      Object.assign(window, {
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
        __TAURI_INTERNALS__: {
          transformCallback: () => 1,
          invoke: async (cmd: string, args: { enabled?: boolean }) => {
            sync.calls.push(cmd);
            if (cmd === 'read_training')
              return { version: 1, sessions: [], results: [], actuals: {}, recovery: null };
            if (cmd === 'distribution_channel') return 'app-store';
            if (cmd === 'get_close_behavior') return 'minimize';
            if (cmd === 'read_workout_templates')
              return {
                version: 2,
                collections: [],
                templates: sync.names.map((name, i) => ({
                  id: `w${i}`,
                  name,
                  config: {
                    type: 'countdown',
                    durationSeconds: 60,
                    leadInSeconds: 5,
                    warningSeconds: 3,
                    exercises: [],
                  },
                })),
              };
            if (cmd === 'sync_status') return sync.status;
            if (cmd === 'sync_exchange')
              return { status: sync.status, changed: sync.changed.splice(0), preferences: {} };
            if (cmd === 'set_sync_enabled') {
              sync.status = {
                ...sync.status,
                enabled: !!args.enabled,
                informed: true,
                paused: null,
              };
              return sync.status;
            }
            if (cmd === 'delete_synced_data') {
              sync.status = { ...sync.status, enabled: false, paused: 'deleted' as never };
              return sync.status;
            }
            return null;
          },
        },
      });
    },
    { ...status, ...overrides },
  );
  await page.goto('/');
}
const section = async (page: Page) => {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'iCloud', exact: true }).click();
};

test('the first opening explains that sync is on and offers to turn it off', async ({ page }) => {
  await open(page);
  const notice = page.getByRole('dialog', { name: 'Your workouts, on all your devices' });
  await expect(notice).toContainText('your own iCloud account');
  await notice.getByRole('button', { name: 'Turn off sync' }).click();
  await expect(notice).toBeHidden();
  await section(page);
  const toggle = page.getByRole('checkbox', { name: 'Sync with iCloud' });
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(toggle).toBeChecked();
  await expect(page.getByRole('status').filter({ hasText: 'Up to date.' })).toBeVisible();
});
test('the notice fits a small phone and Escape keeps the default', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 667 });
  await open(page);
  const notice = page.getByRole('dialog', { name: 'Your workouts, on all your devices' });
  for (const name of ['Turn off sync', 'Continue'])
    await expect(notice.getByRole('button', { name })).toBeInViewport({ ratio: 1 });
  await page.keyboard.press('Escape');
  await expect(notice).toBeHidden();
  await section(page);
  await expect(page.getByRole('checkbox', { name: 'Sync with iCloud' })).toBeChecked();
});
test('a workout from another device appears without reloading', async ({ page }) => {
  await open(page, { informed: true });
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  await expect(page.getByText('From my phone')).toHaveCount(0);
  await page.evaluate(() => {
    Object.assign((window as never as { sync: object }).sync, {
      names: ['From my phone'],
      changed: ['templates'],
    });
  });
  await expect(page.getByText('From my phone').first()).toBeVisible({ timeout: 10_000 });
});
test('problems and deleting the iCloud data are explained', async ({ page }) => {
  await open(page, { informed: true, error: 'Your iCloud storage is full.', held: 2 });
  await section(page);
  await expect(page.getByText('Your iCloud storage is full.')).toBeVisible();
  await expect(page.getByText('2 items in iCloud cannot be read')).toBeVisible();
  await page.getByRole('button', { name: 'Delete data from iCloud…' }).click();
  const confirm = page.getByRole('dialog', { name: 'Delete NextRound data from iCloud?' });
  await expect(confirm).toContainText('turns sync off on all your devices');
  await confirm.getByRole('button', { name: 'Delete from iCloud' }).click();
  await expect(confirm).toBeHidden();
  await expect(page.getByText('The NextRound data in iCloud was deleted')).toBeVisible();
});
test('the About page says where data is kept', async ({ page }) => {
  await open(page, { informed: true });
  await section(page);
  await page.getByRole('button', { name: 'About' }).click();
  await expect(page.getByText('sync through your own iCloud account')).toBeVisible();
});
test('builds without iCloud say so and send nothing', async ({ page }) => {
  await open(page, { available: false });
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await section(page);
  await expect(page.getByText('not available in this version')).toBeVisible();
  await expect(page.getByRole('checkbox', { name: 'Sync with iCloud' })).toHaveCount(0);
  const calls = await page.evaluate(
    () => (window as never as { sync: { calls: string[] } }).sync.calls,
  );
  expect(calls).not.toContain('sync_exchange');
});
