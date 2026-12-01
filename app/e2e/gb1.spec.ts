import { readFile } from 'node:fs/promises';
import { expect, type Page, test } from '@playwright/test';

/** Gear lives in shelves (tabs on the box's right edge) and side panels. */
const TABS: Record<string, string> = { Pedalboard: 'Effects', Effects: 'Effects', Mixer: 'Mixer', 'Piano roll': 'Piano roll', Project: 'Song' };
const REGIONS: Record<string, string> = { Pedalboard: 'Effects', Project: 'Song' };

async function openTool(page: Page, name: string) {
  if (name === 'Instrument') {
    await page.getByRole('button', { name: 'Browse instruments', exact: true }).click();
    return;
  }
  const tab = page.getByRole('navigation', { name: 'Gear' }).getByRole('button', { name: TABS[name] ?? name, exact: true });
  if (await tab.getAttribute('aria-pressed') !== 'true') await tab.click();
}

function panel(page: Page, name: string) {
  return page.getByRole('region', { name: REGIONS[name] ?? name, exact: true });
}

test('CONFUstudio opens as one box and slides gear in one shelf at a time', async ({ page }) => {
  await page.goto('/');
  const device = page.locator('.gb-device');
  await expect(device).toBeVisible();
  await expect(page.locator('.cx-shelf, .cx-side')).toHaveCount(0);
  await expect(page.getByRole('group', { name: 'Performance controls' }).getByRole('slider')).toHaveCount(6);
  await expect(device.locator('.cf-step')).toHaveCount(16);
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeInViewport();
  await expect(page.getByRole('navigation', { name: 'Gear' }).getByRole('button', { name: 'Piano roll' })).toHaveCount(0);
  await openTool(page, 'Effects');
  await expect(panel(page, 'Effects')).toBeVisible();
  await openTool(page, 'Mixer');
  await expect(panel(page, 'Effects')).toHaveCount(0);
  await expect(panel(page, 'Mixer')).toBeVisible();
  await page.locator('.cx-studio').focus();
  await page.keyboard.press('Escape');
  await expect(panel(page, 'Mixer')).toHaveCount(0);
  await page.reload();
  await expect(device).toBeVisible();
  await expect(page.locator('.cx-shelf, .cx-side')).toHaveCount(0);
});

test('edits and saves a real song through the designed controls', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  const instrument = page.getByRole('application', { name: 'CONFUstudio' });
  await expect(instrument).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeInViewport();
  await expect(page.getByRole('heading', { name: 'CONFUstudio' })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(page.viewportSize()!.width);
  const step = page.getByRole('button', { name: /^Step 3,/ });
  await expect(step).toHaveAttribute('aria-pressed', 'false');
  await step.click();
  await expect(step).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Func', exact: true }).click();
  await step.click();
  await expect(step).toHaveClass(/is-accent/);
  const tempo = page.getByRole('slider', { name: 'Tempo', exact: true });
  await tempo.focus();
  await page.keyboard.press('ArrowUp');
  await expect(tempo).toHaveAttribute('aria-valuetext', '123');
  await openTool(page, 'Project');
  await expect(page.locator('.gb-tools output')).toHaveText('saved');
  await page.reload();
  await expect(step).toHaveClass(/is-accent/);
  await expect(tempo).toHaveAttribute('aria-valuetext', '123');
  await page.getByRole('button', { name: 'Bass', exact: true }).click();
  await page.getByRole('tab', { name: 'Src', exact: true }).click();
  await page.getByRole('tab', { name: 'Fltr', exact: true }).click();
  await expect(page.getByRole('slider', { name: 'Cutoff', exact: true }).first()).toBeVisible();
  await openTool(page, 'Project');
  await page.getByRole('button', { name: 'Stage', exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'stage');
  await openTool(page, 'Mixer');
  await expect(page.getByRole('slider', { name: 'Master Level' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('worklet drives the real playhead and output meter', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeVisible({ timeout: 8000 });
  await expect(page.locator('.cf-step.is-now')).toBeVisible();
  await openTool(page, 'Mixer');
  const meter = page.getByRole('meter', { name: 'Output level' });
  await expect.poll(async () => Number(await meter.getAttribute('aria-valuenow'))).toBeGreaterThan(0.1);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
});

test('edits the pedalboard live without stopping the groove', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Bass', exact: true }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const stop = page.getByRole('button', { name: 'Stop', exact: true });
  await expect(stop).toBeVisible({ timeout: 8000 });
  await openTool(page, 'Pedalboard');
  const board = panel(page, 'Pedalboard');
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'Delay', exact: true }).click();
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toBeVisible();
  await board.getByRole('button', { name: 'Remove Delay' }).click();
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toHaveCount(0);
  // The transport never stopped and the playhead keeps moving.
  await expect(stop).toBeVisible();
  const now = () => page.locator('.cf-step.is-now').getAttribute('aria-label');
  const first = await now();
  await expect.poll(now).not.toBe(first);
});

test('pedalboard and arrangement use undoable Rust edits', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Bass', exact: true }).click();
  await openTool(page, 'Pedalboard');
  const board = panel(page, 'Pedalboard');
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'Delay', exact: true }).click();
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toBeVisible();
  await openTool(page, 'Project');
  await page.getByText('Advanced editing', { exact: true }).click();
  await page.getByRole('button', { name: 'Add arrangement row' }).click();
  const arrangement = page.getByRole('group', { name: 'Arrangement' });
  await expect(arrangement.getByRole('spinbutton', { name: 'Bars' })).toHaveValue('4');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(arrangement.getByRole('spinbutton', { name: 'Bars' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await openTool(page, 'Pedalboard');
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toHaveCount(0);
});

test('highlights beat boundaries and keeps message motion on the speaker', async ({ page }) => {
  await page.goto('/');
  const speaker = page.getByRole('button', { name: 'Audition selected track' });
  await expect(speaker.locator('canvas')).toBeVisible();
  await expect(page.locator('.gb-keynum.is-beat')).toHaveText(['01', '05', '09', '13']);
  await expect(page.locator('.gb-keynum.is-end')).toHaveText('16');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByText('PLAY 122', { exact: true })).toBeAttached();
  await expect.poll(() => page.locator('.gb-device').evaluate((device) =>
    device.getAnimations().some((animation) => animation.effect instanceof KeyframeEffect && animation.effect.target === device),
  )).toBe(false);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await expect.poll(() => speaker.locator('.cf-speaker-insert').evaluate((insert) => insert.getAnimations().length)).toBe(0);
});

test('grille pulses for the actual hits of a conditional ratcheted kick', async ({ page, browserName }) => {
  // Headless WebKit has no audio device, so its output clock never runs and
  // fast ratchet pulses are not paced per frame. Chrome and Firefox cover it.
  test.fixme(browserName === 'webkit', 'grille pulse pacing without a WebKit output device');
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.addInitScript(() => {
    const animate = HTMLElement.prototype.animate;
    HTMLElement.prototype.animate = function (keyframes, options) {
      if (this.classList.contains('cf-speaker-insert') && document.querySelector('.cf-step.is-now')?.getAttribute('aria-label')?.startsWith('Step 1,')) {
        this.dataset.stepOnePulses = String(Number(this.dataset.stepOnePulses ?? 0) + 1);
      }
      return animate.call(this, keyframes, options);
    };
  });
  await page.goto('/');
  await openTool(page, 'Project');
  await page.getByText('Advanced editing', { exact: true }).click();
  await page.getByRole('combobox', { name: 'Condition', exact: true }).selectOption('2');
  const ratchet = page.getByRole('spinbutton', { name: 'Ratchet', exact: true });
  await ratchet.fill('3');
  await ratchet.press('Tab');
  await expect(page.locator('.gb-tools output')).toHaveText('saved');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const speaker = page.getByRole('button', { name: 'Audition selected track' }).locator('.cf-speaker-insert');
  await expect.poll(async () => Number(await speaker.getAttribute('data-step-one-pulses'))).toBeGreaterThanOrEqual(2);
});

test('links a screen cell to its encoder and edits a real piano-roll note', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('tab', { name: 'Seq', exact: true }).click();
  const cell = page.getByRole('slider', { name: 'Tempo screen cell' });
  await cell.focus();
  await page.keyboard.press('ArrowUp');
  await expect(cell).toHaveAttribute('aria-valuetext', '123');
  await expect(page.getByRole('slider', { name: 'Tempo', exact: true })).toHaveAttribute('aria-valuetext', '123');

  await page.getByRole('button', { name: 'Bass', exact: true }).click();
  await openTool(page, 'Piano roll');
  const roll = panel(page, 'Piano roll');
  await roll.getByRole('combobox', { name: 'Scale' }).selectOption('Minor');
  await expect(roll.locator('.gb-roll-row.is-scale').first()).toBeAttached();
  const first = roll.getByRole('button', { name: /, step 1$/ });
  await first.focus();
  await page.keyboard.press('ArrowRight');
  await expect(roll.getByRole('button', { name: /, step 2$/ })).toBeAttached();
  await expect(first).toHaveCount(0);
});

test('track edits persist and undo restores the exact lane', async ({ page }) => {
  await page.goto('/');
  await openTool(page, 'Mixer');
  await page.getByRole('button', { name: 'Add track', exact: true }).click();
  const instrument = panel(page, 'Instrument');
  await instrument.getByRole('button', { name: 'Synth', exact: true }).click();
  const name = instrument.getByRole('textbox', { name: 'Track name' });
  await expect(name).toBeFocused();
  await name.fill('Pluck');
  await name.press('Enter');
  await expect(page.getByRole('button', { name: 'Pluck', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await instrument.getByRole('button', { name: 'Delete track', exact: true }).click();
  await instrument.getByRole('button', { name: 'Confirm delete', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pluck', exact: true })).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo delete' }).click();
  await expect(page.getByRole('button', { name: 'Pluck', exact: true })).toBeAttached();
  await openTool(page, 'Project');
  await expect(page.locator('.gb-tools output')).toHaveText('saved');
  await page.reload();
  await expect(page.getByRole('button', { name: 'Pluck', exact: true })).toBeAttached();
});

test('CONFUstudio stacks into one column on a 390 px phone', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 640 });
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
  await expect(page.locator('.cx-screen')).toBeInViewport();
  await openTool(page, 'Instrument');
  const instrument = panel(page, 'Instrument');
  await expect(instrument).toBeVisible();
  await expect(instrument.getByRole('textbox', { name: 'Track name' })).toHaveValue('Kick');
  await instrument.getByRole('button', { name: 'Close panel' }).click();
  await expect(instrument).toHaveCount(0);
  await openTool(page, 'Mixer');
  await expect(panel(page, 'Mixer')).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
});

test('the track strip selects, mutes on double tap and reorders by hold-and-drag', async ({ page }) => {
  await page.goto('/');
  const strip = page.getByRole('region', { name: 'Tracks', exact: true });
  const names = () => strip.locator('[data-lane] .cx-tkey-name').allTextContents();
  const snare = strip.getByRole('button', { name: 'Snare', exact: true });
  await snare.click();
  await expect(snare).toHaveAttribute('aria-pressed', 'true');
  await snare.dblclick();
  await expect(snare).toHaveClass(/is-off/);
  await snare.dblclick();
  await expect(snare).not.toHaveClass(/is-off/);
  const hat = await strip.getByRole('button', { name: 'Hat', exact: true }).boundingBox();
  const from = (await snare.boundingBox())!;
  await page.mouse.move(from.x + 20, from.y + 20);
  await page.mouse.down();
  await page.waitForTimeout(500);
  await page.mouse.move(hat!.x + hat!.width / 2 + 10, from.y + 20, { steps: 8 });
  await page.mouse.up();
  await expect.poll(names).toEqual(['Kick', 'Clap', 'Hat', 'Snare', 'Open', 'Bass', 'Lead']);
  // Keyboard: arrows select, Alt+arrows move.
  await strip.getByRole('button', { name: 'Kick', exact: true }).focus();
  await page.keyboard.press('Alt+ArrowRight');
  await expect.poll(names).toEqual(['Clap', 'Kick', 'Hat', 'Snare', 'Open', 'Bass', 'Lead']);
  await page.keyboard.press('ArrowRight');
  await expect(strip.getByRole('button', { name: 'Hat', exact: true })).toBeFocused();
});

test('opens an older browser song and saves edits through the Rust document', async ({ page }) => {
  const song = await readFile(new URL('../../tests/doc/v1-song.json', import.meta.url), 'utf8');
  await page.addInitScript((legacy) => localStorage.setItem('confu.song.v1', legacy), song);
  await page.goto('/');
  const tempo = page.getByRole('slider', { name: 'Tempo', exact: true });
  await expect(tempo).toHaveAttribute('aria-valuetext', '99');
  await expect(page.getByRole('button', { name: /^Step 3, on/ })).toHaveAttribute('aria-pressed', 'true');
  await tempo.press('ArrowUp');
  await openTool(page, 'Project');
  await expect(page.locator('.gb-tools output')).toHaveText('saved');
  await page.reload();
  await expect(tempo).toHaveAttribute('aria-valuetext', '100');
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
});

test('pattern tools copy, paste and undo a clear', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('tab', { name: 'Seq', exact: true }).click();
  const screen = page.getByRole('tabpanel', { name: 'Screen' });
  const first = page.getByRole('button', { name: /^Step 1,/ });
  const fill = page.getByRole('button', { name: 'Fill', exact: true });
  await page.locator('.cx-studio').focus();
  await page.keyboard.down('f');
  await expect(fill).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.up('f');
  await expect(fill).toHaveAttribute('aria-pressed', 'false');
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await screen.getByRole('button', { name: 'Copy', exact: true }).click();
  await page.locator('.cx-studio').focus();
  await page.keyboard.press(']');
  await expect(first).toHaveAttribute('aria-pressed', 'false');
  await screen.getByRole('button', { name: 'Paste', exact: true }).click();
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await screen.getByRole('button', { name: 'Clear', exact: true }).click();
  await expect(first).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.press('Control+z');
  await expect(first).toHaveAttribute('aria-pressed', 'true');
});

test('releases tape stop back to the running mix', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeVisible({ timeout: 8000 });
  await openTool(page, 'Mixer');
  const meter = page.getByRole('meter', { name: 'Output level' });
  const level = async () => Number(await meter.getAttribute('aria-valuenow'));
  await expect.poll(level).toBeGreaterThan(0.1);
  await page.keyboard.down('h');
  await expect.poll(level).toBe(0);
  await page.keyboard.up('h');
  await expect.poll(level).toBeGreaterThan(0.1);
});
