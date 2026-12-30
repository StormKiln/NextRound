import { expect, type Page, test } from '@playwright/test';

const devices = {
  'iPhone portrait': { width: 402, height: 874, insets: [62, 0, 34, 0] },
  'small iPhone portrait': { width: 375, height: 667, insets: [20, 0, 0, 0] },
  'iPhone landscape': { width: 874, height: 402, insets: [0, 62, 21, 62] },
  'iPad portrait': { width: 834, height: 1194, insets: [32, 0, 20, 0] },
  'iPad landscape': { width: 1194, height: 834, insets: [32, 0, 20, 0] },
  'narrow iPad window': { width: 507, height: 1000, insets: [32, 0, 20, 0] },
};

async function open(page: Page, insets: number[]) {
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Set a countdown' })).toBeVisible();
  // Desktop browsers report no safe area, so stand in for the notch and Home indicator.
  await page.addStyleTag({
    content: `:root { ${['top', 'right', 'bottom', 'left']
      .map((side, i) => `--safe-${side}: ${insets[i]}px;`)
      .join(' ')} }`,
  });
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
