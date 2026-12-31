import { expect, type Page, test } from '@playwright/test';

const devices = {
  'iPhone portrait': { width: 402, height: 874, insets: [62, 0, 34, 0] },
  'small iPhone portrait': { width: 375, height: 667, insets: [20, 0, 0, 0] },
  'iPhone landscape': { width: 874, height: 402, insets: [0, 62, 21, 62] },
  'iPad portrait': { width: 834, height: 1194, insets: [32, 0, 20, 0] },
  'iPad landscape': { width: 1194, height: 834, insets: [32, 0, 20, 0] },
  'narrow iPad window': { width: 507, height: 1000, insets: [32, 0, 20, 0] },
};

async function open(page: Page, insets: number[], path = '/') {
  await page.goto(path);
  await expect(page.getByRole('heading', { level: 1 }).first()).toBeVisible();
  // Desktop browsers report no safe area, so stand in for the notch and Home indicator.
  await page.addStyleTag({
    content: `:root { ${['top', 'right', 'bottom', 'left']
      .map((side, i) => `--safe-${side}: ${insets[i]}px;`)
      .join(' ')} }`,
  });
}

async function box(page: Page, selector: string) {
  const found = await page.locator(selector).boundingBox();
  if (!found) throw new Error(`Missing layout box for ${selector}`);
  return found;
}

/** Controls that are cut off, too small to tap, or would make iOS zoom when focused. */
function layoutProblems(page: Page) {
  return page.evaluate(() => {
    const problems: string[] = [];
    if (document.documentElement.scrollWidth > innerWidth) problems.push('page scrolls sideways');
    const root = document.querySelector('dialog[open]') ?? document.body;
    for (const element of root.querySelectorAll<HTMLElement>('button, input, select, textarea')) {
      const box = element.getBoundingClientRect();
      if (!box.width || element.closest('.sr-only')) continue;
      const name = element.getAttribute('aria-label') ?? element.textContent ?? element.id;
      if (box.left < -1 || box.right > innerWidth + 1) problems.push(`${name} is cut off`);
      if (element.matches('[type=checkbox], [type=radio], [type=range]')) continue;
      if (box.height < 43.5) problems.push(`${name} is ${Math.round(box.height)}px tall`);
      if (!element.matches('button') && Number.parseFloat(getComputedStyle(element).fontSize) < 16)
        problems.push(`${name} zooms on focus`);
    }
    return problems;
  });
}

for (const [device, { width, height, insets }] of Object.entries(devices)) {
  test.describe(device, () => {
    test.use({ viewport: { width, height }, hasTouch: true });

    test('screens and dialogs fit and can be tapped', async ({ page }) => {
      await open(page, insets);
      expect(await layoutProblems(page)).toEqual([]);

      await page.getByRole('button', { name: 'Settings', exact: true }).click();
      expect(await layoutProblems(page)).toEqual([]);
      const dialog = await page.locator('dialog[open]').boundingBox();
      expect(dialog?.y).toBeGreaterThanOrEqual(insets[0]);
      expect((dialog?.y ?? 0) + (dialog?.height ?? 0)).toBeLessThanOrEqual(height - insets[2]);
      await page.getByRole('button', { name: 'Close Settings' }).click();

      await page.getByRole('button', { name: 'Build an EMOM' }).click();
      expect(await layoutProblems(page)).toEqual([]);
      await page.getByRole('button', { name: 'Replace Air squat' }).click();
      await expect(page.locator('.picker-dialog')).toBeVisible();
      expect(await layoutProblems(page)).toEqual([]);
      // The filters once collapsed to one letter per line.
      const label = page.getByText('Group exercises by');
      expect((await label.boundingBox())?.height).toBeLessThan(60);
    });

    test('history and exercises fit', async ({ page }) => {
      for (const path of ['/history', '/exercises']) {
        await open(page, insets, path);
        expect(await layoutProblems(page)).toEqual([]);
      }
    });

    test('a session keeps the timer between its banner and footer', async ({ page }) => {
      await open(page, insets);
      await page.getByRole('button', { name: 'Build a session', exact: true }).click();
      await page.getByLabel('Session name', { exact: true }).fill('Morning flow');
      for (const mode of ['EMOM', 'AMRAP']) {
        await page.getByRole('button', { name: `Add ${mode} block`, exact: true }).click();
        await page.getByRole('button', { name: 'Add block to session', exact: true }).click();
      }
      expect(await layoutProblems(page)).toEqual([]);
      await page.getByRole('button', { name: 'Start session', exact: true }).click();
      await expect(page.locator('.timer-face')).toBeVisible();
      expect(await layoutProblems(page)).toEqual([]);
      const banner = await box(page, '.training-banner');
      const timer = await box(page, '.timer-face');
      const movement = await box(page, '.movement');
      const footer = await box(page, '.session-footer');
      expect(timer.y).toBeGreaterThanOrEqual(banner.y + banner.height);
      expect(timer.y + timer.height).toBeLessThanOrEqual(footer.y);
      // Side by side when there is room, stacked when there is not.
      if (width > 580) expect(movement.x).toBeGreaterThanOrEqual(timer.x + timer.width);
      else expect(movement.y).toBeGreaterThanOrEqual(timer.y + timer.height);
    });

    for (const [mode, build] of [
      ['EMOM', 'Build an EMOM'],
      ['AMRAP', 'Build an AMRAP'],
      ['Ladder', 'Build a Ladder'],
    ])
      test(`${mode} keeps the clock and controls on screen`, async ({ page }) => {
        await open(page, insets);
        await page.getByRole('button', { name: build }).click();
        if (mode === 'Ladder') {
          // The only mode that starts without exercises.
          await page.getByRole('button', { name: 'Custom exercise', exact: true }).click();
          await page.getByLabel('Exercise name').fill('Test squat');
          await page.getByRole('button', { name: 'Add custom exercise', exact: true }).click();
        }
        await page.locator('.start-button').click();
        if (mode !== 'EMOM')
          await expect(page.getByRole('button', { name: 'Complete movement' })).toBeInViewport({
            ratio: 1,
            timeout: 15_000,
          });
        for (const target of [
          page.getByTestId('round-clock'),
          page.getByRole('button', { name: 'Pause workout' }),
          page.getByRole('button', { name: 'Stop workout' }),
        ]) {
          await expect(target).toBeVisible();
          const box = await target.boundingBox();
          if (!box) throw new Error('Missing layout box');
          expect(box.y).toBeGreaterThanOrEqual(insets[0]);
          expect(box.y + box.height).toBeLessThanOrEqual(height - insets[2]);
          expect(box.x).toBeGreaterThanOrEqual(insets[3]);
          expect(box.x + box.width).toBeLessThanOrEqual(width - insets[1]);
        }
        expect(await layoutProblems(page)).toEqual([]);
      });
  });
}

test('exercises reorder by touch', async ({ page, context }) => {
  await page.setViewportSize({ width: 402, height: 874 });
  await open(page, [62, 0, 34, 0]);
  await page.getByRole('button', { name: 'Build an EMOM' }).click();
  const names = page.locator('.exercise-entry h3');
  await expect(names.first()).toHaveText('Air squat');
  const handle = page.getByRole('button', { name: 'Reorder Air squat' });
  await handle.scrollIntoViewIfNeeded();
  const from = await handle.boundingBox();
  const to = await page.getByRole('button', { name: 'Reorder Push-up' }).boundingBox();
  if (!from || !to) throw new Error('Missing reorder handles');
  const cdp = await context.newCDPSession(page);
  const x = from.x + from.width / 2;
  const touch = (type: 'touchStart' | 'touchMove' | 'touchEnd', y?: number) =>
    cdp.send('Input.dispatchTouchEvent', { type, touchPoints: y === undefined ? [] : [{ x, y }] });
  await touch('touchStart', from.y + 20);
  for (let step = 1; step <= 8; step++)
    await touch('touchMove', from.y + 20 + ((to.y - from.y + 30) * step) / 8);
  await touch('touchEnd');
  await expect(names.first()).toHaveText('Push-up');
  await expect(names.nth(1)).toHaveText('Air squat');
});

test.describe('iPad with a hardware keyboard', () => {
  test.use({ viewport: { width: 1194, height: 834 }, hasTouch: true });

  test('focus shows, dialogs close with Escape and session blocks reorder', async ({ page }) => {
    await open(page, [32, 0, 20, 0]);
    const settings = page.getByRole('button', { name: 'Settings', exact: true });
    for (let i = 0; i < 10; i++) {
      await page.keyboard.press('Tab');
      if (await settings.evaluate((element) => element === document.activeElement)) break;
    }
    await expect(settings).toBeFocused();
    await expect(settings).toHaveCSS('outline-style', 'solid');
    await page.keyboard.press('Enter');
    await expect(page.locator('.settings-dialog')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.locator('.settings-dialog')).toBeHidden();
    await expect(settings).toBeFocused();

    await page.getByRole('button', { name: 'Build a session', exact: true }).click();
    for (const mode of ['EMOM', 'Countdown']) {
      await page.getByRole('button', { name: `Add ${mode} block`, exact: true }).click();
      await page.getByRole('button', { name: 'Add block to session', exact: true }).click();
    }
    await page.getByRole('button', { name: 'Move block 2 up' }).press('Enter');
    await expect(page.getByLabel('Block 1 name')).toHaveValue('Countdown');
    await expect(page.getByLabel('Block 2 name')).toHaveValue('EMOM');
  });
});
