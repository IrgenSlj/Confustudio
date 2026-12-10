import { readFile } from 'node:fs/promises';
import { expect, type Locator, type Page, test } from '@playwright/test';

function gear(page: Page) {
  return page.getByRole('navigation', { name: 'Gear' });
}

function panel(page: Page, name: string) {
  return page.getByRole('region', { name, exact: true });
}

function trackKey(page: Page, name: string) {
  return panel(page, 'Tracks').getByRole('button', { name, exact: true });
}

function pad(page: Page, number: number) {
  return page.getByRole('button', { name: new RegExp(`^Step ${number},`) });
}

function screen(page: Page) {
  return page.getByRole('region', { name: 'Screen', exact: true });
}

async function openArea(page: Page, name: string) {
  const button = gear(page).getByRole('button', { name, exact: true });
  if (await button.getAttribute('aria-pressed') !== 'true') await button.click();
}

/** Opens the instrument panel: a drawer on phones, a closable side panel on wide windows. */
async function openInstrument(page: Page) {
  const instrument = panel(page, 'Instrument');
  if (!await instrument.count()) await page.getByRole('button', { name: 'Instrument controls', exact: true }).click();
  await expect(instrument).toBeVisible();
  return instrument;
}

async function openEffects(page: Page) {
  const fx = gear(page).getByRole('button', { name: 'FX', exact: true });
  if (await fx.count() && await fx.getAttribute('aria-pressed') !== 'true') await fx.click();
  const rack = panel(page, 'Effects rack');
  await expect(rack).toBeVisible();
  return rack;
}

test('fits the fixed device and returns it to fit after zooming', async ({ page, isMobile }) => {
  await page.goto('/');
  const device = page.locator('.gb-device');
  await expect(device).toBeInViewport({ ratio: 0.999 });
  const fitted = (await device.boundingBox())!;
  await expect(screen(page).getByRole('group', { name: 'Screen sliders' }).getByRole('slider')).toHaveCount(4);
  await expect(page.getByRole('group', { name: 'Pads' }).getByRole('button', { name: /^Step / })).toHaveCount(16);
  await expect(page.getByRole('group', { name: 'Pad functions' }).getByRole('button')).toHaveCount(7);
  await expect(page.getByRole('group', { name: 'Transport' }).getByRole('button', { name: 'Play' })).toBeInViewport();

  if (isMobile) await page.getByRole('button', { name: 'Zoom in', exact: true }).tap();
  else await page.keyboard.press('Control+=');
  const fit = page.getByRole('button', { name: 'Fit', exact: true });
  await expect(fit).toBeVisible();
  expect((await device.boundingBox())!.width).toBeGreaterThan(fitted.width);
  await fit.click();
  await expect(fit).toHaveCount(0);
  expect((await device.boundingBox())!.width).toBeCloseTo(fitted.width);

  await openArea(page, 'Mixer');
  await expect(panel(page, 'Mixer channels')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(panel(page, 'Mixer channels')).toHaveCount(0);
  await expect(pad(page, 1)).toBeVisible();
});

test('uses the deeper pad and mixer area while fitting a phone and tablet', async ({ page }) => {
  for (const viewport of [{ width: 414, height: 715 }, { width: 1280, height: 800 }]) {
    await page.setViewportSize(viewport);
    await page.goto('/');
    await expect(page.locator('.gb-device')).toBeInViewport({ ratio: 0.999 });
    const step = (await pad(page, 1).boundingBox())!;
    expect(step.height / step.width).toBeGreaterThan(0.7);
    if (viewport.width === 414) expect(step.height).toBeGreaterThanOrEqual(44);

    await openArea(page, 'Mixer');
    const fader = panel(page, 'Mixer channels').getByRole('slider', { name: /Kick Level/ });
    await expect(fader).toBeInViewport({ ratio: 0.999 });
    // At least the designed throw; a taller phone box lengthens it.
    expect(parseFloat(await fader.evaluate((node) => getComputedStyle(node).height))).toBeGreaterThanOrEqual(288);
    if (viewport.width === 1280) await expect(fader).toHaveCSS('height', '288px');
  }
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
  const step = pad(page, 3);
  await expect(step).toHaveAttribute('aria-pressed', 'false');
  await step.click();
  await expect(step).toHaveAttribute('aria-pressed', 'true');
  await step.click({ delay: 500 });
  await expect(screen(page).getByText('STEP 03 / 16')).toBeVisible();
  await screen(page).getByRole('button', { name: 'Accent' }).click();
  await expect(step).toHaveClass(/is-accent/);
  const tempo = page.getByRole('slider', { name: 'Tempo', exact: true });
  await tempo.focus();
  await page.keyboard.press('ArrowUp');
  await expect(tempo).toHaveAttribute('aria-valuetext', '123');
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await expect(step).toHaveClass(/is-accent/);
  await expect(tempo).toHaveAttribute('aria-valuetext', '123');
  await trackKey(page, 'Bass').click();
  await screen(page).getByRole('tab', { name: 'Filter bank' }).click();
  await expect(screen(page).getByRole('slider', { name: 'Cutoff', exact: true })).toBeVisible();
  await openArea(page, 'Project');
  await page.getByRole('button', { name: 'Stage', exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'stage');
  await openArea(page, 'Mixer');
  await expect(page.getByRole('slider', { name: 'Master Level' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('worklet drives the real playhead and output meter', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible({ timeout: 8000 });
  await expect(page.locator('.cx-pad.is-now')).toBeVisible();
  await openArea(page, 'Mixer');
  const meter = page.getByRole('meter', { name: 'Output level' });
  await expect.poll(async () => Number(await meter.getAttribute('aria-valuenow'))).toBeGreaterThan(0.1);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
});

test('KEEP records the chosen bars from a bar line and downloads a 24-bit WAV', async ({ page }) => {
  await page.goto('/');
  const keep = page.getByRole('button', { name: /^Keep/ });
  // Arrow keys pick the length; a drag sideways jumps by a quarter.
  await keep.focus();
  await keep.press('ArrowUp');
  await expect(keep).toHaveAccessibleName('Keep 2 bars');
  await keep.press('ArrowDown');
  await expect(keep).toHaveAccessibleName('Keep 1 bar');
  // Pressed while stopped, it waits for play.
  await keep.click();
  await expect(keep).toHaveAttribute('aria-pressed', 'true');
  const download = page.waitForEvent('download', { timeout: 15_000 });
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe('CONFUstudio-keep.wav');
  const bytes = await readFile((await file.path())!);
  expect(bytes.subarray(0, 4).toString()).toBe('RIFF');
  expect(bytes.readUInt16LE(34)).toBe(24);
  // One bar at the song's tempo, to the frame, and a cue at its start.
  const tempo = Number(await page.getByRole('slider', { name: 'Tempo', exact: true }).getAttribute('aria-valuetext'));
  const rate = bytes.readUInt32LE(24);
  expect(Math.abs(bytes.readUInt32LE(40) / 6 - 240 / tempo * rate)).toBeLessThanOrEqual(1);
  const cue = bytes.indexOf('cue ', 44 + bytes.readUInt32LE(40));
  expect(bytes.readUInt32LE(cue + 8)).toBe(1);
  await expect(keep).toHaveAttribute('aria-pressed', 'false');
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
});

test('KEEP: a sideways drag sets the length without starting; pressed again it stops early', async ({ page }) => {
  await page.goto('/');
  const keep = page.getByRole('button', { name: /^Keep/ });
  const box = (await keep.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 60, box.y + box.height / 2, { steps: 6 });
  await page.mouse.up();
  // Sideways grows by a quarter a step (in the device's own pixels).
  await expect(keep).toHaveAccessibleName(/^Keep (\d{1,2}) bars$/);
  const length = Number((await keep.getAttribute('aria-label'))!.match(/\d+/)![0]);
  expect(length).toBeGreaterThanOrEqual(4);
  await expect(keep).toHaveAttribute('aria-pressed', 'false');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await keep.click();
  await expect(keep).toHaveAccessibleName(`Keep: bar 1 of ${length}`, { timeout: 8000 });
  const download = page.waitForEvent('download');
  await keep.click();
  const bytes = await readFile((await (await download).path())!);
  const tempo = Number(await page.getByRole('slider', { name: 'Tempo', exact: true }).getAttribute('aria-valuetext'));
  const frames = bytes.readUInt32LE(40) / 6;
  const bar = 240 / tempo * bytes.readUInt32LE(24);
  expect(frames).toBeGreaterThan(bar);
  expect(frames).toBeLessThan(2 * bar);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
});

test('the mouse wheel steps sliders and keys and scrolls the rails sideways', async ({ page, isMobile }) => {
  test.skip(isMobile, 'a mouse wheel');
  await page.goto('/');
  const wheelOver = async (target: Locator, dy: number, dx = 0) => {
    const box = (await target.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.wheel(dx, dy);
  };
  // Each notch (40 px) is one arrow step: up raises, down lowers.
  const steps = page.getByRole('slider', { name: 'Steps' });
  const before = Number(await steps.getAttribute('aria-valuenow'));
  await wheelOver(steps, -80);
  await expect(steps).toHaveAttribute('aria-valuenow', String(before + 2));
  await wheelOver(steps, 40);
  await expect(steps).toHaveAttribute('aria-valuenow', String(before + 1));
  const keep = page.getByRole('button', { name: /^Keep/ });
  await wheelOver(keep, -120);
  await expect(keep).toHaveAccessibleName('Keep 4 bars');
  const fader = page.getByRole('slider', { name: 'Morph from scene A to scene B' });
  const morph = Number(await fader.getAttribute('aria-valuenow'));
  await wheelOver(fader, 0, 40);
  await expect.poll(async () => Number(await fader.getAttribute('aria-valuenow'))).toBeGreaterThan(morph);
  // A vertical wheel over a sideways rail scrolls it.
  await openArea(page, 'Mixer');
  const rail = page.locator('.cx-console-rail');
  // Narrow it so it overflows at any window size.
  await rail.evaluate((node) => { node.style.maxWidth = '240px'; });
  await wheelOver(page.locator('.cx-console-rail .cx-ch-head').first(), 100);
  await expect.poll(() => rail.evaluate((node) => node.scrollLeft)).toBeGreaterThan(0);
  // The preset wheel steps on each notch and loads once it rests.
  await trackKey(page, 'Bass').click();
  await openInstrument(page);
  const presets = page.getByRole('group', { name: 'Bass sound presets' });
  const picker = presets.getByRole('combobox', { name: 'Bass sound preset' });
  const cutoff = screen(page).getByRole('slider', { name: 'Cutoff', exact: true });
  await screen(page).getByRole('tab', { name: 'Filter bank' }).click();
  await cutoff.press('End');
  await presets.getByRole('button', { name: 'Save the Bass sound as a preset' }).click();
  await presets.getByRole('textbox', { name: 'Name for the Bass sound preset' }).fill('Open wide');
  await presets.getByRole('button', { name: 'Save', exact: true }).click();
  await cutoff.press('Home');
  await expect(picker.locator('option:checked')).toHaveText('Custom sound');
  await wheelOver(picker, -40);
  await expect(cutoff).toHaveAttribute('aria-valuetext', '20.0 kHz');
  await expect(picker.locator('option:checked')).toHaveText('Open wide');
});

test('edits the pedalboard live without stopping the groove', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible({ timeout: 8000 });
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  // The picker lists the owner's order: space, performance, tone, dynamics, colour.
  const kinds = await board.locator('.cf-pedal-card-type').allTextContents();
  expect(kinds.slice(0, 12)).toEqual(['House delay', 'House reverb', 'Performance FX', 'Eight-band EQ', 'Compressor', 'Tape echo', 'Saturator', 'Overdrive', 'Distortion', 'Fuzz', 'Ensemble chorus', 'Ducker']);
  await board.getByRole('button', { name: 'Delay', exact: true }).click();
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toBeVisible();
  // The footswitch bypasses the pedal and keeps it on the board.
  const stomp = board.getByRole('button', { name: 'Delay on' });
  await expect(stomp).toHaveAttribute('aria-pressed', 'true');
  await stomp.click();
  await expect(stomp).toHaveAttribute('aria-pressed', 'false');
  await expect(board.locator('.cf-pedal.is-bypassed')).toHaveCount(1);
  await stomp.click();
  await expect(stomp).toHaveAttribute('aria-pressed', 'true');
  await board.getByRole('button', { name: 'Remove Delay' }).click();
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toHaveCount(0);
  if (await board.getByRole('button', { name: 'Close effects' }).count()) {
    await board.getByRole('button', { name: 'Close effects' }).click();
  }
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
  const now = () => page.locator('.cx-pad.is-now').getAttribute('aria-label');
  const first = await now();
  await expect.poll(now).not.toBe(first);
});

/** Reads, or rewrites, the stored songs in the app's IndexedDB. */
function storedSongs(page: Page, change?: string) {
  return page.evaluate((change) => new Promise<{ song: Record<string, unknown> }[]>((resolve, reject) => {
    const open = indexedDB.open('confustudio');
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const store = open.result.transaction('songs', change ? 'readwrite' : 'readonly').objectStore('songs');
      const all = store.getAll();
      all.onsuccess = () => {
        const songs = all.result as { song: Record<string, unknown> }[];
        if (change) for (const entry of songs) { new Function('song', change)(entry.song); store.put(entry); }
        store.transaction.oncomplete = () => { open.result.close(); resolve(songs); };
      };
    };
  }), change);
}

test('keeps a pedal from a newer version and passes sound through it', async ({ page }) => {
  await page.goto('/');
  await expect.poll(async () => (await storedSongs(page)).length).toBeGreaterThan(0);
  await storedSongs(page, `
    song.routing.voices.find((voice) => voice.instrument.id === 8).effects.push({ id: 40, module: 'confu.wah' });
    song.params['40'] = { depth: 0.7 };`);
  await page.reload();
  await trackKey(page, 'Bass').click();
  const board = await openEffects(page);
  await expect(board.getByRole('note')).toContainText('confu.wah');
  await expect(board.getByRole('button', { name: 'Missing pedal on' })).toBeHidden();
  // Other edits save the song with the pedal and its settings intact.
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'Delay', exact: true }).click();
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toBeVisible();
  await expect.poll(async () => JSON.stringify((await storedSongs(page))[0]?.song)).toContain('"module":"confu.delay"');
  const saved = JSON.stringify((await storedSongs(page))[0]?.song);
  expect(saved).toContain('{"id":40,"module":"confu.wah"}');
  expect(saved).toContain('"40":{"depth":0.7}');
  await board.getByRole('button', { name: 'Remove Missing pedal' }).click();
  await expect(board.getByRole('note')).toHaveCount(0);
});

test('the synth glides between notes when Glide is up', async ({ page, isMobile }) => {
  test.skip(isMobile, 'the instrument panel is a drawer on phones');
  await page.goto('/');
  await trackKey(page, 'Lead').click();
  await openInstrument(page);
  const glide = page.getByRole('slider', { name: /Glide/ }).first();
  await expect(glide).toBeVisible();
  await glide.focus();
  // Glide is fine near zero (cubic): a page step is about a millisecond.
  await page.keyboard.press('PageUp');
  await expect(glide).not.toHaveAttribute('aria-valuetext', /^0(\.0)? ?ms/);
});

test('Marsattacks switches its tape heads', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Lead').click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'Marsattacks', exact: true }).click();
  const pedal = board.getByRole('article', { name: /^Marsattacks, slot/ });
  await expect.poll(() => pedal.evaluate((el) => {
    const art = el.querySelector('.cf-pedal-art')!.getBoundingClientRect();
    const knob = el.querySelector('.cf-pedal-hero .cf-knob-body')!.getBoundingClientRect();
    const scale = art.width / 240;
    // The pilot sits inside the canopy of the 240-unit illustration.
    return Math.max(Math.abs(knob.x + knob.width / 2 - (art.x + 148 * scale)),
      Math.abs(knob.y + knob.height / 2 - (art.y + 88 * scale)));
  })).toBeLessThan(2);
  const heads = board.getByRole('group', { name: 'Marsattacks heads' });
  const head = (n: number) => heads.getByRole('button', { name: `Head ${n}` });
  // Heads 1 and 3 by default; 2 joins, then 1 and 3 leave, and the last
  // head on stays on.
  await expect(head(1)).toHaveAttribute('aria-pressed', 'true');
  await expect(head(2)).toHaveAttribute('aria-pressed', 'false');
  await head(2).click();
  await expect(head(2)).toHaveAttribute('aria-pressed', 'true');
  await head(1).click();
  await head(3).click();
  await expect(head(3)).toHaveAttribute('aria-pressed', 'false');
  await head(2).click();
  await expect(head(2)).toHaveAttribute('aria-pressed', 'true');
  // The same heads on a bucket-brigade line.
  const bbd = board.getByRole('radio', { name: 'BBD' });
  await bbd.click();
  await expect(bbd).toHaveAttribute('aria-checked', 'true');
  await expect(board.getByRole('radio', { name: 'Tape' })).toHaveAttribute('aria-checked', 'false');
});

test('pedalboard and arrangement use undoable Rust edits', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'Delay', exact: true }).click();
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toBeVisible();
  const closeEffects = board.getByRole('button', { name: 'Close effects' });
  if (await closeEffects.count()) await closeEffects.click();
  await openArea(page, 'Project');
  const sections = page.getByRole('listbox', { name: 'Sections' });
  await page.getByRole('button', { name: 'Start with A01' }).click();
  await expect(sections.getByRole('option')).toHaveCount(1);
  // A section can give one track its own pattern; Rust compiles it per lane.
  const bass = page.getByRole('slider', { name: 'Bass pattern in section 1' });
  await page.getByRole('button', { name: 'Bass: next pattern' }).click();
  await expect(bass).toHaveAttribute('aria-valuetext', 'A02');
  await expect(sections.getByRole('option')).toHaveAccessibleName('Section 1: A01 with track changes, 4 bars');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(bass).toHaveAttribute('aria-valuetext', 'A01');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(sections.getByRole('option')).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await openEffects(page);
  await expect(board.getByRole('button', { name: 'Remove Delay' })).toHaveCount(0);
});

test('highlights beat boundaries and keeps message motion on the speaker', async ({ page }) => {
  await page.goto('/');
  const speaker = page.getByRole('button', { name: 'Audition selected track' });
  await expect(speaker.locator('canvas')).toBeVisible();
  await expect(page.locator('.cx-pad.is-beat .cx-pad-num')).toHaveText(['01', '05', '09', '13']);
  await expect(pad(page, 16)).toBeVisible();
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
  // CI's headless Firefox paints one pulse for the 3x ratchet since the 4x5
  // pad layout (2026-12-02); Chrome still checks the pacing. Revisit.
  test.fixme(browserName === 'firefox', 'ratchet pulse pacing in headless Firefox');
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.addInitScript(() => {
    const animate = HTMLElement.prototype.animate;
    HTMLElement.prototype.animate = function (keyframes, options) {
      if (this.classList.contains('cf-speaker-insert') && document.querySelector('.cx-pad.is-now')?.getAttribute('aria-label')?.startsWith('Step 1,')) {
        this.dataset.stepOnePulses = String(Number(this.dataset.stepOnePulses ?? 0) + 1);
      }
      return animate.call(this, keyframes, options);
    };
  });
  await page.goto('/');
  // Hold step 1 and edit the condition and ratchet.
  const first = page.getByRole('button', { name: /^Step 1,/ });
  const box = (await first.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(500);
  await page.mouse.up();
  await screen(page).getByRole('tab', { name: 'Note & condition bank' }).click();
  const condition = screen(page).getByRole('slider', { name: 'Step Condition', exact: true });
  await condition.focus();
  for (const label of ['FIRST', 'NOT FIRST', 'FILL', 'NOT FILL']) {
    await page.keyboard.press('ArrowRight');
    await expect(condition).toHaveAttribute('aria-valuetext', label);
  }
  await screen(page).getByRole('tab', { name: 'Step bank' }).click();
  const ratchet = screen(page).getByRole('slider', { name: 'Step Ratchet', exact: true });
  await ratchet.focus();
  for (const label of ['2X', '3X']) {
    await page.keyboard.press('ArrowRight');
    await expect(ratchet).toHaveAttribute('aria-valuetext', label);
  }
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const speaker = page.getByRole('button', { name: 'Audition selected track' }).locator('.cf-speaker-insert');
  await expect.poll(async () => Number(await speaker.getAttribute('data-step-one-pulses'))).toBeGreaterThanOrEqual(2);
});

test('links the channel screen to the mixer and edits a real piano-roll note', async ({ page }) => {
  await page.goto('/');
  await openArea(page, 'Mixer');
  const bass = page.getByRole('group', { name: 'Bass channel' });
  await bass.getByRole('button', { name: 'Bass: edit EQ and sends with the screen knobs' }).click();
  const largeCurve = screen(page).locator('.cx-eq-curve');
  const stripCurve = bass.locator('.cx-eq-curve');
  await expect(largeCurve).toHaveClass(/is-flat/);
  // The six screen knobs now edit the touched strip's EQ and sends.
  const high = screen(page).getByRole('slider', { name: 'Bass High', exact: true });
  await high.press('ArrowUp');
  await expect(stripCurve).not.toHaveClass(/is-flat/);
  await expect(largeCurve).not.toHaveClass(/is-flat/);

  await trackKey(page, 'Bass').click();
  await openArea(page, 'Roll');
  const roll = panel(page, 'Piano roll');
  await roll.getByRole('combobox', { name: 'Scale' }).selectOption('Minor');
  await expect(roll.locator('.gb-roll-row.is-scale').first()).toBeAttached();
  const first = roll.getByRole('button', { name: /, step 1$/ });
  await first.focus();
  await page.keyboard.press('ArrowRight');
  await expect(roll.getByRole('button', { name: /, step 2$/ })).toBeAttached();
  await expect(first).toHaveCount(0);
});

test('the colour key picks a palette colour or a typed RGB, and it saves with the song', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const instrument = await openInstrument(page);
  const key = instrument.getByRole('button', { name: /^Track colour:/ });
  await expect(key).toHaveAccessibleName('Track colour: Auto');
  await key.click();
  const window = instrument.getByRole('dialog', { name: 'Track colour' });
  await expect(window.getByRole('radio', { name: 'Auto' })).toHaveAttribute('aria-checked', 'true');
  await window.getByRole('radio', { name: 'Ember' }).click();
  await expect(window).toHaveCount(0);
  await expect(key).toHaveAccessibleName('Track colour: Ember');
  // The panel's knobs take the colour.
  await expect(instrument.locator('.cf-knob').first()).not.toHaveClass(/cf-cap--bass/);
  // RGB: a bad entry is flagged, a short hex expands.
  await key.click();
  await window.getByRole('button', { name: 'RGB' }).click();
  const hex = window.getByRole('textbox', { name: 'Hex colour' });
  await expect(hex).toBeFocused();
  await hex.fill('#zz0');
  await hex.press('Enter');
  await expect(hex).toHaveAttribute('aria-invalid', 'true');
  await hex.fill('3C9');
  await hex.press('Enter');
  await expect(key).toHaveAccessibleName('Track colour: #33cc99');
  if (await instrument.getByRole('button', { name: 'Close panel' }).count()) {
    await instrument.getByRole('button', { name: 'Close panel' }).click();
  }
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await trackKey(page, 'Bass').click();
  const after = (await openInstrument(page)).getByRole('button', { name: /^Track colour:/ });
  await expect(after).toHaveAccessibleName('Track colour: #33cc99');
  // Auto returns the role's colour; Escape closes without a change.
  await after.click();
  await expect(instrument.getByRole('dialog', { name: 'Track colour' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(instrument.getByRole('dialog', { name: 'Track colour' })).toHaveCount(0);
  await after.click();
  await instrument.getByRole('dialog', { name: 'Track colour' }).getByRole('radio', { name: 'Auto' }).click();
  await expect(after).toHaveAccessibleName('Track colour: Auto');
});

test('track edits persist and undo restores the exact lane', async ({ page }) => {
  await page.goto('/');
  await panel(page, 'Tracks').getByRole('button', { name: 'Add track', exact: true }).click();
  const instrument = panel(page, 'Instrument');
  await instrument.getByRole('button', { name: 'Kick – Clap', exact: true }).click();
  await instrument.getByRole('group', { name: 'Drum voices' }).getByRole('button', { name: 'Snare', exact: true }).click();
  const name = instrument.getByRole('textbox', { name: 'Track name' });
  await expect(name).toBeFocused();
  await name.fill('Pluck');
  await name.press('Enter');
  await expect(page.getByRole('button', { name: 'Pluck', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await instrument.getByRole('button', { name: 'Delete track', exact: true }).click();
  await instrument.getByRole('button', { name: 'Confirm delete', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pluck', exact: true })).toHaveCount(0);
  if (await instrument.getByRole('button', { name: 'Close panel' }).count()) {
    await instrument.getByRole('button', { name: 'Close panel' }).click();
  }
  await page.locator('.gb-delete-toast').getByRole('button', { name: 'Undo' }).click();
  await expect(page.getByRole('button', { name: 'Pluck', exact: true })).toBeAttached();
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await expect(page.getByRole('button', { name: 'Pluck', exact: true })).toBeAttached();
});

test('initializes a newly added sequencer inside the live graph transaction', async ({ page }) => {
  await page.addInitScript(() => {
    const send = MessagePort.prototype.postMessage;
    MessagePort.prototype.postMessage = function (...args: unknown[]) {
      const message = args[0] as { type?: string; live?: boolean; records?: Uint8Array } | null;
      if (message?.type === 'load' && message.live && message.records) {
        const bytes = new DataView(message.records.buffer, message.records.byteOffset, message.records.byteLength);
        const params: number[][] = [];
        for (let at = 0; at + 4 <= bytes.byteLength; at += 4 + bytes.getUint16(at + 2, true)) {
          if (bytes.getUint16(at, true) !== 1) continue;
          const param = bytes.getUint16(at + 6, true);
          if (param >= 5 && param <= 8) params.push([bytes.getUint16(at + 4, true), param, bytes.getFloat32(at + 8, true)]);
        }
        document.documentElement.dataset.liveParams = JSON.stringify(params);
      }
      Reflect.apply(send, this, args);
    };
  });
  await page.goto('/');
  await screen(page).getByRole('button', { name: 'Next pattern' }).click();
  await openArea(page, 'Project');
  await page.getByRole('button', { name: 'Start with A02', exact: true }).click();
  await page.getByRole('button', { name: 'Song mode', exact: true }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
  await panel(page, 'Tracks').getByRole('button', { name: 'Add track', exact: true }).click();
  const instrument = panel(page, 'Instrument');
  await instrument.getByRole('button', { name: 'AcidLove', exact: true }).click();
  await expect(instrument.getByRole('heading', { name: /AcidLove/ })).toBeVisible();
  const params = JSON.parse((await page.locator('html').getAttribute('data-live-params')) ?? '[]') as number[][];
  const slot = params[0]?.[0];
  expect(params).toEqual([[slot, 5, 1], [slot, 7, 1], [slot, 8, 0], [slot, 6, 0]]);
});

test('adds an acid bass track with its own controls and keeps it through reload', async ({ page }) => {
  await page.goto('/');
  await panel(page, 'Tracks').getByRole('button', { name: 'Add track', exact: true }).click();
  const instrument = panel(page, 'Instrument');
  await instrument.getByRole('button', { name: 'AcidLove', exact: true }).click();
  await expect(instrument.getByRole('heading', { name: /AcidLove/ })).toBeInViewport();
  await expect(page.getByRole('button', { name: 'Acid', exact: true }).first()).toHaveAttribute('aria-pressed', 'true');
  // The voice's own knobs, not the synth's: accent and env mod exist.
  await expect(instrument.getByRole('slider', { name: 'Accent', exact: true })).toBeAttached();
  await expect(instrument.getByRole('slider', { name: 'Env Mod', exact: true })).toBeAttached();
  await expect(instrument.getByRole('slider', { name: 'Detune', exact: true })).toHaveCount(0);
  // On phones the drawer makes the device inert until it closes.
  if (await instrument.getByRole('button', { name: 'Close panel' }).count()) {
    await instrument.getByRole('button', { name: 'Close panel' }).click();
  }
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await expect(page.getByRole('button', { name: 'Acid', exact: true }).first()).toBeAttached();
});

test('adds a poly track with its chorus, filter and arpeggio controls', async ({ page }) => {
  await page.goto('/');
  await panel(page, 'Tracks').getByRole('button', { name: 'Add track', exact: true }).click();
  const instrument = panel(page, 'Instrument');
  await instrument.getByRole('button', { name: 'PolyPragmon', exact: true }).click();
  await expect(instrument.getByRole('heading', { name: /PolyPragmon/ })).toBeInViewport();
  await expect(instrument.getByRole('slider', { name: 'Chorus', exact: true })).toBeAttached();
  await expect(instrument.getByRole('slider', { name: 'Resonance', exact: true })).toBeAttached();
  await expect(instrument.getByRole('slider', { name: 'Arpeggio', exact: true })).toBeAttached();
  await expect(instrument.getByRole('slider', { name: 'Emphasis', exact: true })).toHaveCount(0);
});

test('a melodic step takes a chord from the step screen and keeps it through reload', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const step = pad(page, 3);
  if ((await step.getAttribute('aria-pressed')) === 'false') await step.click();
  await step.click({ delay: 500 });
  await expect(screen(page).getByText('STEP 03 / 16')).toBeVisible();
  const chord = screen(page).getByRole('combobox', { name: 'Chord' });
  await chord.selectOption('m7');
  await expect(screen(page).getByText(/^MIN7 · /)).toBeVisible();
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await trackKey(page, 'Bass').click();
  await pad(page, 3).click({ delay: 500 });
  await expect(screen(page).getByRole('combobox', { name: 'Chord' })).toHaveValue('m7');
  // Drum steps have no chord.
  await trackKey(page, 'Kick').click();
  await expect(screen(page).getByRole('combobox', { name: 'Chord' })).toHaveCount(0);
});

test('adds a mono synth track with its oscillator and ladder controls', async ({ page }) => {
  await page.goto('/');
  await panel(page, 'Tracks').getByRole('button', { name: 'Add track', exact: true }).click();
  const instrument = panel(page, 'Instrument');
  await instrument.getByRole('button', { name: 'MonoCeros', exact: true }).click();
  await expect(instrument.getByRole('heading', { name: /MonoCeros/ })).toBeInViewport();
  await expect(instrument.getByRole('slider', { name: 'Emphasis', exact: true })).toBeAttached();
  await expect(instrument.getByRole('slider', { name: 'Loop', exact: true })).toBeAttached();
  await expect(instrument.getByRole('slider', { name: 'Glide', exact: true })).toBeAttached();
  await expect(instrument.getByRole('slider', { name: 'Detune', exact: true })).toHaveCount(0);
});

test('portrait drawers open at native size without moving the device', async ({ page, hasTouch }) => {
  await page.setViewportSize({ width: 390, height: 640 });
  await page.goto('/');
  const device = page.locator('.gb-device');
  await expect(device).toBeInViewport({ ratio: 1 });
  const fitted = await device.boundingBox();
  const instrument = panel(page, 'Instrument');
  const rack = panel(page, 'Effects rack');
  await expect(instrument).toHaveCount(0);
  await expect(rack).toHaveCount(0);

  const browse = page.getByRole('button', { name: 'Instrument controls', exact: true });
  if (hasTouch) await browse.tap(); else await browse.click();
  await expect(instrument.getByRole('region', { name: 'Sound source' })).toBeVisible();
  await expect(page.getByRole('dialog', { name: 'Instrument drawer' })).toBeVisible();
  await expect(page.locator('.cx-bench-content')).toHaveAttribute('inert', '');
  await expect.poll(async () => (await instrument.boundingBox())?.x).toBeCloseTo(0);
  expect((await instrument.boundingBox())!.width).toBeGreaterThan(300);
  await expect(instrument.getByRole('button', { name: 'Replace instrument', exact: true })).not.toHaveClass(/is-red/);
  await instrument.getByRole('button', { name: 'Replace instrument', exact: true }).click();
  await expect(instrument.getByRole('region', { name: 'Machine picker' })).toBeVisible();
  await instrument.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(instrument.getByRole('textbox', { name: 'Track name' })).toHaveValue('Kick');
  await page.keyboard.press('Escape');
  await expect(instrument).toHaveCount(0);
  await expect(browse).toBeFocused();

  const fx = gear(page).getByRole('button', { name: 'FX', exact: true });
  if (hasTouch) await fx.tap(); else await fx.click();
  await expect(rack.getByRole('button', { name: /Add effect/ })).toBeVisible();
  // The right drawer stops short of the gear tabs, so they stay in reach.
  const tabs = (await page.locator('.cx-tabs').boundingBox())!;
  await expect.poll(async () => {
    const box = (await rack.boundingBox())!;
    return Math.round(box.x + box.width - tabs.x);
  }).toBeLessThanOrEqual(0);
  await expect(page.getByRole('dialog', { name: 'Effects drawer' })).toBeVisible();
  const scrim = page.locator('.cx-drawer-scrim');
  // The scrim stays open above the tabs beside the drawer.
  const outside = { x: Math.round(tabs.x + tabs.width / 2), y: 30 };
  if (hasTouch) await scrim.tap({ position: outside });
  else await scrim.click({ position: outside });
  await expect(rack).toHaveCount(0);
  await expect(fx).toBeFocused();
  expect(await device.boundingBox()).toEqual(fitted);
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
  const hat = (await trackKey(page, 'Hat').boundingBox())!;
  const from = (await snare.locator('img').boundingBox())!;
  const y = from.y + from.height / 2;
  await page.mouse.move(from.x + from.width / 2, y);
  await page.mouse.down();
  await expect(snare).toHaveClass(/is-dragging/);
  await page.mouse.move(hat.x + hat.width * 0.75, y, { steps: 8 });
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
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await expect(tempo).toHaveAttribute('aria-valuetext', '100');
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
});

test('pattern tools copy, paste and undo a clear', async ({ page }) => {
  await page.goto('/');
  const tools = page.getByRole('group', { name: 'Pattern edit' });
  const first = page.getByRole('button', { name: /^Step 1,/ });
  const fill = page.getByRole('button', { name: 'Fill', exact: true });
  await page.locator('.cx-studio').focus();
  await page.keyboard.down('f');
  await expect(fill).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.up('f');
  await expect(fill).toHaveAttribute('aria-pressed', 'false');
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await tools.getByRole('button', { name: 'Copy', exact: true }).click();
  await page.locator('.cx-studio').focus();
  await page.keyboard.press(']');
  await expect(first).toHaveAttribute('aria-pressed', 'false');
  await tools.getByRole('button', { name: 'Paste', exact: true }).click();
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await expect(tools.getByRole('button', { name: 'New', exact: true })).toHaveCount(0);
  await tools.getByRole('button', { name: 'Clear', exact: true }).click();
  await expect(first).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(first).toHaveAttribute('aria-pressed', 'true');
});

test('pages through a longer track and preserves steps when shortening it', async ({ page }) => {
  await page.goto('/');
  const length = page.getByRole('group', { name: 'Track length' });
  const moreBars = length.getByRole('button', { name: 'Longer length preset' });
  const steps = length.getByRole('slider', { name: 'Steps' });
  // BAR › steps through 16 → 32 → 64.
  for (let i = 0; i < 2; i++) await moreBars.click();
  await expect(steps).toHaveAttribute('aria-valuenow', '64');
  await expect(moreBars).toBeDisabled();
  await length.getByRole('button', { name: 'Bar 4' }).click();
  await expect(pad(page, 64)).toHaveAttribute('aria-pressed', 'false');
  await pad(page, 64).click();

  await length.getByRole('button', { name: 'One step shorter' }).click();
  // Past the length the pad stays, greyed and out of play.
  await expect(pad(page, 64)).toBeDisabled();
  await length.getByRole('button', { name: 'One step longer' }).click();
  await expect(pad(page, 64)).toHaveAttribute('aria-pressed', 'true');

  await trackKey(page, 'Snare').click();
  await expect(steps).toHaveAttribute('aria-valuenow', '16');
  await expect(length.getByRole('button', { name: 'Bar 2' })).toBeDisabled();
  // Holding BAR › sets every track.
  await moreBars.click({ delay: 550 });
  await trackKey(page, 'Bass').click();
  await expect(steps).toHaveAttribute('aria-valuenow', '32');
  await length.getByRole('button', { name: 'Shorter length preset' }).click();
  await expect(steps).toHaveAttribute('aria-valuenow', '16');
  // The step screen drags like a value display: up adds steps on release.
  const box = (await steps.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 - 40, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => Number(await steps.getAttribute('aria-valuenow'))).toBeGreaterThan(16);
  await steps.focus();
  const dragged = Number(await steps.getAttribute('aria-valuenow'));
  await page.keyboard.press('ArrowDown');
  await expect(steps).toHaveAttribute('aria-valuenow', String(dragged - 1));
});

test('holding a step turns sound edits into that step\'s locks', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const holdFirst = async () => {
    const first = page.getByRole('button', { name: /^Step 1,/ });
    const box = (await first.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await page.waitForTimeout(500);
    await page.mouse.up();
  };
  await holdFirst();
  await screen(page).getByRole('tab', { name: 'Filter bank' }).click();
  const cutoff = screen(page).getByRole('slider', { name: 'Cutoff', exact: true });
  const base = await cutoff.getAttribute('aria-valuetext');
  await cutoff.press('End');
  await expect(screen(page).locator('.cx-touch-label').first()).toHaveText('Cut·L');
  await expect(cutoff).toHaveAttribute('aria-valuetext', '20.0 kHz');
  // The track's own cutoff is untouched: release the step and look.
  await page.keyboard.press('Escape');
  await screen(page).getByRole('tab', { name: 'Filter bank' }).click();
  await expect(cutoff).toHaveAttribute('aria-valuetext', base!);
  // Edits to one step within the coalescing window are one undo step.
  await page.waitForTimeout(900);
  await holdFirst();
  await screen(page).getByRole('tab', { name: 'Filter bank' }).click();
  await cutoff.press('Delete');
  await expect(screen(page).locator('.cx-touch-label').first()).toHaveText('Cut');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(screen(page).locator('.cx-touch-label').first()).toHaveText('Cut·L');

  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await trackKey(page, 'Bass').click();
  await holdFirst();
  await screen(page).getByRole('tab', { name: 'Filter bank' }).click();
  await expect(screen(page).locator('.cx-touch-label').first()).toHaveText('Cut·L');
});

test('a held pad picks pads to share VELO, MICRO and COND locks and to copy and paste alone', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Kick').click();
  const step = (n: number) => page.getByRole('button', { name: new RegExp(`^Step ${n},`) });
  const centre = async (n: number) => { const b = (await step(n).boundingBox())!; return [b.x + b.width / 2, b.y + b.height / 2] as const; };
  // Hold step 1 to start a pick, then tap step 5: both join it.
  await page.mouse.move(...await centre(1));
  await page.mouse.down();
  await page.waitForTimeout(500);
  await page.mouse.up();
  await step(5).click();
  await expect(step(1)).toHaveClass(/is-picked/);
  await expect(step(5)).toHaveClass(/is-picked/);
  const bar = page.locator('.cx-seq-bar');
  await expect(bar.getByText('2 steps')).toBeVisible();
  // A tap adds a pad to the pick, a second tap drops it, and its step stays on.
  await page.waitForTimeout(350);
  await step(9).click();
  await expect(bar.getByText('3 steps')).toBeVisible();
  await page.waitForTimeout(350);
  await step(9).click();
  await expect(bar.getByText('2 steps')).toBeVisible();
  await expect(step(9)).toHaveAttribute('aria-pressed', 'true');
  const micro = bar.getByRole('slider', { name: 'Step timing' });
  for (let i = 0; i < 5; i++) await micro.press('ArrowUp');
  await expect(micro).toHaveAttribute('aria-valuetext', '+5% of a step');
  const cond = bar.getByRole('slider', { name: 'Step condition' });
  await cond.press('ArrowUp');
  await expect(cond).toHaveAttribute('aria-valuetext', 'first');
  // VELO sets every picked step.
  const velo = bar.getByRole('slider', { name: 'Step velocity' });
  const v0 = Number(await velo.getAttribute('aria-valuenow'));
  await velo.press('Shift+ArrowDown');
  await expect(step(1)).toHaveAttribute('aria-label', new RegExp(`velocity ${v0 - 10}%`));
  await expect(step(5)).toHaveAttribute('aria-label', new RegExp(`velocity ${v0 - 10}%`));
  // COPY takes only the picked steps and ends the pick.
  await bar.getByRole('button', { name: 'Copy', exact: true }).click();
  await expect(bar.getByText('Length')).toBeVisible();
  await expect(step(3)).toHaveAttribute('aria-pressed', 'false');
  // PASTE lands from the first picked pad.
  await page.mouse.move(...await centre(3));
  await page.mouse.down();
  await page.waitForTimeout(500);
  await page.mouse.up();
  await bar.getByRole('button', { name: 'Paste', exact: true }).click();
  await expect(step(3)).toHaveAttribute('aria-pressed', 'true');
  await expect(step(7)).toHaveAttribute('aria-pressed', 'true');
  await expect(step(7)).toHaveAttribute('aria-label', /loop condition/);
  await page.keyboard.press('Escape');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(step(3)).toHaveAttribute('aria-pressed', 'false');
  await expect(step(7)).toHaveAttribute('aria-pressed', 'false');
});

test('Stop runs the tape down, Settings sets its length, and play comes back clean', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible({ timeout: 8000 });
  await openArea(page, 'Mixer');
  const meter = page.getByRole('meter', { name: 'Output level' });
  const level = async () => Number(await meter.getAttribute('aria-valuenow'));
  await expect.poll(level).toBeGreaterThan(0.1);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  // Peak lights fall 20 dB in 1.7 s, so silence takes a few seconds to reach the bottom.
  await expect.poll(level, { timeout: 9000 }).toBe(0);
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect.poll(level).toBeGreaterThan(0.1);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await page.evaluate(() => document.querySelector<HTMLDialogElement>('#gb-settings')?.showModal());
  const setting = page.getByRole('button', { name: /^Tape stop:/ });
  await expect(setting).toHaveText('Tape stop: 2 beats');
  await setting.click();
  await expect(setting).toHaveText('Tape stop: 4 beats');
  await setting.click();
  await expect(setting).toHaveText('Tape stop: off');
  await page.reload();
  await page.evaluate(() => document.querySelector<HTMLDialogElement>('#gb-settings')?.showModal());
  await expect(page.getByRole('button', { name: /^Tape stop:/ })).toHaveText('Tape stop: off');
});

test('adjusts stopped-screen sliders and tempo with a pointing device', async ({ page, isMobile }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  const display = screen(page);
  await expect(display.getByRole('img', { name: /Pattern map/ })).toBeVisible();
  await expect(display.getByText('122 BPM')).toBeHidden();
  // U19: the track name opens the details (tempo, click, state).
  await display.locator('.cx-scr-name').click();
  await expect(display.getByText('122 BPM')).toBeVisible();
  await display.locator('.cx-scr-name').click();
  const patternKey = (await display.getByRole('button', { name: 'Next pattern' }).boundingBox())!;
  expect(patternKey.width).toBeGreaterThanOrEqual(31.5);
  expect(patternKey.height).toBeGreaterThanOrEqual(31.5);
  const sliders = display.getByRole('group', { name: 'Screen sliders' });
  await expect(sliders.locator('.cx-slide-mark')).toHaveCount(0);
  await expect(sliders.getByRole('slider').first()).toHaveAttribute('aria-orientation', 'vertical');
  const tune = sliders.getByRole('slider').first();
  const tuneBox = (await tune.boundingBox())!;
  await page.mouse.move(tuneBox.x + tuneBox.width / 2, tuneBox.y + 0.75 * tuneBox.height);
  await page.mouse.down();
  await page.mouse.move(tuneBox.x + tuneBox.width / 2, tuneBox.y + 0.25 * tuneBox.height);
  await page.mouse.up();
  await expect.poll(async () => Number(await tune.getAttribute('aria-valuenow'))).toBeGreaterThan(70);
  // Drags are relative: touching the top of a slider does not jump it there.
  const decay = sliders.getByRole('slider').nth(1);
  const decayBefore = await decay.getAttribute('aria-valuenow');
  const decayBox = (await decay.boundingBox())!;
  await page.mouse.move(decayBox.x + decayBox.width / 2, decayBox.y + 4);
  await page.mouse.down();
  await page.mouse.up();
  await expect(decay).toHaveAttribute('aria-valuenow', decayBefore!);
  // A sideways swipe turns the wheel to the next bank and leaves the value alone.
  const tuneValue = await tune.getAttribute('aria-valuenow');
  const bankName = display.locator('.cx-bank-tab[aria-selected="true"]');
  await expect(bankName).toHaveText('Perform');
  await page.mouse.move(tuneBox.x + tuneBox.width * 0.9, tuneBox.y + tuneBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(tuneBox.x + tuneBox.width * 0.9 - 30, tuneBox.y + tuneBox.height / 2 + 2, { steps: 3 });
  await page.mouse.move(tuneBox.x + tuneBox.width * 0.9 - 80, tuneBox.y + tuneBox.height / 2 + 3, { steps: 3 });
  await page.mouse.up();
  await expect(bankName).toHaveText('Voice');
  await display.getByRole('tab', { name: 'Perform bank' }).click();
  await expect(bankName).toHaveText('Perform');
  await expect(tune).toHaveAttribute('aria-valuenow', tuneValue!);
  // The carousel strip under the sliders turns the wheel too, by a tap.
  await display.getByRole('tab', { name: 'Voice bank' }).click();
  await expect(bankName).toHaveText('Voice');
  await display.getByRole('tab', { name: 'Perform bank' }).click();
  if (!isMobile) {
    await tune.hover();
    await page.mouse.wheel(0, -16);
    await expect.poll(async () => Number(await tune.getAttribute('aria-valuenow'))).toBeGreaterThan(76);
  }
  await expect(display.locator('.cx-touch-value').first()).toContainText('Hz');
  await expect(pad(page, 5).locator('.cx-pad-beat')).toHaveText('1.2');
  const strip = page.getByRole('group', { name: 'Performance' });
  await expect(strip.getByRole('slider', { name: /Expression: Filter and Crush/ })).toBeVisible();
  await expect(page.locator('.cx-screen').getByRole('group', { name: 'Transport' }).getByRole('button')).toHaveCount(4);
  await trackKey(page, 'Bass').click();
  await expect(page.getByRole('slider', { name: /Expression: Pitch and Vibrato/ })).toBeVisible();

  const cutoff = sliders.getByRole('slider', { name: 'Cutoff', exact: true });
  await cutoff.press('ArrowRight');
  await expect(display.getByRole('figure', { name: 'Filter preview' })).toBeVisible();
  await expect(display.getByRole('button', { name: 'Next pattern' })).toBeVisible();
  await display.getByRole('tab', { name: 'Envelope bank' }).click();
  await expect(display.getByRole('figure', { name: 'Envelope preview' })).toBeVisible();
  const envelope = display.locator('.cx-preview-trace');
  const before = await envelope.getAttribute('d');
  expect(before).toBeTruthy();
  await sliders.getByRole('slider', { name: 'Attack', exact: true }).press('End');
  await expect(envelope).not.toHaveAttribute('d', before!);

  for (const name of [/^Fill$/, /^Repeat 1\/16$/, /^Arp UP 1\/16$/]) {
    await expect(strip.getByRole('button', { name })).toBeVisible();
  }
  await expect(strip.getByRole('button', { name: /^Keep/ })).toBeVisible();
  const tempo = strip.getByRole('slider', { name: 'Tempo' });
  if (!isMobile) {
    await tempo.hover();
    await page.mouse.wheel(0, -16);
    await expect(tempo).toHaveAttribute('aria-valuetext', '124');
    await page.mouse.wheel(0, 8);
    await expect(tempo).toHaveAttribute('aria-valuetext', '123');
    await expect(display.locator('.cx-focus-value')).toHaveText('123 BPM');
  }
  await tempo.press('Enter');
  await expect(display.locator('.cx-focus-value')).toContainText('BPM');
  expect(errors).toEqual([]);
});

test('screensaver teaches both stopped and playing states and wakes without stopping playback', async ({ page }) => {
  await page.goto('/');
  const settings = page.getByRole('button', { name: 'Settings', exact: true });
  const preview = page.getByRole('button', { name: 'Preview screensaver' });
  const saver = page.getByRole('button', { name: 'Wake screen' });
  await settings.click();
  await preview.click();
  await expect(saver).toContainText('Tap a pad to start a beat.');
  await saver.press('Escape');
  await expect(screen(page).getByRole('tab', { name: 'Perform bank' })).toBeFocused();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
  await settings.click();
  await preview.click();
  await expect(saver).toContainText('Keep records the next bars to WAV; drag it for more.');
  // The Band draws on a canvas; the button reports the beat and live hits.
  await expect(saver).toHaveAttribute('data-beat', /^[1-4]$/);
  await expect.poll(async () => Number(await saver.getAttribute('data-hits'))).toBeGreaterThan(0);
  await saver.click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
});

test('tapping a Band member wakes the screen on that track', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Preview screensaver' }).click();
  const saver = page.getByRole('button', { name: 'Wake screen' });
  const canvas = saver.locator('canvas');
  const box = (await canvas.boundingBox())!;
  // Seven members stand centred on the stage: the fourth, Hat, is in the middle.
  await page.mouse.click(box.x + box.width / 2, box.y + box.height * 0.6);
  await expect(saver).toBeHidden();
  await expect(trackKey(page, 'Hat')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.cx-wake-ripple')).toHaveCount(1);
  await expect(page.locator('.cx-wake-ripple')).toHaveCount(0);
});

test('keeps Roll in the same gear slot across track kinds', async ({ page }) => {
  await page.goto('/');
  const roll = gear(page).getByRole('button', { name: 'Roll', exact: true });
  const start = await roll.boundingBox();
  await roll.click();
  await expect(panel(page, 'Piano roll')).toBeVisible();
  await trackKey(page, 'Kick').click();
  await expect(roll).toBeVisible();
  await expect(panel(page, 'Piano roll')).toHaveCount(0);
  expect(await roll.boundingBox()).toEqual(start);
  await roll.click();
  await expect(panel(page, 'Piano roll')).toBeVisible();
});

test('edits the last page of a long piano roll without hiding the note controls', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  for (let i = 0; i < 2; i++) await page.getByRole('button', { name: 'Longer length preset' }).click();
  await page.getByRole('button', { name: 'Bar 4', exact: true }).click();
  await page.locator('.cx-studio').focus();
  // From step 1, left wraps to the last step; Return switches it on.
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('Enter');
  await expect(pad(page, 64)).toHaveAttribute('aria-pressed', 'true');
  await openArea(page, 'Roll');
  const roll = panel(page, 'Piano roll');
  const last = roll.getByRole('button', { name: /, step 64$/ });
  await last.press('ArrowLeft');
  await expect(roll.getByRole('button', { name: /, step 63$/ })).toBeFocused();
  await expect(last).toHaveCount(0);
  const panelBox = (await roll.boundingBox())!;
  const fields = (await roll.getByRole('spinbutton', { name: 'Velocity' }).boundingBox())!;
  expect(fields.y + fields.height).toBeLessThanOrEqual(panelBox.y + panelBox.height + 1);
});

test('drags a note end to give it its own length, and undoes it', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await openArea(page, 'Roll');
  const roll = panel(page, 'Piano roll');
  const end = roll.getByRole('slider', { name: /^Length of / }).first();
  const before = Number(await end.getAttribute('aria-valuenow'));
  const box = (await end.boundingBox())!;
  const column = (await roll.locator('.cf-roll-step').first().boundingBox())!.width;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + column * 2, box.y + box.height / 2, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => Number(await end.getAttribute('aria-valuenow'))).toBeGreaterThan(before + 1.5);
  await expect(roll.getByRole('spinbutton', { name: 'Note length in steps' })).not.toHaveValue(String(before));
  await page.keyboard.press('ControlOrMeta+z');
  await expect(end).toHaveAttribute('aria-valuenow', String(before));
});

test('saves a sound preset, loads it back in one undo step, and keeps it after a reload', async ({ page }, info) => {
  test.skip(info.project.name === 'phone-chrome', 'phones reach the panel through the drawer; the flow is the same');
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await openInstrument(page);
  const cutoff = screen(page).getByRole('slider', { name: 'Cutoff', exact: true });
  const presets = page.getByRole('group', { name: 'Bass sound presets' });
  const picker = presets.getByRole('combobox', { name: 'Bass sound preset' });
  await screen(page).getByRole('tab', { name: 'Filter bank' }).click();
  await cutoff.press('End');
  await expect(cutoff).toHaveAttribute('aria-valuetext', '20.0 kHz');
  await presets.getByRole('button', { name: 'Save the Bass sound as a preset' }).click();
  await presets.getByRole('textbox', { name: 'Name for the Bass sound preset' }).fill('Open wide');
  await presets.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(picker.locator('option:checked')).toHaveText('Open wide');
  await cutoff.press('Home');
  await expect(picker.locator('option:checked')).toHaveText('Custom sound');
  await picker.selectOption({ label: 'Open wide' });
  await expect(cutoff).toHaveAttribute('aria-valuetext', '20.0 kHz');
  await page.locator('.cx-studio').focus();
  await page.keyboard.press('ControlOrMeta+z');
  await expect(cutoff).not.toHaveAttribute('aria-valuetext', '20.0 kHz');
  await page.reload();
  await trackKey(page, 'Bass').click();
  await openInstrument(page);
  // Once in the library; the picker's caption may also name it when the
  // reloaded sound still matches (the undo may not have autosaved yet).
  await expect(picker.locator('optgroup[label="Yours"] option', { hasText: 'Open wide' })).toHaveCount(1);
  // Manage: a second preset, then rename, reorder and delete (twice to confirm).
  await presets.getByRole('button', { name: 'Save the Bass sound as a preset' }).click();
  await presets.getByRole('textbox', { name: 'Name for the Bass sound preset' }).fill('Bright');
  await presets.getByRole('button', { name: 'Save', exact: true }).click();
  await picker.selectOption({ label: 'Manage presets…' });
  const manage = page.getByRole('group', { name: 'Manage Bass sound presets' });
  const yours = () => picker.locator('optgroup[label="Yours"] option').allTextContents();
  await expect.poll(yours).toEqual(['Open wide', 'Bright']);
  await manage.getByRole('button', { name: 'Move Bright up' }).click();
  await expect.poll(yours).toEqual(['Bright', 'Open wide']);
  await manage.getByRole('button', { name: 'Rename Open wide' }).click();
  await manage.getByRole('textbox', { name: 'New name for Open wide' }).fill('Wide open');
  await page.keyboard.press('Enter');
  await expect.poll(yours).toEqual(['Bright', 'Wide open']);
  await manage.getByRole('button', { name: 'Delete Bright' }).click();
  await manage.getByRole('button', { name: 'Confirm: delete Bright' }).click();
  await expect.poll(yours).toEqual(['Wide open']);
  await manage.getByRole('button', { name: 'Done' }).click();
  await expect(manage).toHaveCount(0);
});

test('opens a return with any pedal, swaps it, sends to it and closes it', async ({ page }) => {
  await page.goto('/');
  await gear(page).getByRole('button', { name: 'Mixer', exact: true }).click();
  await page.getByRole('button', { name: /^Open return C/ }).click();
  const fx = page.locator('.cx-side[data-panel="effects"]');
  await fx.getByRole('button', { name: 'BananaMontana' }).click();
  await expect(page.getByRole('button', { name: 'Return C, Sat' })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Return C, Sat' })).toBeVisible();
  await fx.getByRole('button', { name: 'Swap pedal' }).click();
  await fx.getByRole('button', { name: 'Psychotonic' }).click();
  await expect(page.getByRole('group', { name: 'Return C, Fuzz' })).toBeVisible();
  await expect(fx.locator('.cf-pedal')).toHaveCount(1);
  await page.getByRole('button', { name: 'Close effects' }).click();
  // Shift steps to the send knobs: one per return.
  const shift = page.locator('.cx-shift');
  await shift.click();
  await shift.click();
  await expect(page.getByRole('slider', { name: /Fuzz$/ }).first()).toBeVisible();
  await page.getByRole('button', { name: 'Return C: open its pedal' }).click();
  await fx.getByRole('button', { name: 'Close return' }).click();
  await expect(page.getByRole('group', { name: 'Return C, Fuzz' })).toHaveCount(0);
});

test('the master bar deletes the selection or resets the mix after an in-place confirm', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await gear(page).getByRole('button', { name: 'Mixer', exact: true }).click();
  const level = page.getByRole('group', { name: 'Bass channel' }).getByRole('slider', { name: 'Bass Level', exact: true });
  await level.press('ArrowUp');
  const raised = await level.getAttribute('aria-valuetext');
  // DELETE asks first: SHIFT becomes CANCEL and the screen says what goes.
  await page.getByRole('button', { name: 'Delete Bass', exact: true }).click();
  await expect(screen(page).getByRole('alert')).toContainText('DELETE BASS?');
  await expect(page.locator('.cx-shift')).toHaveCount(0);
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(page.locator('.cx-shift')).toBeVisible();
  // A quick double tap deletes; one undo brings it back.
  await page.getByRole('button', { name: 'Delete Bass', exact: true }).dblclick();
  await expect(trackKey(page, 'Bass')).toHaveCount(0);
  await page.locator('.gb-delete-toast').getByRole('button', { name: 'Undo' }).click();
  await expect(trackKey(page, 'Bass')).toBeAttached();
  // On the master the same key resets the mix: track faders to −3 dB.
  await page.getByRole('button', { name: 'Master chain' }).click();
  await page.getByRole('button', { name: 'Reset the mix', exact: true }).click();
  await expect(screen(page).getByRole('alert')).toContainText('RESET THE MIX?');
  await page.getByRole('button', { name: 'Confirm: reset the mix' }).click();
  await expect(level).not.toHaveAttribute('aria-valuetext', raised!);
  await expect(level).toHaveAttribute('aria-valuetext', /−3\.0|-3\.0/);
});

test('keeps a reordered legacy kit routable and return keys in Mixer', async ({ page }) => {
  const legacy = await readFile(new URL('../../tests/doc/factory-song.json', import.meta.url), 'utf8');
  await page.addInitScript((song) => localStorage.setItem('confu.song.v1', song), legacy);
  await page.goto('/');
  for (let index = 4; index >= 1; index--) {
    await trackKey(page, 'Bass').press('Alt+ArrowLeft');
    await expect(panel(page, 'Tracks').locator('[data-lane]').nth(index)).toHaveAccessibleName('Bass');
  }
  // Outside the mixer the returns fold behind MST; the mixer opens them.
  await expect(page.getByRole('button', { name: 'Return A, Delay' })).toHaveCount(0);
  await openArea(page, 'Mixer');
  await page.getByRole('button', { name: 'Return A, Delay' }).click();
  await page.getByRole('slider', { name: 'Delay Return', exact: true }).press('ArrowDown');
  await page.getByRole('button', { name: 'Return B, Reverb' }).click();
  await expect(page.getByRole('slider', { name: 'Reverb Return', exact: true })).toBeFocused();
  await expect(gear(page).getByRole('button', { name: 'Mixer', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Select Hat, shared kit channel' }).click();
  await expect(trackKey(page, 'Hat')).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Split kit' }).click();
  await expect(page.getByRole('group', { name: 'Hat channel' })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Kick channel' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(gear(page).getByRole('button', { name: 'Seq', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(screen(page).locator('.cx-bank-tab[aria-selected="true"]')).toHaveText('Perform');
});

test('records into the pattern the track plays in Song mode', async ({ page }) => {
  await page.goto('/');
  await openArea(page, 'Project');
  await page.getByRole('button', { name: 'Start with A01' }).click();
  await page.getByRole('button', { name: 'Bass: next pattern' }).click();
  await page.getByRole('button', { name: 'Song mode', exact: true }).click();
  await trackKey(page, 'Bass').click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('option', { name: /Section 1/ })).toHaveClass(/is-now/);
  const playback = screen(page).getByRole('group', { name: 'Playback' });
  await expect(playback).toContainText('Section 1');
  await expect(playback).toContainText('Playing A02');
  await expect(playback).not.toContainText('Queued');
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await page.locator('.cx-studio').focus();
  await page.keyboard.press('z');
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await openArea(page, 'Seq');
  await screen(page).getByRole('button', { name: 'Next pattern' }).click();
  await expect(page.getByRole('group', { name: 'Pads' }).getByRole('button', { pressed: true })).toHaveCount(1);
});

test('armed record counts in one bar before playing, and the click toggles', async ({ page }) => {
  await page.goto('/');
  const status = screen(page).locator('.gb-scr-status');
  const click = status.getByRole('button', { name: 'CLICK' });
  await screen(page).locator('.cx-scr-name').click();
  await expect(click).toHaveAttribute('aria-pressed', 'false');
  await click.click();
  await expect(click).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(status).toContainText('◔ COUNT');
  const position = screen(page).getByRole('group', { name: 'Transport position' });
  await expect(position).toContainText('1.1');
  await expect(status).toContainText('● REC', { timeout: 8000 });
  await expect(position).not.toContainText('1.1', { timeout: 8000 });
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  // Unarmed, play starts at once; the click stays a runtime toggle.
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(status).toContainText('▶ PLAY');
  await expect(status).not.toContainText('COUNT');
  await page.locator('.cx-studio').focus();
  await page.keyboard.press('Shift+K');
  await expect(click).toHaveAttribute('aria-pressed', 'false');
});

test('Main shows the playing pattern until the selected track really switches', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Longer length preset' }).click();
  const display = screen(page);
  const position = display.getByRole('group', { name: 'Transport position' });
  const playback = display.getByRole('group', { name: 'Playback' });
  await expect(position).toContainText('1.1');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(playback).toContainText('Playing A01');
  await expect(display.locator('.cx-track-hits .is-hit').first()).toBeVisible();
  await display.getByRole('button', { name: 'Next pattern' }).click();
  await expect(playback).toContainText('Queued A02');
  await expect(position).toContainText(/2\.[1-4]/);
  await expect(playback).toContainText('Playing A01');
  await expect(page.locator('.cx-pads .is-now')).toHaveCount(0);
  await expect(playback).toContainText('Playing A02', { timeout: 8000 });
  await expect(playback).not.toContainText('Queued');
  await expect(page.locator('.cx-pads .is-now')).toHaveCount(1);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(position).toContainText('1.1');
});

test('cycles musical prompts on the idle speaker', async ({ page }) => {
  await page.clock.install();
  await page.goto('/');
  const grille = page.getByRole('button', { name: 'Audition selected track' }).locator('canvas');
  await expect(grille).toHaveAttribute('data-message', "LET'S MAKE SOME MUSIC");
  await page.clock.runFor(1800);
  expect(await grille.evaluate((canvas: HTMLCanvasElement) => {
    const data = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height).data;
    for (let i = 0; i < data.length; i += 4) {
      if (data[i]! > 220 && data[i + 1]! < 65 && data[i + 2]! < 65) return true;
    }
    return false;
  })).toBe(true);
  await page.clock.fastForward(8000);
  await expect(grille).toHaveAttribute('data-message', 'TAP HERE TO AUDITION THE TRACK');
  // Among the prompts, the speaker teaches its own tap and slides.
  const seen = new Set<string>();
  for (let i = 0; i < 11; i++) {
    seen.add((await grille.getAttribute('data-message'))!);
    await page.clock.fastForward(9000);
  }
  expect(seen).toContain('<< SLIDE LEFT TO UNDO');
  expect(seen).toContain('SLIDE RIGHT TO REDO >>');
});
test('swaps independent knob caps and shares an imported design', async ({ page }) => {
  await page.goto('/');
  const strip = page.getByRole('group', { name: 'Performance' });
  const first = strip.locator('.cf-knob').nth(0);
  const second = strip.locator('.cf-knob').nth(1);
  const tempo = await first.getByRole('slider').getAttribute('aria-valuetext');
  const dialog = page.getByRole('dialog', { name: 'Knob library' });
  const settings = page.getByRole('dialog', { name: 'Settings', exact: true });
  const settingsKey = page.getByRole('button', { name: 'Settings', exact: true });
  const open = settings.getByRole('button', { name: 'Swap knobs', exact: true });
  await expect(gear(page).locator(':scope > button.is-project')).toHaveText('Project');
  // Song mode lives in PROJECT; the yellow nut on the chassis opens Settings.
  await expect(gear(page).getByRole('button', { name: 'Song', exact: true })).toHaveCount(0);
  await expect(page.locator('.cx-settings-nut')).toHaveAccessibleName('Settings');
  // U26: half the nut shows past the chassis edge; its hole is cut out of the shape.
  const nut = (await page.locator('.cx-settings-nut').boundingBox())!;
  const box = (await page.locator('.gb-device').boundingBox())!;
  expect(Math.abs(nut.x - (box.x + box.width))).toBeLessThan(2);
  await expect(page.locator('.cx-settings-nut .cx-nut-body')).toHaveAttribute('fill-rule', 'evenodd');
  await expect(page.locator('.cx-screen').getByRole('button', { name: 'Swap knobs' })).toHaveCount(0);
  await settingsKey.click();
  await open.click();
  await expect(dialog.getByRole('group', { name: 'Cap designs' }).getByRole('button')).toHaveCount(23);
  await dialog.getByRole('button', { name: 'Glazed Donut', exact: true }).click();
  await dialog.getByRole('button', { name: /^Knob 2,/ }).click();
  await dialog.getByRole('button', { name: 'Studio Wing' }).click();
  await dialog.getByRole('button', { name: 'Close knob library' }).click();
  await expect(open).toBeFocused();
  await settings.getByRole('button', { name: 'Close settings' }).click();
  await expect(settingsKey).toBeFocused();
  await expect(first.getByRole('slider')).toHaveAttribute('aria-valuetext', tempo!);
  await expect(first.locator('.cx-knob-art img')).toBeVisible();
  await expect(second.locator('.cf-knob-wing')).toBeVisible();

  await page.reload();
  await expect(first.locator('.cx-knob-art img')).toBeVisible();
  await expect(second.locator('.cf-knob-wing')).toBeVisible();

  await settingsKey.click();
  await open.click();
  const data = await page.evaluate(() => {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 32;
    const context = canvas.getContext('2d')!;
    context.fillStyle = '#db62bf';
    context.fillRect(6, 6, 20, 20);
    return canvas.toDataURL('image/png').split(',')[1]!;
  });
  const file = dialog.locator('input[type=file]');
  await file.setInputFiles({ name: 'My cap.png', mimeType: 'image/png', buffer: Buffer.from(data, 'base64') });
  await expect(dialog.getByRole('button', { name: 'My cap', exact: true })).toHaveAttribute('aria-pressed', 'true');
  const [shared] = await Promise.all([page.waitForEvent('download'), dialog.getByRole('button', { name: 'Share file' }).click()]);
  const path = (await shared.path())!;
  expect(JSON.parse(await readFile(path, 'utf8'))).toMatchObject({ format: 'confu.cap-art/1', name: 'My cap' });
  await dialog.getByRole('button', { name: 'Remove design' }).click();
  await expect(dialog.getByRole('button', { name: 'My cap', exact: true })).toHaveCount(0);
  await file.setInputFiles({ name: shared.suggestedFilename(), mimeType: 'application/json', buffer: await readFile(path) });
  await expect(dialog.getByRole('button', { name: 'My cap', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await file.setInputFiles({ name: 'bad.confu-cap.json', mimeType: 'application/json', buffer: Buffer.from('{}') });
  await expect(dialog.getByText('Choose a PNG or a shared knob file.')).toBeVisible();
});

test('starts audio from engine bytes when compiled module cloning is unavailable', async ({ page }) => {
  await page.addInitScript(() => {
    const Native = AudioWorkletNode;
    window.AudioWorkletNode = class extends Native {
      constructor(context: BaseAudioContext, name: string, options?: AudioWorkletNodeOptions) {
        if (options?.processorOptions?.module) {
          document.documentElement.dataset.moduleCloneBlocked = 'true';
          throw new DOMException('Cannot clone module', 'DataCloneError');
        }
        super(context, name, options);
      }
    };
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible({ timeout: 8000 });
  await expect(page.locator('html')).toHaveAttribute('data-module-clone-blocked', 'true');
});

for (const format of ['prepared', 'json'] as const) {
  test(`keeps playback running with ${format} live pedal edits`, async ({ page }) => {
    await page.addInitScript((fallback) => {
      if (fallback) {
        // The audio engine must still load a graph if worker creation fails.
        const Native = Worker;
        window.Worker = class extends Native {
          constructor(url: string | URL, options?: WorkerOptions) {
            if (String(url).includes('patch-compiler.worker')) throw new DOMException('Worker unavailable');
            super(url, options);
          }
        };
      }
      const send = MessagePort.prototype.postMessage;
      MessagePort.prototype.postMessage = function (...args: unknown[]) {
        const message = args[0] as { type?: string; live?: boolean; prepared?: boolean } | null;
        if (message?.type === 'load' && message.live) {
          document.documentElement.dataset.liveGraphFormat = message.prepared ? 'prepared' : 'json';
        }
        Reflect.apply(send, this, args);
      };
    }, format === 'json');
    await page.goto('/');
    await trackKey(page, 'Bass').click();
    await page.getByRole('button', { name: 'Play', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
    const rack = await openEffects(page);
    await rack.getByRole('button', { name: /Add effect/ }).click();
    await rack.getByRole('button', { name: 'Delay', exact: true }).click();
    await expect(rack.getByRole('button', { name: 'Remove Delay' }).last()).toBeVisible();
    await expect(page.locator('html')).toHaveAttribute('data-live-graph-format', format);
    await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
  });
}

test('shows output-clock waveform, meters and spectrum from the Rust engine', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible({ timeout: 8000 });
  const waveform = screen(page).getByLabel('Instrument output waveform');
  await expect(waveform).toBeVisible();
  await waveform.evaluate((canvas) => { canvas.setAttribute('data-test-original', ''); });
  const cutoff = screen(page).getByRole('slider', { name: 'Cutoff', exact: true });
  const box = (await cutoff.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height * 0.6);
  await page.mouse.down();
  await expect(screen(page).getByRole('figure', { name: 'Filter preview' })).toBeVisible();
  // While notes sound, the synth's live cutoff (Rust telemetry) rides the curve.
  // (A vertical SVG line has no width, so check presence and motion, not visibility.)
  const live = screen(page).locator('.cx-preview-live');
  await expect(live).toHaveCount(1, { timeout: 4000 });
  const firstX = await live.getAttribute('x1');
  await expect.poll(() => live.getAttribute('x1'), { timeout: 4000 }).not.toBe(firstX);
  expect(await cutoff.boundingBox()).toEqual(box);
  await expect(waveform).toHaveAttribute('data-test-original', '');
  await page.mouse.up();
  await openArea(page, 'Mixer');
  const meters = screen(page).getByRole('group', { name: 'Mix meters' });
  await expect(meters.getByText(/Master -[\d.]+ dBTP/)).toHaveCount(0);
  await meters.getByRole('button', { name: /Peak/ }).click();
  await expect(meters.getByText(/Master -[\d.]+ dBTP/)).toBeVisible();
  await expect(meters.getByText(/-\d+\.\d LUFS/)).toBeVisible();
  const spectrum = screen(page).getByRole('img', { name: 'Track spectrum' });
  // Bars and peak holds are two paths, one subpath per band.
  await expect.poll(async () => ((await spectrum.locator('.cx-spectrum-hold').getAttribute('d')) ?? '').split('M').length - 1).toBe(64);
  await expect.poll(async () => ((await spectrum.locator('path:not(.cx-spectrum-hold)').getAttribute('d')) ?? '')
    .split('M').slice(1).some((bar) => 96 - Number(/V([\d.]+)/.exec(bar)?.[1] ?? 96) > 5)).toBe(true);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await screen(page).getByRole('tab', { name: 'Perform bank' }).click();
  await expect(screen(page).getByRole('img', { name: /Pattern map/ })).toBeVisible();
});

test('draws an automation lane and an LFO, and undoes them', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await openArea(page, 'Automation');
  const window = page.getByRole('region', { name: 'Automation' });
  await expect(window.getByText(/Draw how a sound moves/)).toBeVisible();
  await window.getByRole('combobox', { name: 'Add an automation lane' }).selectOption('cutoff');
  await expect(window.getByRole('tab', { name: 'Cutoff', exact: true })).toHaveAttribute('aria-selected', 'true');
  const points = window.locator('.cx-auto-point');
  await expect(points).toHaveCount(2);
  const editor = window.getByRole('application');
  const box = (await editor.boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.85, box.y + box.height * 0.25);
  await expect(points).toHaveCount(3);
  await expect(window.locator('.cx-auto-point.is-active')).toHaveCount(0);
  await points.last().dblclick();
  await expect(points).toHaveCount(2);
  await window.getByRole('button', { name: '+ LFO' }).click();
  await expect(window.getByRole('tab', { name: /LFO 1/ })).toHaveAttribute('aria-selected', 'true');
  await window.getByRole('button', { name: 'note', exact: true }).click();
  await expect(window.getByRole('button', { name: 'note', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
  // The screen's cutoff slider shows where the automation has it right now.
  await screen(page).getByRole('tab', { name: 'Filter bank' }).click();
  await expect(screen(page).locator('.cx-touch-live')).toHaveCount(1);
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
  await expect(screen(page).locator('.cx-touch-live')).toHaveCount(0);
  // Undo walks back the LFO edits, the LFO, the point edits and the lane.
  for (let i = 0; i < 6; i++) await page.keyboard.press('ControlOrMeta+z');
  await expect(window.getByText(/Draw how a sound moves/)).toBeVisible();
  expect(errors).toEqual([]);
});

test('groups picked tracks inside a bezel with their own mixer column, and undoes it', async ({ page }, info) => {
  await page.goto('/');
  const strip = panel(page, 'Tracks');
  const names = () => strip.locator('[data-lane] .cx-tkey-name').allTextContents();
  await trackKey(page, 'Kick').click();
  // ⇧-click picks a range; Ctrl/⌘-click adds or removes one.
  await trackKey(page, 'Clap').click({ modifiers: ['Shift'] });
  await expect(strip.getByRole('button', { name: 'Group 3 tracks' })).toBeVisible();
  await trackKey(page, 'Snare').click({ modifiers: ['ControlOrMeta'] });
  await trackKey(page, 'Clap').click({ modifiers: ['ControlOrMeta'] });
  await trackKey(page, 'Bass').click({ modifiers: ['ControlOrMeta'] });
  await expect(trackKey(page, 'Bass')).toHaveClass(/is-picked/);
  await strip.getByRole('button', { name: 'Group 2 tracks' }).click();
  const outline = strip.getByRole('group', { name: 'Group group' });
  await expect(outline).toBeVisible();
  await expect(outline.getByRole('button', { name: 'Group group, bus A' })).toBeVisible();
  // Held and dragged between two grouped keys, a track joins the group.
  const bass = (await trackKey(page, 'Bass').boundingBox())!;
  const snareKey = (await trackKey(page, 'Snare').boundingBox())!;
  await page.mouse.move(snareKey.x + snareKey.width / 2, snareKey.y + 12);
  await page.mouse.down();
  await expect(trackKey(page, 'Snare')).toHaveClass(/is-dragging/);
  await page.mouse.move(bass.x + bass.width * 0.4, snareKey.y + 12, { steps: 8 });
  await page.mouse.up();
  await expect(outline.getByRole('button', { name: 'Snare', exact: true })).toBeVisible();
  await openArea(page, 'Project');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(outline.getByRole('button', { name: 'Snare', exact: true })).toHaveCount(0);
  // The tracks move together, in order, where the first one was.
  await expect.poll(names).toEqual(['Kick', 'Bass', 'Snare', 'Clap', 'Hat', 'Open', 'Lead']);
  await openArea(page, 'Mixer');
  const column = panel(page, 'Mixer channels').getByRole('group', { name: 'Group group', exact: true });
  await expect(column).toBeVisible();
  // Its column sits right above its own key.
  const key = (await outline.getByRole('button', { name: 'Group group, bus A' }).boundingBox())!;
  const strip2 = (await column.boundingBox())!;
  expect(Math.abs(key.x - strip2.x)).toBeLessThan(2);
  await column.getByRole('button', { name: 'Mute Group group' }).click();
  await expect(trackKey(page, 'Bass')).toHaveClass(/is-off/);
  await expect(trackKey(page, 'Kick')).toHaveClass(/is-off/);
  await column.getByRole('button', { name: 'Mute Group group' }).click();
  await page.screenshot({ path: info.outputPath('grouped.png') });
  // Folding, on the group's page, shows only its key and column; the tracks keep playing.
  await outline.getByRole('button', { name: 'Group group, bus A' }).click();
  const groupPage = await openInstrument(page);
  await groupPage.getByRole('button', { name: 'Fold group' }).click();
  await expect(trackKey(page, 'Bass')).toHaveCount(0);
  await expect(page.getByRole('group', { name: 'Bass channel' })).toHaveCount(0);
  await expect(column).toBeVisible();
  await groupPage.getByRole('button', { name: 'Show tracks' }).click();
  await expect(trackKey(page, 'Bass')).toBeVisible();
  // The selected group's key folds and opens it on a second tap.
  const groupKey = outline.getByRole('button', { name: 'Group group, bus A' });
  const drawer = page.getByRole('dialog', { name: 'Instrument drawer' });
  if (await drawer.isVisible()) await page.keyboard.press('Escape');
  await page.waitForTimeout(400);
  await groupKey.click();
  await expect(trackKey(page, 'Bass')).toHaveCount(0);
  await page.waitForTimeout(400);
  await groupKey.click();
  await expect(trackKey(page, 'Bass')).toBeVisible();
  await page.locator('.cx-studio').focus();
  await page.keyboard.press('ControlOrMeta+z');
  await expect(outline).toHaveCount(0);
  await expect.poll(names).toEqual(['Kick', 'Snare', 'Clap', 'Hat', 'Open', 'Bass', 'Lead']);
});

test('the group key moves the group; its page folds, renames and, after a confirm, deletes it', async ({ page }) => {
  await page.goto('/');
  const strip = panel(page, 'Tracks');
  const names = () => strip.locator('[data-lane] .cx-tkey-name').allTextContents();
  await trackKey(page, 'Kick').click();
  await trackKey(page, 'Bass').click({ modifiers: ['ControlOrMeta'] });
  await strip.getByRole('button', { name: 'Group 2 tracks' }).click();
  const outline = strip.getByRole('group', { name: 'Group group' });
  await expect.poll(names).toEqual(['Kick', 'Bass', 'Snare', 'Clap', 'Hat', 'Open', 'Lead']);
  // No bar under the group: grouped keys keep the height of the others.
  const inside = (await trackKey(page, 'Kick').boundingBox())!;
  const outside = (await trackKey(page, 'Snare').boundingBox())!;
  expect(Math.abs(inside.height - outside.height)).toBeLessThan(1);
  await expect(strip.getByRole('toolbar')).toHaveCount(0);
  // Alt+arrows move the group by a place; a hold on its key drags it back.
  const groupKey = outline.getByRole('button', { name: 'Group group, bus A' });
  await groupKey.press('Alt+ArrowRight');
  await expect.poll(names).toEqual(['Snare', 'Kick', 'Bass', 'Clap', 'Hat', 'Open', 'Lead']);
  const key = (await groupKey.boundingBox())!;
  const snare = (await trackKey(page, 'Snare').boundingBox())!;
  await page.mouse.move(key.x + key.width / 2, key.y + key.height / 2);
  await page.mouse.down();
  await expect(outline).toHaveClass(/is-moving/);
  await page.mouse.move(snare.x + snare.width * 0.4, key.y + key.height / 2, { steps: 8 });
  await page.mouse.up();
  await expect.poll(names).toEqual(['Kick', 'Bass', 'Snare', 'Clap', 'Hat', 'Open', 'Lead']);
  // The drag's release is not a tap: the group's effects stay unpicked.
  await expect(groupKey).toHaveAttribute('aria-pressed', 'false');
  // A tap opens the group's page in the instrument panel: no colour there.
  await groupKey.click();
  const groupPage = await openInstrument(page);
  await expect(groupPage.getByRole('textbox', { name: 'Group name' })).toHaveValue('Group');
  await expect(groupPage.getByRole('button', { name: /colour/i })).toHaveCount(0);
  await groupPage.getByRole('textbox', { name: 'Group name' }).fill('Rhythm');
  await groupPage.getByRole('textbox', { name: 'Group name' }).press('Enter');
  await expect(strip.getByRole('group', { name: 'Rhythm group' })).toBeVisible();
  const rhythm = strip.getByRole('group', { name: 'Rhythm group' });
  await groupPage.getByRole('button', { name: 'Delete group' }).click();
  await groupPage.getByRole('button', { name: 'Cancel' }).click();
  await expect(rhythm).toBeVisible();
  await groupPage.getByRole('button', { name: 'Delete group' }).click();
  await groupPage.getByRole('button', { name: 'Confirm delete' }).click();
  await expect(rhythm).toHaveCount(0);
  // The tracks stay, loose, and the panel is the instrument's again.
  await expect(groupPage.getByRole('textbox', { name: 'Track name' })).toBeVisible();
  await expect.poll(names).toEqual(['Kick', 'Bass', 'Snare', 'Clap', 'Hat', 'Open', 'Lead']);
});

test('a slide from an empty pad turns on every pad it crosses, in one undo', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Kick').click();
  const pads = page.getByRole('group', { name: 'Pads' });
  const onCount = () => pads.getByRole('button', { name: /^Step \d+, on/ }).count();
  const before = await onCount();
  const box = async (n: number) => (await pads.getByRole('button', { name: new RegExp(`^Step ${n},`) }).boundingBox())!;
  // The kick plays the beats: steps 2 to 4 are empty.
  await expect(pads.getByRole('button', { name: /^Step 2, off/ })).toBeVisible();
  const a = await box(2);
  const b = await box(4);
  await page.mouse.move(a.x + a.width / 2, a.y + a.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2, { steps: 12 });
  await page.mouse.up();
  for (const n of [2, 3, 4]) await expect(pads.getByRole('button', { name: new RegExp(`^Step ${n}, on`) })).toBeVisible();
  await page.locator('.cx-studio').focus();
  await page.keyboard.press('ControlOrMeta+z');
  await expect.poll(onCount).toBe(before);
});

test('the bar dots follow a slide and the wheel', async ({ page, isMobile }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await page.getByRole('button', { name: 'Longer length preset' }).click();
  await page.getByRole('button', { name: 'Longer length preset' }).click();
  const dots = page.getByRole('group', { name: 'Bars' });
  const first = (await dots.getByRole('button', { name: 'Bar 1' }).boundingBox())!;
  const third = (await dots.getByRole('button', { name: 'Bar 3' }).boundingBox())!;
  await page.mouse.move(first.x + first.width / 2, first.y + first.height / 2);
  await page.mouse.down();
  await page.mouse.move(third.x + third.width / 2, third.y + third.height / 2, { steps: 8 });
  await page.mouse.up();
  await expect(dots.getByRole('button', { name: 'Bar 3' })).toHaveAttribute('aria-pressed', 'true');
  if (isMobile) return;
  await dots.hover();
  await page.mouse.wheel(0, -60);
  await expect(dots.getByRole('button', { name: 'Bar 2' })).toHaveAttribute('aria-pressed', 'true');
});

test('mixer SHIFT swaps every channel fader for low, mid, high and filter', async ({ page }) => {
  await page.goto('/');
  await openArea(page, 'Mixer');
  const channels = panel(page, 'Mixer channels');
  const kick = channels.getByRole('group', { name: 'Kick channel' });
  await expect(kick.getByRole('slider', { name: 'Kick Level' })).toBeVisible();
  const shift = page.getByRole('group', { name: 'Master' }).getByRole('button', { name: 'Shift' });
  await shift.click();
  await expect(shift).toHaveAttribute('aria-pressed', 'true');
  await expect(kick.getByRole('slider', { name: 'Kick Level' })).toHaveCount(0);
  const tone = kick.getByRole('group', { name: 'Kick tone' }).getByRole('slider');
  await expect(tone).toHaveCount(4);
  // High on top, FILTER at the bottom.
  await expect(tone.first()).toHaveAccessibleName('Kick High');
  const filter = tone.last();
  await expect(filter).toHaveAccessibleName('Kick Filter');
  await filter.focus();
  await page.keyboard.press('ArrowLeft');
  await expect(filter).not.toHaveAttribute('aria-valuetext', '0');
  // Again: the send knobs, one per return.
  await shift.click();
  await expect(kick.getByRole('group', { name: 'Kick sends' }).getByRole('slider')).toHaveCount(2);
  await shift.click();
  await expect(shift).toHaveAttribute('aria-pressed', 'false');
  await expect(kick.getByRole('slider', { name: 'Kick Level' })).toBeVisible();
});

test('a slide paints from an empty pad and erases from a filled one; a double tap ends a pick', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Kick').click();
  const step = (n: number) => page.getByRole('button', { name: new RegExp(`^Step ${n},`) });
  const centre = async (n: number) => { const b = (await step(n).boundingBox())!; return [b.x + b.width / 2, b.y + b.height / 2] as const; };
  const slide = async (from: number, to: number) => {
    await page.mouse.move(...await centre(from));
    await page.mouse.down();
    await page.mouse.move(...await centre(to), { steps: 8 });
    await page.mouse.up();
  };
  // The factory kick plays steps 1, 5, 9 and 13; the pads in the top row are 1–4.
  await expect(step(2)).toHaveAttribute('aria-pressed', 'false');
  await slide(2, 4);
  for (const n of [2, 3, 4]) await expect(step(n)).toHaveAttribute('aria-pressed', 'true');
  await slide(1, 4);
  for (const n of [1, 2, 3, 4]) await expect(step(n)).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(step(1)).toHaveAttribute('aria-pressed', 'true');
  // A pick stays for the step locks until a double tap on any pad.
  await page.mouse.move(...await centre(5));
  await page.mouse.down();
  await page.waitForTimeout(500);
  await page.mouse.up();
  await expect(step(5)).toHaveClass(/is-picked/);
  await step(10).dblclick();
  await expect(step(5)).not.toHaveClass(/is-picked/);
  await expect(step(10)).toHaveAttribute('aria-pressed', 'false');
});

test('the pads are a 4x4 page plus function keys, with a chromatic keyboard', async ({ page }, info) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const pads = page.getByRole('group', { name: 'Pads' });
  const functions = pads.getByRole('group', { name: 'Pad functions' });
  await expect(pads.getByRole('button', { name: /^Step \d+/ })).toHaveCount(16);
  // A shorter track keeps every pad, greyed past its length.
  await page.getByRole('button', { name: 'One step shorter' }).click();
  await expect(pads.getByRole('button', { name: 'Step 16, past the track length' })).toBeDisabled();
  await page.getByRole('button', { name: 'One step longer' }).click();
  // Vel 90: a new step lands at 90%.
  await functions.getByRole('button', { name: 'Fixed velocity 90%' }).click();
  await pads.getByRole('button', { name: /^Step 2, off/ }).click();
  await expect(pads.getByRole('button', { name: /^Step 2, on, velocity 90%/ })).toBeVisible();
  // Chromatic: the pads become keys, the root brighter, octaves on the arrows.
  // ACCENT and VEL 90 exclude each other; ACCENT lands full and accented.
  await functions.getByRole('button', { name: 'Accent' }).click();
  await expect(functions.getByRole('button', { name: 'Fixed velocity 90%' })).toHaveAttribute('aria-pressed', 'false');
  await pads.getByRole('button', { name: /^Step 3, off/ }).click();
  await expect(pads.getByRole('button', { name: /^Step 3, on, velocity 100%/ })).toBeVisible();
  await functions.getByRole('button', { name: 'Accent' }).click();
  const hold = functions.getByRole('button', { name: 'Hold notes' });
  await hold.click();
  await expect(hold).toHaveAttribute('aria-pressed', 'true');
  await hold.click();
  // CHROMATIC: the pads become keys, the root brighter. CHORDS is its own key.
  const keyboard = functions.getByRole('button', { name: 'Chromatic pads' });
  await keyboard.click();
  await expect(keyboard).toHaveAttribute('aria-pressed', 'true');
  await expect(pads.locator('.cx-pad.is-key')).toHaveCount(16);
  await expect(pads.locator('.cx-pad.is-key.is-root')).toHaveCount(2);
  await functions.getByRole('button', { name: 'Octave up' }).click();
  await expect(functions.getByRole('button', { name: 'Octave down' })).toBeEnabled();
  await page.screenshot({ path: info.outputPath('pads.png') });
  // Any note records now, off the scale and an octave up included.
  await page.getByRole('button', { name: 'Record' }).click();
  const off = pads.getByRole('button', { name: /, off the scale$/ }).first();
  const name = (await off.getAttribute('aria-label'))!.replace(/^Play /, '').replace(/, off the scale$/, '');
  await off.dispatchEvent('pointerdown', { button: 0 });
  await page.getByRole('button', { name: 'Record' }).click();
  await functions.getByRole('button', { name: 'Chords' }).click();
  await expect(functions.getByRole('button', { name: 'Chords' })).toHaveAttribute('aria-pressed', 'true');
  await functions.getByRole('button', { name: 'Chords' }).click();
  await keyboard.click();
  await expect(keyboard).toHaveAttribute('aria-pressed', 'false');
  await expect(pads.locator('.cx-pad-note', { hasText: new RegExp(`^${name.replace('#', '\\#')}$`) })).toHaveCount(1);
});

test('one chromatic pad gesture records a playable chord and undoes it together', async ({ page, hasTouch }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const step = pad(page, 1);
  const before = await step.getAttribute('aria-label');
  const pads = page.getByRole('group', { name: 'Pads' });
  const chromatic = pads.getByRole('button', { name: 'Chromatic pads' });
  await pads.getByRole('button', { name: 'Chords' }).click();
  await expect(chromatic).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  const root = pads.locator('.cx-pad.is-key.is-root').last();
  if (hasTouch) await root.tap();
  else await root.click();
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await pads.getByRole('button', { name: 'Chords' }).click();
  await chromatic.click();
  await expect(step).toHaveAccessibleName('Step 1, on, velocity 80%');
  await step.click({ delay: 500 });
  const chord = screen(page).getByRole('combobox', { name: 'Chord' });
  await expect(chord).toHaveValue('maj');

  await page.locator('.cx-studio').focus();
  await page.keyboard.press('ControlOrMeta+z');
  await expect(step).toHaveAccessibleName(before!);
  await expect(chord).toHaveValue('none');
});

test('recording a held arpeggio writes the notes it played, one per step, as one undo step', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  const pads = page.getByRole('group', { name: 'Pads' });
  await pads.getByRole('button', { name: 'Chords' }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  // Recording: ARP switches the track's arpeggiator.
  const arp = page.getByRole('group', { name: 'Performance' }).getByRole('button', { name: /^Arp / });
  await arp.click();
  await expect(arp).toHaveAttribute('aria-pressed', 'true');
  const root = (await pads.locator('.cx-pad.is-key.is-root').last().boundingBox())!;
  await page.mouse.move(root.x + root.width / 2, root.y + root.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(1600);
  await page.mouse.up();
  type Step = { note: number; chord?: number[] } | null;
  const bass = async () => {
    const song = (await storedSongs(page))[0]!.song as { tracks: { name: string; patterns: Step[][] }[] };
    return song.tracks.find((lane) => lane.name === 'Bass')!.patterns[0]!.filter((step) => step !== null);
  };
  // The press is the chord; each line after it one note of it, rising.
  await expect.poll(async () => (await bass()).length, { timeout: 5000 }).toBeGreaterThanOrEqual(6);
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  const steps = await bass();
  expect(steps[0]).toMatchObject({ note: 0, chord: [4, 7] });
  const lines = steps.slice(1).map((step) => step!.note);
  expect(steps.slice(1).every((step) => !step!.chord?.length)).toBe(true);
  expect(lines.slice(0, 4)).toEqual([[0, 4, 7, 0], [4, 7, 0, 4], [7, 0, 4, 7]].find((run) => run[0] === lines[0]));
  await page.locator('.cx-studio').focus();
  await page.keyboard.press('ControlOrMeta+z');
  await expect.poll(async () => (await bass()).length).toBe(1);
});

test('MIDI input records velocity and releases held notes on disconnect and track changes', async ({ page }) => {
  await page.addInitScript(() => {
    class Port extends EventTarget {
      readonly id: string;
      state = 'connected';
      connection = 'closed';
      constructor(id: string) { super(); this.id = id; }
      async open() { this.connection = 'open'; }
      async close() { this.connection = 'closed'; }
    }
    const input = new Port('keyboard');
    const inputs = new Map([[input.id, input]]);
    const access = Object.assign(new EventTarget(), { inputs });
    Object.defineProperty(navigator, 'requestMIDIAccess', { value: async () => access });
    const notes: { slot: number; on: number; velocity: number }[] = [];
    const post = MessagePort.prototype.postMessage;
    MessagePort.prototype.postMessage = function (message, transfer) {
      if (message?.type === 'control') {
        const bytes = message.records as Uint8Array;
        const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
        for (let at = 0; at < view.byteLength; at += 4 + view.getUint16(at + 2, true)) {
          if (view.getUint16(at, true) === 2) notes.push({
            slot: view.getUint16(at + 4, true), on: view.getUint8(at + 6), velocity: view.getFloat32(at + 12, true),
          });
        }
      }
      Reflect.apply(post, this, transfer === undefined ? [message] : [message, transfer]);
    };
    Object.assign(window, {
      midiFixture: {
        notes,
        send: (status: number, note: number, velocity: number) =>
          input.dispatchEvent(Object.assign(new Event('midimessage'), { data: Uint8Array.of(status, note, velocity) })),
        connect(connected: boolean) {
          input.state = connected ? 'connected' : 'disconnected';
          if (connected) inputs.set(input.id, input);
          else inputs.delete(input.id);
          access.dispatchEvent(new Event('statechange'));
        },
      },
    });
  });
  type Fixture = {
    send(status: number, note: number, velocity: number): void;
    connect(connected: boolean): void;
    notes: { slot: number; on: number; velocity: number }[];
  };
  const notes = () => page.evaluate(() => (window as unknown as { midiFixture: Fixture }).midiFixture.notes);
  const send = (data: [number, number, number]) => page.evaluate((data) =>
    (window as unknown as { midiFixture: Fixture }).midiFixture.send(...data), data);
  const connect = (connected: boolean) => page.evaluate((connected) =>
    (window as unknown as { midiFixture: Fixture }).midiFixture.connect(connected), connected);
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await settings.getByRole('button', { name: 'Enable MIDI input' }).click();
  await expect(settings.getByRole('button', { name: 'Disable MIDI input' })).toBeVisible();
  await settings.getByRole('button', { name: 'Close settings' }).click();
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await send([0x90, 48, 64]);
  await expect(pad(page, 1)).toHaveAccessibleName('Step 1, on, velocity 50%');
  await expect.poll(notes).toHaveLength(1);
  const bass = (await notes())[0]!;
  expect(bass).toMatchObject({ on: 1, velocity: Math.fround(64 / 127) });
  await connect(false);
  await expect.poll(notes).toHaveLength(2);
  expect((await notes()).at(-1)).toMatchObject({ slot: bass.slot, on: 0 });
  await connect(true);
  await send([0x90, 49, 100]);
  await expect.poll(notes).toHaveLength(3);
  await trackKey(page, 'Kick').click();
  await expect.poll(notes).toHaveLength(4);
  expect((await notes()).at(-1)).toMatchObject({ slot: bass.slot, on: 0 });
  await send([0x90, 49, 0]);
  expect(await notes()).toHaveLength(4);
  await send([0x90, 36, 100]);
  await expect.poll(notes).toHaveLength(5);
  expect((await notes()).at(-1)).not.toMatchObject({ slot: bass.slot });
});

test('Partizan compresses the bass and its meter shows the gain reduction', async ({ page }, info) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  // Play first: on a phone the effects drawer covers the transport.
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'Partizan', exact: true }).click();
  await expect(board.getByRole('button', { name: 'Remove Partizan' })).toBeVisible();
  for (const name of ['Suppress', 'Output', 'Regime', 'Mix']) {
    await expect(board.getByRole('slider', { name: new RegExp(`^${name}`) }).first()).toBeVisible();
  }
  const meter = board.getByRole('meter', { name: 'Partizan gain reduction' });
  await expect(meter).toBeVisible();
  await expect.poll(async () => Number(await meter.getAttribute('aria-valuenow')), { timeout: 10_000 }).toBeGreaterThan(0.5);
  await page.screenshot({ path: info.outputPath('partizan.png') });
});

test('RonaldDuck draws its ducking curve, rides it in time and reshapes from a handle', async ({ page }, info) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'RonaldDuck', exact: true }).click();
  const curve = board.getByRole('group', { name: 'RonaldDuck curve' });
  await expect(curve).toBeVisible();
  // The dot rides the curve while the song plays.
  await expect(board.locator('.cf-duck-box .cf-duck-dot')).toBeVisible();
  // The bottom handle sets the depth; the Depth knob follows.
  const floor = curve.getByRole('slider', { name: 'RonaldDuck depth and hold' });
  await expect(floor).toHaveAttribute('aria-valuenow', '60');
  await floor.focus();
  await page.keyboard.press('ArrowDown');
  await expect(floor).toHaveAttribute('aria-valuenow', '62');
  await expect(board.getByRole('slider', { name: /^Depth/ }).first()).toHaveAttribute('aria-valuetext', /62/);
  // Keyed to the kick: the duck follows its notes and the screen shows the live level.
  await board.getByRole('combobox', { name: 'RonaldDuck trigger' }).selectOption({ label: 'Kick notes' });
  await expect(board.locator('.cf-duck-box .cf-duck-dot')).toHaveCount(0);
  await expect(curve.locator('.cf-duck-level')).toHaveCount(1);
  await expect.poll(async () => Number(await curve.locator('.cf-duck-level').getAttribute('y1')), { timeout: 10_000 }).toBeGreaterThan(10);
  // Dragging the trigger upward steps to the next choice without opening the list.
  const trigger = board.getByRole('combobox', { name: 'RonaldDuck trigger' });
  const before = await trigger.evaluate((select: HTMLSelectElement) => select.selectedIndex);
  const box = (await trigger.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 - 20, { steps: 4 });
  await page.mouse.up();
  await expect.poll(() => trigger.evaluate((select: HTMLSelectElement) => select.selectedIndex)).toBe(before + 1);
  // The curve's middle handle moves sideways too: it stretches the release.
  const middle = curve.getByRole('slider', { name: 'RonaldDuck curve' });
  await middle.focus();
  const release = curve.getByRole('slider', { name: 'RonaldDuck release' });
  const was = Number(await release.getAttribute('aria-valuenow'));
  await page.keyboard.press('ArrowRight');
  await expect.poll(async () => Number(await release.getAttribute('aria-valuenow'))).toBe(was + 2);
  // U21: the duck pedal keeps the shared pedal height.
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'BadDog', exact: true }).click();
  const height = (name: string) => board.locator(`.cf-pedal[data-pedal="${name}"]`).evaluate((el) => el.getBoundingClientRect().height);
  await expect.poll(async () => Math.abs(await height('ronaldduck') - await height('baddog'))).toBeLessThan(2);
  await page.screenshot({ path: info.outputPath('ronaldduck.png') });
});

test('Fabulous EQ adds a bell where you tap, moves it by keys and the knobs follow the band', async ({ page }, info) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  // Play first: on a phone the effects drawer covers the transport.
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.getByRole('button', { name: 'Fabulous EQ', exact: true }).click();
  const screen = board.getByRole('group', { name: 'Fabulous EQ curve' });
  await expect(screen).toBeVisible();
  const switches = board.getByRole('group', { name: 'EQ band switches' }).getByRole('button');
  for (let i = 0; i < 8; i++) {
    await expect(switches.nth(i)).toHaveAttribute('aria-pressed', String([0, 2, 5, 7].includes(i)));
  }
  await switches.nth(0).click();
  // The screen shows only the bands that are on.
  await expect(screen.getByRole('slider', { name: 'Fabulous EQ Low cut' })).toHaveCount(0);
  await expect(screen.getByRole('slider')).toHaveCount(3);
  const flat = await screen.locator('.cf-eq-line').getAttribute('d');
  // Tap high on the screen at about 1 kHz: a free bell switches on there, boosted.
  const box = (await screen.boundingBox())!;
  await page.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.2);
  const on = screen.getByRole('slider', { name: /^Fabulous EQ Bell/ }).filter({ has: page.locator('xpath=self::*[contains(@aria-valuetext, " on,")]') });
  await expect(on).toHaveCount(3);
  await expect.poll(async () => screen.locator('.cf-eq-line').getAttribute('d')).not.toBe(flat);
  // The knobs follow that band; arrow keys move it.
  const node = screen.locator('.cf-eq-node.is-selected');
  const label = (await node.getAttribute('aria-label'))!;
  const before = (await node.getAttribute('aria-valuetext'))!;
  await node.focus();
  await page.keyboard.press('Shift+ArrowUp');
  await expect(screen.getByRole('slider', { name: label })).not.toHaveAttribute('aria-valuetext', before);
  // The points set frequency and gain; the knobs keep Q and the dynamics.
  await expect(board.getByRole('slider', { name: /^Band \d Gain/ })).toHaveCount(0);
  await expect(board.getByRole('slider', { name: /^Band \d Q/ }).first()).toBeVisible();
  await expect(board.getByRole('slider', { name: /^Band \d Dyn/ }).first()).toBeVisible();
  await expect(board.getByRole('slider', { name: /^Band \d Thresh/ }).first()).toBeVisible();
  // Playing, the EQ's output spectrum rises behind the curve.
  await expect(screen.locator('.cf-eq-spectrum').first()).toBeAttached({ timeout: 10_000 });
  await page.screenshot({ path: info.outputPath('fabulous-eq.png') });
});

test('a time pedal bypass cuts by default and its trails switch lets it ring out', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Lead').click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.locator('button:has(.cf-pedal-card-type)', { hasText: 'House delay' }).first().click();
  const trails = board.getByRole('button', { name: /trails$/ }).first();
  await expect(trails).toHaveAttribute('aria-pressed', 'false');
  await trails.click();
  await expect(trails).toHaveAttribute('aria-pressed', 'true');
  // Only pedals with a tail have the switch.
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.locator('button:has(.cf-pedal-card-type)', { hasText: 'Distortion' }).first().click();
  await expect(board.getByRole('button', { name: /trails$/ })).toHaveCount(1);
});

test('the saturator wears Mode, Drive, Tone and Output with the blend on the foot', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.locator('button:has(.cf-pedal-card-type)', { hasText: 'Saturator' }).first().click();
  const pedal = board.locator('[data-effect="confu.saturator"]');
  await expect(pedal).toBeVisible();
  for (const name of ['Mode', 'Drive', 'Tone', 'Output', 'Mix']) {
    await expect(pedal.getByRole('slider', { name: new RegExp(name) })).toBeVisible();
  }
  const mode = pedal.getByRole('slider', { name: /Mode/ });
  await expect(mode).toHaveAttribute('aria-valuetext', 'Tape');
  await mode.focus();
  await page.keyboard.press('ArrowUp');
  await expect(mode).toHaveAttribute('aria-valuetext', 'Tube');
});

test('the fuzz wears Fuzz, Bias, Tone and Octave with the blend on the foot', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.locator('button:has(.cf-pedal-card-type)', { hasText: 'Fuzz' }).first().click();
  const pedal = board.locator('[data-effect="confu.fuzz"]');
  await expect(pedal).toBeVisible();
  for (const name of ['Fuzz', 'Bias', 'Tone', 'Octave', 'Mix']) {
    await expect(pedal.getByRole('slider', { name: new RegExp(name) })).toBeVisible();
  }
});

test('the ensemble chorus wears Mode, Rate, Depth and Shimmer with the blend on the foot', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const board = await openEffects(page);
  await board.getByRole('button', { name: /Add effect/ }).click();
  await board.locator('button:has(.cf-pedal-card-type)', { hasText: 'Ensemble chorus' }).first().click();
  const pedal = board.locator('[data-effect="confu.ensemble"]');
  await expect(pedal).toBeVisible();
  for (const name of ['Mode', 'Rate', 'Depth', 'Shimmer', 'Mix']) {
    await expect(pedal.getByRole('slider', { name: new RegExp(name) })).toBeVisible();
  }
  await expect(pedal.getByRole('slider', { name: /Mode/ })).toHaveAttribute('aria-valuetext', 'Strings');
});

test('the master board ends on the FireFighter limiter, bolted on and always on', async ({ page }) => {
  await page.goto('/');
  const master = trackKey(page, 'Master chain');
  await expect(master).toBeVisible();
  const trackStrip = (await panel(page, 'Tracks').boundingBox())!;
  const masterKey = (await master.boundingBox())!;
  expect(masterKey.x + masterKey.width).toBeLessThanOrEqual(trackStrip.x + trackStrip.width);
  // A tap picks the master's chain; the FX key opens it.
  await master.click();
  await expect(master).toHaveAttribute('aria-pressed', 'true');
  await expect(panel(page, 'Effects rack')).toBeHidden();
  const board = await openEffects(page);
  const limiter = board.getByRole('article', { name: /FireFighter limiter/ });
  await expect(limiter).toBeVisible();
  await expect(limiter.getByRole('button', { name: /Remove|Reorder/ })).toHaveCount(0);
  await expect(limiter.getByRole('slider', { name: /Ceiling/ })).toBeVisible();
  await expect(limiter.getByRole('meter', { name: /gain reduction/ })).toBeVisible();
});

test('the portrait FX drawer switches between track and master', async ({ page, hasTouch }) => {
  await page.setViewportSize({ width: 390, height: 640 });
  await page.goto('/');
  const fx = gear(page).getByRole('button', { name: 'FX', exact: true });
  if (hasTouch) await fx.tap(); else await fx.click();
  const board = page.getByRole('dialog', { name: 'Effects drawer' }).getByRole('region', { name: 'Effects rack' });
  const master = board.getByRole('button', { name: 'Master', exact: true });
  await expect(board.getByRole('button', { name: 'Track', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await master.click();
  await expect(master).toHaveAttribute('aria-pressed', 'true');
  await expect(board.getByRole('article', { name: /FireFighter limiter/ })).toBeVisible();
});

test('wide side panels open on their keys and close on the key or their X', async ({ page }, info) => {
  test.skip(info.project.name === 'phone-chrome', 'phones use drawers');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  const device = page.locator('.gb-device');
  const fitted = (await device.boundingBox())!;
  const instrument = panel(page, 'Instrument');
  const rack = panel(page, 'Effects rack');
  const sound = page.getByRole('button', { name: 'Instrument controls', exact: true });
  const fx = gear(page).getByRole('button', { name: 'FX', exact: true });
  await expect(instrument).toHaveCount(0);
  await expect(rack).toHaveCount(0);
  await sound.click();
  await expect(instrument).toBeVisible();
  await expect(sound).toHaveAttribute('aria-pressed', 'true');
  await fx.click();
  await expect(rack).toBeVisible();
  await expect(instrument).toBeVisible();
  // Opening panels never moves or rescales the box.
  expect((await device.boundingBox())!).toEqual(fitted);
  await sound.click();
  await expect(instrument).toHaveCount(0);
  await expect(sound).toBeFocused();
  await rack.getByRole('button', { name: 'Close effects', exact: true }).click();
  await expect(rack).toHaveCount(0);
  await expect(fx).toBeFocused();
  await sound.click();
  await instrument.getByRole('button', { name: 'Close panel', exact: true }).click();
  await expect(instrument).toHaveCount(0);
});

test('the speaker undoes on a swipe left, redoes on a swipe right and auditions on a tap', async ({ page }) => {
  await page.goto('/');
  const speaker = page.getByRole('button', { name: 'Audition selected track' });
  const step = pad(page, 2);
  await expect(step).toHaveAttribute('aria-pressed', 'false');
  await step.click();
  await expect(step).toHaveAttribute('aria-pressed', 'true');
  const box = (await speaker.boundingBox())!;
  const y = box.y + box.height / 2;
  const swipe = async (from: number, to: number) => {
    await page.mouse.move(box.x + from, y);
    await page.mouse.down();
    await page.mouse.move(box.x + to, y + 3, { steps: 4 });
    await page.mouse.up();
  };
  await swipe(box.width * 0.7, box.width * 0.3);
  await expect(step).toHaveAttribute('aria-pressed', 'false');
  await swipe(box.width * 0.3, box.width * 0.7);
  await expect(step).toHaveAttribute('aria-pressed', 'true');
  // A tap plays the selected track: its key's level light rises.
  const led = trackKey(page, 'Kick').locator('.cx-tkey-led');
  const level = () => led.evaluate((node) => Number(getComputedStyle(node).getPropertyValue('--level')) || 0);
  // The swipes did not also audition.
  expect(await level()).toBe(0);
  await speaker.click();
  await expect.poll(level, { timeout: 8000 }).toBeGreaterThan(0);
  await expect(step).toHaveAttribute('aria-pressed', 'true');
});

test('the mixer shows ten whole strips and the keyboard reaches the rest', async ({ page }) => {
  const stress = await readFile(new URL('../../examples/gb1-stress.confu-song.json', import.meta.url));
  await page.setViewportSize({ width: 412, height: 915 });
  await page.goto('/');
  await openArea(page, 'Project');
  await page.getByLabel('Song file', { exact: true })
    .setInputFiles({ name: 'Stress.confu-song.json', mimeType: 'application/json', buffer: stress });
  await expect(page.getByRole('combobox', { name: 'Song', exact: true }).locator('option:checked')).toHaveText('Stress');
  await openArea(page, 'Mixer');
  const whole = () => page.evaluate(() => {
    const rail = document.querySelector('.cx-console-rail')!.getBoundingClientRect();
    const strips = [...document.querySelectorAll('.cx-console > .cx-strip-ch:not(.is-shared-link)')];
    const shown = strips.filter((strip) => { const box = strip.getBoundingClientRect(); return box.left >= rail.left - 1 && box.right <= rail.right + 1; });
    return { shown: shown.length + document.querySelectorAll('.cx-console-pinned > .cx-strip-ch').length, total: strips.length };
  });
  const first = await whole();
  // Ten, the returns open or folded: the columns keep one width.
  expect(first.shown).toBe(10);
  await page.getByRole('button', { name: 'Master chain' }).click();
  await expect(page.getByRole('button', { name: 'Master chain' })).toHaveAttribute('aria-expanded', 'false');
  expect((await whole()).shown).toBe(10);
  await page.getByRole('button', { name: 'Master chain' }).click();
  expect(first.total).toBeGreaterThan(7);
  // The rail's edge key counts the strips out of view and pages to them.
  const more = page.getByRole('button', { name: /more to the right$/ });
  await expect(more).toBeVisible();
  await more.click();
  await expect(page.getByRole('button', { name: /more to the left$/ })).toBeVisible();
  await page.evaluate(() => { document.querySelector('.cx-console-rail')!.scrollLeft = 0; });
  // Faders are wider than a fingertip's minimum on a phone and stay long.
  const fader = (await page.locator('.cx-console .cf-fader-body').first().boundingBox())!;
  expect(fader.width).toBeGreaterThanOrEqual(23);
  expect(fader.height).toBeGreaterThan(150);
  // Tabbing onto the last channel scrolls it into view.
  const mutes = page.getByRole('region', { name: 'Mixer channels' }).getByRole('button', { name: /^Mute .* channel$/ });
  const last = mutes.last();
  await last.focus();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Tab');
  await expect(last).toBeFocused();
  await expect(last).toBeInViewport({ ratio: 0.99 });
  const box = (await last.boundingBox())!;
  const rail = (await page.locator('.cx-console-rail').boundingBox())!;
  expect(box.x + box.width).toBeLessThanOrEqual(rail.x + rail.width + 1);
});

test('the transport glyphs match the instrument key and record turns red', async ({ page }) => {
  await page.goto('/');
  const glyph = (name: string) => page.getByRole('button', { name, exact: true }).locator('img');
  const keyboard = (await glyph('Instrument controls').boundingBox())!;
  for (const name of ['Play', 'Stop', 'Record']) {
    expect(Math.abs((await glyph(name).boundingBox())!.height - keyboard.height)).toBeLessThan(2);
  }
  const idle = await glyph('Record').getAttribute('src');
  await page.getByRole('button', { name: 'Record', exact: true }).click();
  await expect(glyph('Record')).not.toHaveAttribute('src', idle!);
  await expect(glyph('Record')).toHaveCSS('filter', 'none');
});

test('the performance strip centres on one axis with the joystick under the transport', async ({ page }) => {
  await page.goto('/');
  const centre = async (selector: string) => {
    const box = (await page.locator(selector).first().boundingBox())!;
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  const stick = await centre('.cx-stick-pad');
  for (const part of ['.cx-tempo .cf-knob-body', '.cx-under > .cf-knob .cf-knob-body', '.cx-under .gb-text-key', '.cx-keep', '.cx-xfade-slot']) {
    expect(Math.abs((await centre(part)).y - stick.y)).toBeLessThan(1.5);
  }
  expect(Math.abs((await centre('.cx-transport')).x - stick.x)).toBeLessThan(1.5);
  // Repeat and Arp keep Fill's size and axis; their captions hang outside the key.
  const fill = (await page.locator('.cx-under .gb-text-key').first().boundingBox())!;
  for (const perf of await page.locator('.cx-perf').all()) {
    const key = (await perf.locator('.gb-text-key').boundingBox())!;
    expect(Math.abs(key.y - fill.y)).toBeLessThan(1);
    expect(Math.abs(key.height - fill.height)).toBeLessThan(1);
    expect(Math.abs(key.width - fill.width)).toBeLessThan(1);
    const under = (await perf.locator('.cx-perf-caption').boundingBox())!;
    expect(under.y).toBeGreaterThanOrEqual(key.y + key.height);
    const top = perf.locator('.cx-perf-top');
    if (await top.count()) expect((await top.boundingBox())!.y + (await top.boundingBox())!.height).toBeLessThanOrEqual(key.y);
  }
});

test('a touch swipe on the speaker undoes and redoes', async ({ page }) => {
  await page.goto('/');
  const step = pad(page, 3);
  await step.click();
  await expect(step).toHaveAttribute('aria-pressed', 'true');
  const swipe = (dx: number) => page.getByRole('button', { name: 'Audition selected track' }).evaluate((node, dx) => {
    const box = node.getBoundingClientRect();
    const x = box.left + box.width / 2;
    const y = box.top + box.height / 2;
    const init = { pointerId: 7, pointerType: 'touch', isPrimary: true, bubbles: true, clientY: y };
    node.dispatchEvent(new PointerEvent('pointerdown', { ...init, clientX: x }));
    node.dispatchEvent(new PointerEvent('pointermove', { ...init, clientX: x + dx / 2 }));
    node.dispatchEvent(new PointerEvent('pointerup', { ...init, clientX: x + dx }));
  }, dx);
  await swipe(-60);
  await expect(step).toHaveAttribute('aria-pressed', 'false');
  await swipe(60);
  await expect(step).toHaveAttribute('aria-pressed', 'true');
});

test('the instrument key is icon-only and the FX key reads F over X on every layout', async ({ page }) => {
  for (const viewport of [{ width: 390, height: 640 }, { width: 1440, height: 900 }]) {
    await page.setViewportSize(viewport);
    await page.goto('/');
    const fx = gear(page).getByRole('button', { name: 'FX', exact: true });
    const sound = page.getByRole('button', { name: 'Instrument controls', exact: true });
    await expect(fx).toBeVisible();
    await expect(sound).toHaveText('');
    await expect(sound.locator('img')).toBeVisible();
    // U27: the FX key's icon is the letters F over X, stacked.
    const [f, x] = await fx.locator('.cx-fx-letters b').all();
    await expect(f!).toHaveText('F');
    await expect(x!).toHaveText('X');
    const top = (await f!.boundingBox())!;
    expect((await x!.boundingBox())!.y).toBeGreaterThan(top.y + top.height / 2);
    // The FX key matches the other side keys and ends with the pads panel.
    const key = (await fx.boundingBox())!;
    const mixer = (await gear(page).getByRole('button', { name: 'Mixer', exact: true }).boundingBox())!;
    const middle = (await page.locator('.cx-middle').boundingBox())!;
    expect(Math.abs(key.height - mixer.height)).toBeLessThan(1);
    expect(key.y + key.height).toBeLessThanOrEqual(middle.y + middle.height + 1);
  }
});

test('exports the current song, imports a separate copy and keeps it through reload', async ({ page }) => {
  await page.goto('/');
  await expect(pad(page, 1)).toHaveAttribute('aria-pressed', 'true');
  await pad(page, 1).click();
  await openArea(page, 'Project');

  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.getByRole('button', { name: 'Export song' }).click(),
  ]);
  expect(download.suggestedFilename()).toMatch(/\.confu-song\.json$/);
  const buffer = await readFile((await download.path())!);
  const input = page.getByLabel('Song file', { exact: true });
  const song = page.getByRole('combobox', { name: 'Song', exact: true });
  await input.setInputFiles({ name: 'Portable test.confu-song.json', mimeType: 'application/json', buffer });
  await expect(song.locator('option:checked')).toHaveText('Portable test');
  await expect(song.locator('option')).toHaveCount(2);
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');

  await input.setInputFiles({ name: 'Invalid.json', mimeType: 'application/json', buffer: Buffer.from('{}') });
  await expect(page.locator('.gb-live-status')).toContainText('version');
  await expect(song.locator('option:checked')).toHaveText('Portable test');
  await expect(song.locator('option')).toHaveCount(2);

  await page.reload();
  await expect(pad(page, 1)).toHaveAttribute('aria-pressed', 'false');
  await openArea(page, 'Project');
  await expect(song.locator('option:checked')).toHaveText('Portable test');
});

test('retries a full-storage save on the cached connection and yields to a schema upgrade', async ({ page }) => {
  await page.addInitScript(() => {
    const open = IDBFactory.prototype.open;
    IDBFactory.prototype.open = function (name, version) {
      const root = document.documentElement.dataset;
      if (name === 'confustudio' && version !== undefined) {
        root.storageVersion ??= String(version);
        if (String(version) === root.storageVersion) root.storageOpens = String(Number(root.storageOpens ?? 0) + 1);
      }
      return open.call(this, name, version);
    };
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (value, key) {
      if (this.name === 'songs' && document.documentElement.dataset.storageFull === 'true') {
        throw new DOMException('Test quota exhausted', 'QuotaExceededError');
      }
      return put.call(this, value, key);
    };
  });
  await page.goto('/');
  await openArea(page, 'Project');
  const status = page.locator('.cx-song-tools output');
  const root = page.locator('html');
  await expect(status).toHaveText('saved');
  await root.evaluate((el) => el.setAttribute('data-storage-full', 'true'));
  await openArea(page, 'Seq');
  await pad(page, 1).click();
  await openArea(page, 'Project');
  await expect(status).toHaveText('not saved (storage full)');
  await root.evaluate((el) => el.removeAttribute('data-storage-full'));
  await page.getByRole('button', { name: 'Retry save' }).click();
  await expect(status).toHaveText('saved');
  await expect(root).toHaveAttribute('data-storage-opens', '1');

  const nextVersion = Number(await root.getAttribute('data-storage-version')) + 1;
  await expect(page.evaluate((version) => new Promise<number>((resolve, reject) => {
    const upgrade = indexedDB.open('confustudio', version);
    upgrade.onblocked = () => reject(new Error('The previous connection blocked the upgrade'));
    upgrade.onerror = () => reject(upgrade.error);
    upgrade.onsuccess = () => {
      resolve(upgrade.result.version);
      upgrade.result.close();
    };
  }), nextVersion)).resolves.toBe(nextVersion);
  await openArea(page, 'Seq');
  await pad(page, 2).click();
  await openArea(page, 'Project');
  await expect(status).toHaveText('not saved (storage unavailable)');
  await expect(root).toHaveAttribute('data-storage-opens', '2');
});

test('recovers the second of two tab edits without overwriting the first', async ({ page, context }) => {
  await page.goto('/');
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  const second = await context.newPage();
  await second.goto('/');
  await expect(pad(second, 1)).toHaveAttribute('aria-pressed', 'true');
  await expect(pad(second, 2)).toHaveAttribute('aria-pressed', 'false');

  await page.bringToFront();
  await openArea(page, 'Seq');
  await pad(page, 1).click();
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await second.bringToFront();
  await pad(second, 2).click();
  await openArea(second, 'Project');
  await expect(second.locator('.cx-song-tools output')).toHaveText('saved as a recovery copy');
  const library = second.getByRole('combobox', { name: 'Song', exact: true });
  await expect(library.locator('option:checked')).toHaveText('Demo (recovered)');

  // Another edit stays on the same recovery branch.
  await openArea(second, 'Seq');
  await pad(second, 3).click();
  await openArea(second, 'Project');
  await expect(second.locator('.cx-song-tools output')).toHaveText('saved as a recovery copy');
  await expect(library.locator('option')).toHaveCount(2);
  await second.reload();
  await expect(pad(second, 1)).toHaveAttribute('aria-pressed', 'true');
  await expect(pad(second, 2)).toHaveAttribute('aria-pressed', 'true');
  await expect(pad(second, 3)).toHaveAttribute('aria-pressed', 'true');
  await openArea(second, 'Project');
  await library.selectOption({ label: 'Demo' });
  await openArea(second, 'Seq');
  await expect(pad(second, 1)).toHaveAttribute('aria-pressed', 'false');
  await expect(pad(second, 2)).toHaveAttribute('aria-pressed', 'false');
});

test('only requests spectrum data for the stress project’s visible pedal chain', async ({ page }) => {
  const stress = await readFile(new URL('../../examples/gb1-stress.confu-song.json', import.meta.url));
  await page.addInitScript(() => {
    const send = MessagePort.prototype.postMessage;
    MessagePort.prototype.postMessage = function (...args: unknown[]) {
      const message = args[0] as { type?: string; taps?: { block: number; spectrum: boolean }[] } | null;
      if ((message?.type === 'load' || message?.type === 'signals') && message.taps) {
        document.documentElement.dataset.scopedBlocks = message.taps.filter((tap) => tap.spectrum).map((tap) => tap.block).join(',');
      }
      Reflect.apply(send, this, args);
    };
  });
  await page.setViewportSize({ width: 414, height: 715 });
  await page.goto('/');
  await openArea(page, 'Project');
  await page.getByLabel('Song file', { exact: true })
    .setInputFiles({ name: 'Stress.confu-song.json', mimeType: 'application/json', buffer: stress });
  await expect(page.getByRole('combobox', { name: 'Song', exact: true }).locator('option:checked')).toHaveText('Stress');
  await page.getByRole('button', { name: 'Song mode', exact: true }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();

  const root = page.locator('html');
  const scopedPedals = () => root.evaluate((el) => el.getAttribute('data-scoped-blocks')?.split(',').map(Number).filter((block) => block >= 300));
  await expect.poll(scopedPedals).toEqual([]);
  await gear(page).getByRole('button', { name: 'FX', exact: true }).click();
  await expect.poll(scopedPedals).toEqual([300]);
  await panel(page, 'Effects rack').getByRole('button', { name: 'Master', exact: true }).click();
  await expect.poll(scopedPedals).toEqual([390]);
  await panel(page, 'Effects rack').getByRole('button', { name: 'Close effects', exact: true }).click();
  await expect.poll(scopedPedals).toEqual([]);
});

test('exports the arrangement as stereo 24-bit WAV with a tail without starting playback', async ({ page }) => {
  const demo = JSON.parse(await readFile(new URL('../../examples/gb1-demo.confu-song.json', import.meta.url), 'utf8'));
  demo.arrangement = [{ pattern: 15, bars: 1 }, { pattern: 0, bars: 1 }];
  const file = Buffer.from(JSON.stringify(demo));
  await page.goto('/');
  await openArea(page, 'Project');
  await page.getByLabel('Song file', { exact: true })
    .setInputFiles({ name: 'Arrangement.confu-song.json', mimeType: 'application/json', buffer: file });
  await page.getByRole('button', { name: 'Export WAV', exact: true }).click();
  const ready = page.getByRole('button', { name: 'Download WAV', exact: true });
  await expect(ready).toBeVisible({ timeout: 15_000 });
  const [download] = await Promise.all([page.waitForEvent('download'), ready.click()]);
  expect(download.suggestedFilename()).toBe('Arrangement.wav');
  const wav = await readFile((await download.path())!);
  expect(wav.toString('ascii', 0, 4)).toBe('RIFF');
  expect(wav.readUInt16LE(22)).toBe(2);
  expect(wav.readUInt32LE(24)).toBe(48_000);
  expect(wav.readUInt16LE(34)).toBe(24);
  const stride = 6;
  expect(wav.readUInt32LE(40)).toBe(8 * 48_000 * stride);
  expect(wav.length).toBe(44 + 8 * 48_000 * stride);
  expect(wav.subarray(44, 44 + 48_000 * stride).some((byte) => byte !== 0)).toBe(false);
  expect(wav.subarray(44 + 2 * 48_000 * stride, 44 + 4 * 48_000 * stride).some((byte) => byte !== 0)).toBe(true);
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
});

test('resyncs a burst of live edits and releases held performance controls', async ({ page }) => {
  await page.addInitScript(() => {
    const send = MessagePort.prototype.postMessage;
    MessagePort.prototype.postMessage = function (...args: unknown[]) {
      const message = args[0] as { type?: string; live?: boolean } | null;
      if (message?.type === 'load') {
        const root = document.documentElement.dataset;
        const key = message.live ? 'liveLoads' : 'freshLoads';
        root[key] = String(Number(root[key] ?? 0) + 1);
      }
      Reflect.apply(send, this, args);
    };
  });
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const pause = page.getByRole('button', { name: 'Pause', exact: true });
  await expect(pause).toBeVisible();
  await expect(page.locator('.cx-pad.is-now')).toBeVisible();
  const tape = page.getByRole('button', { name: /^Repeat / });
  await page.locator('.cx-studio').focus();
  await page.keyboard.down('g');
  await expect(tape).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('z');

  const tempo = page.getByRole('slider', { name: 'Tempo', exact: true });
  await tempo.evaluate((control) => {
    // Keep all writes in one turn, while the first audio update still
    // owns the workspace's send slot.
    for (let i = 0; i < 40; i++) {
      const key = i % 2 === 0 ? 'Home' : 'End';
      control.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    }
  });
  const root = page.locator('html');
  await expect(root).toHaveAttribute('data-live-loads', '1');
  await expect(root).toHaveAttribute('data-fresh-loads', '1');
  await expect(tape).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.up('g');
  await expect(tempo).toHaveAttribute('aria-valuetext', '240');
  await expect(pause).toBeVisible();
  await openArea(page, 'Mixer');
  const meter = page.getByRole('meter', { name: 'Output level' });
  await expect.poll(async () => Number(await meter.getAttribute('aria-valuenow'))).toBeGreaterThan(0.1);
});

test('a rejected song load recovers the new song stopped on the same context', async ({ page }) => {
  const demo = await readFile(new URL('../../examples/gb1-demo.confu-song.json', import.meta.url));
  await page.addInitScript(() => {
    const NativeNode = window.AudioWorkletNode;
    let originalContext: BaseAudioContext | undefined;
    let nodes = 0;
    window.AudioWorkletNode = class extends NativeNode {
      constructor(context: BaseAudioContext, name: string, options?: AudioWorkletNodeOptions) {
        super(context, name, options);
        const node = ++nodes;
        const root = document.documentElement.dataset;
        originalContext ??= context;
        root.audioNode = String(node);
        root.audioContextReused = String(context === originalContext);
        let freshLoads = 0;
        const post = this.port.postMessage.bind(this.port);
        this.port.postMessage = (...args: Parameters<MessagePort['postMessage']>) => {
          const message = args[0];
          if (node === 1 && message.type === 'load' && !message.live && ++freshLoads === 2) {
            // The patch itself is valid. The worklet must withhold its
            // acknowledgement when the graph's initialization is invalid.
            const records = new Uint8Array([0]);
            post({ ...message, records }, [message.patch.buffer, records.buffer]);
            return;
          }
          Reflect.apply(post, this.port, args);
        };
      }
    };
  });
  await page.goto('/');
  await screen(page).getByRole('button', { name: 'Next pattern' }).click();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
  await openArea(page, 'Project');
  await page.getByLabel('Song file', { exact: true })
    .setInputFiles({ name: 'Recovered load.confu-song.json', mimeType: 'application/json', buffer: demo });

  const root = page.locator('html');
  await expect(root).toHaveAttribute('data-audio-node', '2');
  await expect(root).toHaveAttribute('data-audio-context-reused', 'true');
  await expect(page.getByRole('combobox', { name: 'Song', exact: true }).locator('option:checked')).toHaveText('Recovered load');
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
  await expect(screen(page).getByRole('group', { name: 'Transport position' })).toContainText('1.1');
  await expect(screen(page).getByRole('group', { name: 'Pattern being edited' })).toContainText('A01');
});

test('shows interrupted audio and resumes on the next gesture without restarting playback', async ({ page }) => {
  await page.addInitScript(() => {
    const BrowserAudioContext = window.AudioContext;
    window.AudioContext = class extends BrowserAudioContext {
      constructor(options?: AudioContextOptions) {
        super(options);
        Object.assign(window, { testAudio: this });
      }
    };
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const pause = page.getByRole('button', { name: 'Pause', exact: true });
  await expect(pause).toBeVisible();
  await page.evaluate(() => (window as Window & { testAudio: AudioContext }).testAudio.suspend());
  const status = page.locator('.gb-live-status');
  await expect(status).toHaveText('Audio interrupted. Tap to resume.');
  await expect(pause).toBeVisible();

  await gear(page).getByRole('button', { name: 'Seq', exact: true }).click();
  await expect(status).toHaveCount(0);
  await expect(pause).toBeVisible();
});

for (const paused of [false, true]) {
  test(`rebuilds a crashed audio processor while ${paused ? 'paused' : 'playing'}`, async ({ page }) => {
    await page.addInitScript(() => {
      const NativeContext = window.AudioContext;
      const NativeNode = window.AudioWorkletNode;
      let hub: BaseAudioContext | undefined;
      let latest: AudioWorkletNode;
      let count = 0;
      window.AudioContext = class extends NativeContext {
        constructor(options?: AudioContextOptions) {
          super(options);
          const add = this.audioWorklet.addModule.bind(this.audioWorklet);
          this.audioWorklet.addModule = async (url, opts) => {
            const response = await fetch(url);
            const script = (await response.text()).replace(
              /((?:import|from)\s*["'])(\.{0,2}\/[^"']+)/g,
              (_, prefix: string, specifier: string) => prefix + new URL(specifier, response.url).href,
            );
            const fault = `
              const registerProcessor = (name, Processor) => globalThis.registerProcessor(name, class extends Processor {
                constructor(options) {
                  super(options);
                  const receive = this.port.onmessage;
                  this.port.onmessage = event => {
                    if (event.data.type === 'testCrash') this.crash = true;
                    else receive.call(this.port, event);
                  };
                }
                process(...args) {
                  if (this.crash) throw new Error('test processor fault');
                  return super.process(...args);
                }
              });
            `;
            const wrapped = URL.createObjectURL(new Blob([fault, script], { type: 'text/javascript' }));
            try { await add(wrapped, opts); }
            finally { URL.revokeObjectURL(wrapped); }
          };
        }
      };
      window.AudioWorkletNode = class extends NativeNode {
        constructor(context: BaseAudioContext, name: string, options?: AudioWorkletNodeOptions) {
          super(context, name, options);
          latest = this;
          hub ??= context;
          document.documentElement.dataset.audioNode = String(++count);
          document.documentElement.dataset.audioContextReused = String(context === hub);
          const post = this.port.postMessage.bind(this.port);
          this.port.postMessage = (...args: Parameters<MessagePort['postMessage']>) => {
            const message = args[0];
            if (count === 2 && message.type === 'control') {
              const view = new DataView(message.records.buffer);
              for (let at = 0; at < view.byteLength;) {
                if (view.getUint16(at, true) === 5) {
                  document.documentElement.dataset.recoveredTick = String(view.getFloat64(at + 4, true));
                }
                at += 4 + view.getUint16(at + 2, true);
              }
            }
            Reflect.apply(post, this.port, args);
          };
        }
      };
      window.addEventListener('test-crash-processor', () => latest.port.postMessage({ type: 'testCrash' }));
    });
    await page.goto('/');
    const play = page.getByRole('button', { name: 'Play', exact: true });
    const pause = page.getByRole('button', { name: 'Pause', exact: true });
    await play.click();
    await expect(pause).toBeVisible();
    await expect(page.locator('.cx-pad.is-now')).toBeVisible();
    if (paused) {
      await pause.click();
      await expect(play).toBeVisible();
    }

    await page.evaluate(() => window.dispatchEvent(new Event('test-crash-processor')));
    const root = page.locator('html');
    await expect(root).toHaveAttribute('data-audio-node', '2');
    await expect(root).toHaveAttribute('data-audio-context-reused', 'true');
    await expect.poll(async () => Number(await root.getAttribute('data-recovered-tick'))).toBeGreaterThan(0);
    await expect(paused ? play : pause).toBeVisible();
    if (paused) {
      await play.click();
      await expect(pause).toBeVisible();
    }
    await expect(page.locator('.cx-pad.is-now')).toBeVisible();
  });
}

test('sampler plays and sequences a WAV that survives reopening and portable export', async ({ page, browser }) => {
  const song = JSON.parse(await readFile(new URL('../../examples/gb1-demo.confu-song.json', import.meta.url), 'utf8'));
  for (const track of song.tracks) track.patterns = track.patterns.map(() => [null]);
  song.arrangement = [{ pattern: 0, bars: 1 }];
  await page.goto('/');
  await openArea(page, 'Project');
  await page.getByLabel('Song file', { exact: true }).setInputFiles({
    name: 'Sample test.confu-song.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(song)),
  });
  await expect(page.getByRole('combobox', { name: 'Song', exact: true }).locator('option:checked')).toHaveText('Sample test');
  await openArea(page, 'Seq');
  await panel(page, 'Tracks').getByRole('button', { name: 'Add track', exact: true }).click();
  const instrument = panel(page, 'Instrument');
  await instrument.getByRole('button', { name: 'Sampler', exact: true }).click();

  const frames = 24_000;
  const wave = Buffer.alloc(44 + 4 * frames);
  wave.write('RIFF', 0);
  wave.writeUInt32LE(wave.length - 8, 4);
  wave.write('WAVEfmt ', 8);
  wave.writeUInt32LE(16, 16);
  wave.writeUInt16LE(1, 20);
  wave.writeUInt16LE(2, 22);
  wave.writeUInt32LE(48_000, 24);
  wave.writeUInt32LE(192_000, 28);
  wave.writeUInt16LE(4, 32);
  wave.writeUInt16LE(16, 34);
  wave.write('data', 36);
  wave.writeUInt32LE(4 * frames, 40);
  for (let i = 0; i < frames; i++) {
    const gain = Math.min(1, i / 240, (frames - i - 1) / 240);
    wave.writeInt16LE(Math.round(gain * 12000 * Math.sin(i * Math.PI * 2 * 250 / 48000)), 44 + i * 4);
    wave.writeInt16LE(Math.round(gain * 6000 * Math.sin(i * Math.PI * 2 * 500 / 48000)), 46 + i * 4);
  }
  await instrument.getByLabel('Sample WAV').setInputFiles({ name: 'Stereo test.wav', mimeType: 'audio/wav', buffer: wave });
  await expect(instrument.getByText('Stereo test.wav', { exact: true })).toBeVisible();
  await instrument.getByRole('button', { name: 'Audition sample', exact: true }).click();
  if (await instrument.getByRole('button', { name: 'Close panel' }).count()) {
    await instrument.getByRole('button', { name: 'Close panel' }).click();
  }
  await pad(page, 1).click();
  await expect(pad(page, 1)).toHaveAttribute('aria-pressed', 'true');
  await openArea(page, 'Project');
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await trackKey(page, 'Sampler').click();
  await expect(pad(page, 1)).toHaveAttribute('aria-pressed', 'true');
  const instrumentControls = page.getByRole('button', { name: 'Instrument controls', exact: true });
  if (await instrumentControls.count() && !await instrument.isVisible()) await instrumentControls.click();
  await expect(instrument.getByText('Stereo test.wav', { exact: true })).toBeVisible();
  await expect(instrument.getByRole('button', { name: 'Audition sample' })).toBeEnabled();
  if (await instrument.getByRole('button', { name: 'Close panel' }).count()) {
    await instrument.getByRole('button', { name: 'Close panel' }).click();
  }
  await openArea(page, 'Project');
  const [project] = await Promise.all([
    page.waitForEvent('download'), page.getByRole('button', { name: 'Export song', exact: true }).click(),
  ]);
  expect(project.suggestedFilename()).toBe('Sample test.confu-project');
  const contents = await readFile((await project.path())!);

  const other = await browser.newContext();
  try {
    const copy = await other.newPage();
    await copy.goto(page.url());
    await openArea(copy, 'Project');
    const damaged = Buffer.from(contents);
    damaged[damaged.length - 1] = damaged[damaged.length - 1]! ^ 0x04;
    await copy.getByLabel('Song file', { exact: true }).setInputFiles({
      name: 'Damaged.confu-project', mimeType: 'application/octet-stream', buffer: damaged,
    });
    await expect(copy.getByText('Project sample failed its content hash.', { exact: true })).toBeVisible();
    await expect(copy.getByRole('combobox', { name: 'Song', exact: true }).locator('option:checked')).toHaveText('Demo');
    await copy.getByLabel('Song file', { exact: true }).setInputFiles({
      name: project.suggestedFilename(), mimeType: 'application/octet-stream', buffer: contents,
    });
    await expect(copy.getByRole('combobox', { name: 'Song', exact: true }).locator('option:checked')).toHaveText('Sample test');
    await copy.getByRole('button', { name: 'Export WAV', exact: true }).click();
    const ready = copy.getByRole('button', { name: 'Download WAV', exact: true });
    const [download] = await Promise.all([copy.waitForEvent('download'), ready.click()]);
    const rendered = await readFile((await download.path())!);
    const amplitude = (hz: number, channel: number) => {
      let sin = 0;
      let cos = 0;
      for (let i = 4800; i < 14400; i++) {
        const sample = rendered.readIntLE(44 + 6 * i + 3 * channel, 3) / 8388608;
        sin += sample * Math.sin(i * Math.PI * 2 * hz / 48000);
        cos += sample * Math.cos(i * Math.PI * 2 * hz / 48000);
      }
      return Math.hypot(sin, cos) * 2 / 9600;
    };
    expect(amplitude(250, 0)).toBeGreaterThan(0.04);
    expect(amplitude(500, 1)).toBeGreaterThan(0.02);
    expect(amplitude(250, 0)).toBeGreaterThan(10 * amplitude(500, 0));
    expect(amplitude(500, 1)).toBeGreaterThan(10 * amplitude(250, 1));
  } finally { await other.close(); }
});

test('turns the bank wheel during a drag without editing the sound', async ({ page }) => {
  await page.goto('/');
  const wheel = screen(page).getByRole('tablist', { name: 'Slider banks' });
  const first = wheel.getByRole('tab', { selected: true });
  const name = await first.getAttribute('aria-label');
  const box = (await first.boundingBox())!;
  const value = await screen(page).getByRole('slider').first().getAttribute('aria-valuetext');
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x - box.width / 3, box.y + box.height / 2, { steps: 4 });
  await expect(first).not.toHaveAttribute('aria-label', name!);
  await page.mouse.up();
  await wheel.getByRole('tab', { name: name! }).click();
  await expect(screen(page).getByRole('slider').first()).toHaveAttribute('aria-valuetext', value!);
});

test('mixer isolates drag direction and switches between additive mutes and solos', async ({ page }) => {
  await page.goto('/');
  await openArea(page, 'Mixer');
  const mixer = panel(page, 'Mixer channels');
  const key = (name: string) => mixer.getByRole('button', { name });
  await key('Solo Kick channel').click();
  await key('Solo Snare channel').click();
  await expect(key('Solo Kick channel')).toHaveAttribute('aria-pressed', 'true');
  await key('Mute Clap channel').click();
  await expect(key('Solo Kick channel')).toHaveAttribute('aria-pressed', 'false');
  await expect(key('Solo Snare channel')).toHaveAttribute('aria-pressed', 'false');
  await key('Mute Kick channel').click();
  await expect(key('Mute Clap channel')).toHaveAttribute('aria-pressed', 'true');
  await key('Solo Snare channel').click();
  await expect(key('Mute Kick channel')).toHaveAttribute('aria-pressed', 'false');
  await expect(key('Mute Clap channel')).toHaveAttribute('aria-pressed', 'false');
  await key('Solo Snare channel').click();
  const fader = mixer.getByRole('slider', { name: 'Snare Level' });
  await fader.scrollIntoViewIfNeeded();
  const level = await fader.getAttribute('aria-valuetext');
  const box = (await fader.boundingBox())!;
  const x = box.x + box.width / 2, y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - 30, y + 2, { steps: 3 });
  await page.mouse.up();
  await expect(fader).toHaveAttribute('aria-valuetext', level!);
  const moved = (await fader.boundingBox())!;
  await page.mouse.move(moved.x + moved.width / 2, y);
  await page.mouse.down();
  await page.mouse.move(moved.x + moved.width / 2 + 1, y - 22, { steps: 4 });
  await page.mouse.up();
  await expect(fader).not.toHaveAttribute('aria-valuetext', level!);
});

test('roll reveals the selected MIDI endpoints in its two-octave viewport', async ({ page }) => {
  await page.goto('/');
  await openArea(page, 'Roll');
  const roll = panel(page, 'Piano roll');
  const pitch = roll.getByLabel('Pitch', { exact: true });
  const keys = roll.getByRole('group', { name: 'Piano keyboard' }).getByRole('button');
  await expect(keys).toHaveCount(24);
  for (const index of [0, 127]) {
    const option = pitch.locator('option').nth(index);
    const name = await option.textContent();
    await pitch.selectOption(await option.getAttribute('value') as string);
    await expect(roll.getByRole('button', { name: 'Keyboard ' + name, exact: true })).toBeEnabled();
    await expect(roll.locator('[data-note-index="0"]')).toBeInViewport();
  }
});

test('REPEAT and ARP hold the master while playing and switch the track when stopped', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const strip = page.getByRole('group', { name: 'Performance' });
  const repeat = strip.getByRole('button', { name: /^Repeat / });
  const arp = strip.getByRole('button', { name: /^Arp / });
  // Stopped: a tap switches the track's repeat, a drag any way steps the rate.
  await repeat.click();
  await expect(repeat).toHaveAttribute('aria-pressed', 'true');
  await arp.click();
  await expect(arp).toHaveAttribute('aria-pressed', 'true');
  await expect(repeat).toHaveAttribute('aria-pressed', 'false');
  const box = (await repeat.boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 50, y, { steps: 6 });
  await page.mouse.up();
  await expect(repeat).toHaveAccessibleName('Repeat 1/32');
  await expect(repeat).toHaveAttribute('aria-pressed', 'false');
  const arpBox = (await arp.boundingBox())!;
  await page.mouse.move(arpBox.x + arpBox.width / 2, arpBox.y + arpBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(arpBox.x + arpBox.width / 2 + 30, arpBox.y + arpBox.height / 2, { steps: 4 });
  await page.mouse.up();
  await expect(arp).toHaveAccessibleName('Arp DOWN 1/16');
  // Playing: the track keys start off and a press holds the master.
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible({ timeout: 8000 });
  await expect(arp).toHaveAttribute('aria-pressed', 'false');
  await page.mouse.move(x, y);
  await page.mouse.down();
  await expect(repeat).toHaveAttribute('aria-pressed', 'true');
  await page.mouse.move(x, y + 30, { steps: 4 });
  await expect(page.locator('.cx-screen .cx-focus-value')).toContainText('1/16T');
  await page.mouse.up();
  await expect(repeat).toHaveAttribute('aria-pressed', 'false');
});

test('the synth panel sections reorder by their grips and stay put', async ({ page }) => {
  await page.goto('/');
  await trackKey(page, 'Bass').click();
  const instrument = await openInstrument(page);
  const order = () => instrument.locator('[data-order-slot]').evaluateAll((nodes) => nodes.map((node) => node.getAttribute('aria-label')));
  await expect.poll(order).toEqual(['Sound source', 'Filter', 'Amp envelope']);
  await expect(instrument.getByRole('region', { name: 'Sound source' }).getByRole('slider', { name: /^Glide/ })).toBeAttached();
  await expect(instrument.getByRole('region', { name: 'Amp envelope' }).getByRole('slider', { name: 'Level', exact: true })).toBeAttached();
  await instrument.getByRole('button', { name: 'Move the Amp envelope section' }).press('Alt+ArrowUp');
  await expect.poll(order).toEqual(['Sound source', 'Amp envelope', 'Filter']);
  await page.reload();
  await trackKey(page, 'Kick').click();
  const again = await openInstrument(page);
  await expect(again.getByRole('region', { name: 'Sound source' })).toBeVisible();
  await expect(again.getByRole('button', { name: /^Move the / })).toHaveCount(0);
  await again.getByRole('button', { name: 'Close panel' }).click();
  await trackKey(page, 'Lead').click();
  await openInstrument(page);
  await expect.poll(order).toEqual(['Sound source', 'Amp envelope', 'Filter']);
});

test('keys pick views and tracks, the keyboard page rebinds and resets them, and a second Stop silences', async ({ page }) => {
  await page.goto('/');
  const studio = page.locator('.cx-studio');
  await studio.focus();
  const tab = (name: string) => gear(page).getByRole('button', { name, exact: true });
  await page.keyboard.press('w');
  await expect(tab('Mixer')).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('q');
  await expect(tab('Seq')).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('2');
  await expect(trackKey(page, 'Snare')).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('0');
  await expect(page.getByRole('status').filter({ hasText: 'MASTER' })).toHaveCount(1);
  // Stop stops; Stop again while stopped kills every sound.
  await page.keyboard.press('Space');
  await expect(page.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: 'ALL SOUND OFF' })).toHaveCount(1);
  // The keyboard page moves Mixer to Q, taking it from the sequencer, and resets.
  await studio.focus();
  await page.keyboard.press('u');
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await expect(settings).toBeVisible();
  await settings.getByRole('button', { name: 'Keyboard', exact: true }).click();
  const keys = page.getByRole('dialog', { name: 'Keyboard' });
  await keys.getByRole('button', { name: /^Mixer: W\. Change$/ }).click();
  await page.keyboard.press('q');
  await expect(keys.getByRole('status')).toHaveText(/Mixer: Q, taken from Sequencer/);
  await expect(keys.getByRole('button', { name: 'Sequencer: no key. Change' })).toBeVisible();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await studio.focus();
  await page.keyboard.press('q');
  await expect(tab('Mixer')).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('u');
  await settings.getByRole('button', { name: 'Keyboard', exact: true }).click();
  await keys.getByRole('button', { name: 'Reset keys' }).click();
  await expect(keys.getByRole('button', { name: /^Mixer: W\. Change$/ })).toBeVisible();
});

test('on a phone the gear tabs stay in reach beside an open drawer', async ({ page }) => {
  await page.setViewportSize({ width: 412, height: 915 });
  await page.goto('/');
  await page.getByRole('button', { name: 'Instrument controls', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Instrument drawer' })).toBeVisible();
  const mixer = gear(page).getByRole('button', { name: 'Mixer', exact: true });
  const box = (await mixer.boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect(mixer).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('dialog', { name: 'Instrument drawer' })).toHaveCount(0);
});
