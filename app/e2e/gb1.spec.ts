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

test('GB-1 highlights beat boundaries and keeps message motion on the speaker', async ({ page }) => {
  await page.goto('/');
  const speaker = page.getByRole('button', { name: 'Speaker messages' });
  await expect(speaker).toHaveAttribute('aria-pressed', 'true');
  await expect(speaker.locator('.gb-grille-message')).toHaveText('SEQ');
  await speaker.click();
  await expect(speaker.locator('.gb-grille-message')).toHaveCount(0);
  await speaker.click();
  await expect(page.locator('.gb-keynum.is-beat')).toHaveText(['01', '05', '09', '13']);
  await expect(page.locator('.gb-keynum.is-end')).toHaveText('16');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(speaker.locator('.gb-grille-message')).toHaveText('PLAY');
  await expect.poll(() => page.locator('.gb-device').evaluate((device) =>
    device.getAnimations().some((animation) => animation.effect instanceof KeyframeEffect && animation.effect.target === device),
  )).toBe(false);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await expect(speaker.locator('.gb-grille-message')).toHaveCSS('animation-name', 'none');
});

test('GB-1 grille pulses for the actual hits of a conditional ratcheted kick', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.addInitScript(() => {
    const animate = HTMLElement.prototype.animate;
    HTMLElement.prototype.animate = function (keyframes, options) {
      if (this.classList.contains('gb-grille') && document.querySelector('.cf-step.is-now')?.getAttribute('aria-label')?.startsWith('Step 1,')) {
        this.dataset.stepOnePulses = String(Number(this.dataset.stepOnePulses ?? 0) + 1);
      }
      return animate.call(this, keyframes, options);
    };
  });
  await page.goto('/');
  await page.getByText('Advanced editing', { exact: true }).click();
  await page.getByRole('combobox', { name: 'Condition', exact: true }).selectOption('2');
  const ratchet = page.getByRole('spinbutton', { name: 'Ratchet', exact: true });
  await ratchet.fill('3');
  await ratchet.press('Tab');
  await expect(page.locator('.gb-tools output')).toHaveText('saved');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const speaker = page.getByRole('button', { name: 'Speaker messages' });
  await expect.poll(async () => Number(await speaker.getAttribute('data-step-one-pulses'))).toBeGreaterThanOrEqual(2);
});
