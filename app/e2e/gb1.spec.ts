import { readFile } from 'node:fs/promises';
import { expect, type Page, test } from '@playwright/test';

async function openTool(page: Page, name: string) {
  const button = page.getByRole('button', { name: 'Tools', exact: true });
  if (await button.getAttribute('aria-expanded') !== 'true') await button.click();
  await page.getByRole('group', { name: 'Tools', exact: true }).getByRole('button', { name, exact: true }).click();
}

function panel(page: Page, name: string) {
  return page.getByRole(page.viewportSize()!.width < 990 ? 'dialog' : 'region', { name, exact: true });
}

test('GB-1 opens as a single instrument and reveals one tool at a time', async ({ page }) => {
  await page.goto('/');
  const device = page.locator('.gb-device');
  await expect(device).toBeVisible();
  await expect(page.locator('.gb-enclosure, .gb-studio-sheet, .gb-advanced')).toHaveCount(0);
  await expect(device.getByRole('slider')).toHaveCount(3);
  await expect(device.locator('.cf-step')).toHaveCount(16);
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeInViewport();
  await page.getByRole('button', { name: 'Tools', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Piano roll', exact: true })).toHaveCount(0);
  await openTool(page, 'Pedalboard');
  await expect(panel(page, 'Pedalboard')).toBeVisible();
  await openTool(page, 'Mixer');
  await expect(panel(page, 'Pedalboard')).toHaveCount(0);
  await expect(panel(page, 'Mixer')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(panel(page, 'Mixer')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Tools', exact: true })).toBeFocused();
  await page.reload();
  await expect(device).toBeVisible();
  await expect(page.locator('.gb-enclosure, .gb-studio-sheet, .gb-advanced')).toHaveCount(0);
});


test('GB-1 edits and saves a real song through the designed controls', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  const instrument = page.getByRole('application', { name: 'CONFUstudio GB-1' });
  await expect(instrument).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeInViewport();
  await expect(page.locator('.gb-live-controls').getByRole('slider')).toHaveCount(3);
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
  await openTool(page, 'Step and sound controls');
  await page.getByRole('tab', { name: 'Src', exact: true }).click();
  await page.getByRole('tab', { name: 'Fltr', exact: true }).click();
  await expect(page.getByRole('slider', { name: 'Cutoff', exact: true }).first()).toBeVisible();
  await openTool(page, 'Project');
  await page.getByRole('button', { name: 'Stage', exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'stage');
  await openTool(page, 'Mixer');
  await expect(page.getByRole('slider', { name: 'Master Fader' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('GB-1 worklet drives the real playhead and output meter', async ({ page }) => {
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

test('GB-1 edits the pedalboard live without stopping the groove', async ({ page }) => {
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

test('GB-1 pedalboard and arrangement use undoable Rust edits', async ({ page }) => {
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

test('GB-1 highlights beat boundaries and keeps message motion on the speaker', async ({ page }) => {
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

test('GB-1 grille pulses for the actual hits of a conditional ratcheted kick', async ({ page }) => {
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

test('GB-1 links a screen cell to its encoder and edits a real piano-roll note', async ({ page }) => {
  await page.goto('/');
  await openTool(page, 'Step and sound controls');
  const detailed = panel(page, 'Step and sound controls');
  const cell = detailed.getByRole('slider', { name: 'Tempo screen cell' });
  await cell.focus();
  await page.keyboard.press('ArrowUp');
  await expect(cell).toHaveAttribute('aria-valuetext', '123');
  await expect(detailed.getByRole('slider', { name: 'Tempo', exact: true })).toHaveAttribute('aria-valuetext', '123');
  await expect(detailed.locator('.gb-encoders .is-active')).toHaveCount(1);
  await detailed.getByRole('button', { name: 'Close panel' }).click();

  await page.getByRole('button', { name: 'Bass', exact: true }).click();
  await openTool(page, 'Piano roll');
  const roll = panel(page, 'Piano roll');
  const first = roll.getByRole('button', { name: /, step 1$/ });
  await first.focus();
  await page.keyboard.press('ArrowRight');
  await expect(roll.getByRole('button', { name: /, step 2$/ })).toBeAttached();
  await expect(first).toHaveCount(0);
});

test('GB-1 track edits persist and undo restores the exact lane', async ({ page }) => {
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

test('GB-1 keeps the dock accessible above cards and sheets at 390 by 640', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 640 });
  await page.goto('/');
  const play = page.getByRole('button', { name: 'Play', exact: true });
  await expect(play).toBeInViewport();
  await expect.poll(() => page.getByRole('button', { name: /^Step 16,/ }).evaluate((step) =>
    step.getBoundingClientRect().bottom <= document.querySelector('.gb-studio-dock')!.getBoundingClientRect().top,
  )).toBe(true);
  await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
  await expect(play).toBeInViewport();
  await openTool(page, 'Instrument');
  const sheet = page.getByRole('dialog', { name: 'Instrument' });
  await expect(sheet).toBeVisible();
  await sheet.getByRole('button', { name: 'Next track' }).click();
  await expect(sheet.getByRole('textbox', { name: 'Track name' })).toHaveValue('Snare');
  await expect(play).toBeInViewport();
  await sheet.getByRole('button', { name: 'Close panel' }).click();
  await expect(sheet).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
});

test('GB-1 reveals a keyboard-selected track in a crowded project', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  await openTool(page, 'Project');
  await expect(page.locator('.gb-tools output')).toHaveText('saved');
  await page.evaluate(async () => {
    const id = localStorage.getItem('confu.lastSong')!;
    await new Promise<void>((resolve, reject) => {
      const open = indexedDB.open('confustudio');
      open.onerror = () => reject(open.error);
      open.onsuccess = () => {
        const db = open.result;
        const tx = db.transaction('songs', 'readwrite');
        const store = tx.objectStore('songs');
        const get = store.get(id);
        get.onsuccess = () => {
          const entry = get.result;
          entry.song.tracks = [...entry.song.tracks, ...entry.song.tracks.map((lane: { patterns: unknown[][] }, index: number) => ({
            ...lane, id: 100 + index, name: `Track ${index + 8}`, patterns: lane.patterns.map(() => Array(16).fill(null)),
          }))];
          store.put(entry);
        };
        tx.oncomplete = () => { db.close(); resolve(); };
        tx.onerror = () => { db.close(); reject(tx.error); };
      };
    });
  });
  await page.reload();
  const tracks = page.getByRole('region', { name: 'Tracks', exact: true });
  const first = tracks.getByRole('button', { name: 'Kick', exact: true });
  await first.focus();
  await page.keyboard.press('End');
  const last = tracks.getByRole('button', { name: 'Track 14', exact: true });
  await expect(last).toBeFocused();
  await expect(last).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(() => last.evaluate((key) => {
    const column = key.parentElement!.getBoundingClientRect();
    const rail = key.closest('.gb-track-scroll')!.getBoundingClientRect();
    return column.left >= rail.left - 1 && column.right <= rail.right + 1;
  })).toBe(true);
  await page.locator('.gb-track-scroll').evaluate((rail) => { rail.scrollLeft = 0; });
  // TEMP diagnostic for WebKit (remove once fixed).
  for (const delay of [0, 300]) {
    await page.waitForTimeout(delay);
    console.log('DIAG', delay, await page.locator('.gb-track-scroll').evaluate((rail) => {
      const frame = rail.getBoundingClientRect();
      const key = [...rail.querySelectorAll<HTMLElement>('[data-track]')].at(-1)!.getBoundingClientRect();
      return JSON.stringify({ scrollLeft: rail.scrollLeft, client: rail.clientWidth, scroll: rail.scrollWidth,
        frame: [frame.left, frame.right], last: [key.left, key.right], justify: getComputedStyle(rail).justifyContent,
        selected: rail.querySelector('[data-selected]')?.getAttribute('data-track') });
    }));
  }
  const reveal = page.locator('.cf-tracks-off');
  await expect(reveal).toHaveText('Track 14 ›');
  await reveal.click();
  await expect(reveal).toHaveCount(0);
});

test('GB-1 opens an older browser song and saves edits through the Rust document', async ({ page }) => {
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

test('GB-1 pattern tools copy, paste and undo a clear', async ({ page }) => {
  await page.goto('/');
  await openTool(page, 'Step and sound controls');
  const controls = panel(page, 'Step and sound controls');
  const first = page.getByRole('button', { name: /^Step 1,/ });
  const fill = controls.getByRole('button', { name: 'Fill', exact: true });
  await page.keyboard.down('f');
  await expect(fill).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.up('f');
  await expect(fill).toHaveAttribute('aria-pressed', 'false');
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await controls.getByRole('button', { name: 'Copy pattern' }).click();
  await page.getByRole('button', { name: 'Next pattern' }).click();
  await expect(first).toHaveAttribute('aria-pressed', 'false');
  await controls.getByRole('button', { name: 'Paste pattern' }).click();
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await controls.getByRole('button', { name: 'Clear pattern' }).click();
  await expect(first).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.press('Control+z');
  await expect(first).toHaveAttribute('aria-pressed', 'true');
});

test('GB-1 releases tape stop back to the running mix', async ({ page }) => {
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
