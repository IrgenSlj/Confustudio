import { expect, test } from '@playwright/test';

test('GB-1 edits and saves a real song through the designed controls', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  const instrument = page.getByRole('application', { name: 'CONFUstudio GB-1' });
  await expect(instrument).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeInViewport();
  expect(await page.locator('.gb-encoders').getByRole('slider').count()).toBe(8);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(page.viewportSize()!.width);
  const step = page.getByRole('button', { name: /^Step 3,/ });
  await expect(step).toHaveAttribute('aria-pressed', 'false');
  await step.click();
  await expect(step).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Func', exact: true }).click();
  await step.click();
  await expect(step).toHaveClass(/is-accent/);
  const tempo = page.getByRole('slider', { name: 'Tempo' });
  await tempo.focus();
  await page.keyboard.press('ArrowUp');
  await expect(tempo).toHaveAttribute('aria-valuetext', '123');
  await expect(page.locator('.gb-tools output')).toHaveText('saved');
  await page.reload();
  await expect(step).toHaveClass(/is-accent/);
  await expect(tempo).toHaveAttribute('aria-valuetext', '123');
  await page.getByRole('button', { name: 'Bass', exact: true }).click();
  await page.getByRole('button', { name: 'Sound', exact: true }).click();
  await expect(page.getByRole('slider', { name: 'Cutoff' })).toBeVisible();
  await page.getByRole('button', { name: 'Stage', exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'stage');
  await page.getByRole('button', { name: 'Mix', exact: true }).click();
  await expect(page.getByRole('slider', { name: 'Master Fader' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('GB-1 worklet drives the real playhead and output meter', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeVisible({ timeout: 8000 });
  await expect(page.locator('.cf-step.is-now')).toBeVisible();
  await page.getByRole('button', { name: 'Mix', exact: true }).click();
  const meter = page.getByRole('meter', { name: 'Output level' });
  await expect.poll(async () => Number(await meter.getAttribute('aria-valuenow'))).toBeGreaterThan(0.1);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
});

test('GB-1 advanced editing preserves block and arrangement commands', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Bass', exact: true }).click();
  await page.getByText('Advanced editing', { exact: true }).click();
  await page.getByLabel('Add effect').selectOption('confu.delay');
  const chain = page.getByRole('group', { name: 'Effect chain' });
  await expect(chain.getByText('Delay', { exact: true }).first()).toBeVisible();
  await page.getByRole('button', { name: 'Add arrangement row' }).click();
  const arrangement = page.getByRole('group', { name: 'Arrangement' });
  await expect(arrangement.getByRole('spinbutton', { name: 'Bars' })).toHaveValue('4');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(arrangement.getByRole('spinbutton', { name: 'Bars' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(chain.getByRole('button', { name: 'Move up' })).toHaveCount(0);
});
