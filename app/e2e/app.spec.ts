import { expect, type Page, test } from '@playwright/test';

/** A fresh start: no saved songs, page loaded and its library ready. */
async function fresh(page: Page): Promise<void> {
  await page.goto('/classic.html');
  await page.evaluate(async () => {
    localStorage.clear();
    await new Promise((r) => {
      const req = indexedDB.deleteDatabase('confustudio');
      req.onsuccess = req.onerror = req.onblocked = r;
    });
  });
  await page.reload();
  await expect(page.locator('body[data-ready]')).toBeAttached();
}

/** Waits until the autosave has landed. */
async function saved(page: Page): Promise<void> {
  await expect(page.locator('.saved')).toHaveText('saved');
}

/** The open song as stored in IndexedDB. */
async function storedSong(page: Page): Promise<{ tracks: { patterns: unknown[][] }[] }> {
  return page.evaluate(
    () =>
      new Promise((resolve) => {
        const open = indexedDB.open('confustudio');
        open.onsuccess = () => {
          const req = open.result.transaction('songs').objectStore('songs').getAll();
          req.onsuccess = () => resolve(req.result[0].song);
        };
      }),
  );
}

/** Presses Play and waits for the engine; on failure, reports the page's own status. */
async function play(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'Play' }).click();
  try {
    await expect(page.getByRole('button', { name: 'Stop' })).toBeVisible({ timeout: 8_000 });
  } catch {
    const status = await page.locator('.status').textContent();
    const state = await page.evaluate(() => (window as unknown as { __audioState?: string }).__audioState);
    throw new Error(`engine did not start; status: ${status}; audio: ${state}`);
  }
}

/** Meter level (0..1) of a section, read from the CSS the page renders. */
async function meter(page: Page, section: string): Promise<number> {
  const selector = section === 'master' ? 'header .meter i' : `section:has(h2:text-is("${section}")) h2 .meter i`;
  const value = await page.locator(selector).evaluate((el) => (el as HTMLElement).style.getPropertyValue('--level'));
  return Number(value || 0);
}

async function setSlider(page: Page, section: string, label: string, normalized: number): Promise<void> {
  await page
    .locator(`section:has(h2:text-is("${section}")) label.control:has(span:text-is("${label}")) input`)
    .evaluate((el, v) => {
      const input = el as HTMLInputElement;
      input.value = String(v);
      input.dispatchEvent(new Event('input'));
    }, normalized);
}

test('boots the engine, plays, meters move, and params are heard', async ({ page }) => {
  const errors: string[] = [];
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  page.on('pageerror', (e) => errors.push(e.message));

  await fresh(page);
  await play(page);
  await expect(page.locator('.status')).toContainText('kHz');

  // Sound reaches the master bus, and the playhead walks the grid.
  await expect.poll(() => meter(page, 'master'), { timeout: 5_000 }).toBeGreaterThan(0.5);
  const steps = new Set<number>();
  for (let i = 0; i < 10; i++) {
    steps.add(await page.locator('section:has(h2:text-is("Drums"))').locator('.row').first().locator('.cell').evaluateAll((cells) => cells.findIndex((c) => c.classList.contains('now'))));
    await page.waitForTimeout(60);
  }
  expect(steps.size).toBeGreaterThan(2);

  // A param change is audible: drums level to zero silences the drum meter.
  await expect.poll(() => meter(page, 'Drums')).toBeGreaterThan(0.3);
  await setSlider(page, 'Drums', 'Level', 0);
  await expect.poll(() => meter(page, 'Drums'), { timeout: 3_000 }).toBe(0);

  await page.getByRole('button', { name: 'Stop' }).click();
  await expect(page.getByRole('button', { name: 'Play' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('edits persist across reloads, playing state does not', async ({ page }) => {
  await fresh(page);
  const kick = page.locator('section:has(h2:text-is("Drums"))').locator('.row').first().locator('.cell');
  await expect(kick.nth(2)).not.toHaveClass(/on/);
  await kick.nth(2).click();
  await saved(page);
  await play(page);
  await page.reload();
  await expect(page.locator('body[data-ready]')).toBeAttached();
  await expect(kick.nth(2)).toHaveClass(/on/);
  await expect(page.getByRole('button', { name: 'Play' })).toBeVisible();
  await expect(page.locator('.status')).toHaveText('click Play to start audio');
});

test('the grid fits the screen with comfortable touch targets', async ({ page }) => {
  await fresh(page);
  const width = page.viewportSize()?.width ?? 0;
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
  const cell = await page.locator('.cell').first().boundingBox();
  expect(cell?.height).toBeGreaterThanOrEqual(width < 640 ? 32 : 24);
  expect(cell?.width).toBeGreaterThanOrEqual(width < 640 ? 30 : 24);
});

test('the step editor sets chance, condition, ratchet and a sound lock', async ({ page }) => {
  await fresh(page);
  const kick = page.locator('section:has(h2:text-is("Drums"))').locator('.row').first().locator('.cell');
  await kick.nth(6).click({ button: 'right' });
  const editor = page.locator('.step-editor');
  await expect(editor).toContainText('Kick · step 7');
  await editor.locator('label:has(span:text-is("Ratchet")) select').selectOption('3');
  await editor.locator('label:has(span:text-is("Condition")) select').selectOption({ label: '1 of 2' });
  await editor.locator('.locks select').selectOption({ label: 'Kick Tune' });
  await expect(editor.locator('.lock')).toHaveCount(1);
  await editor.getByRole('button', { name: 'Done' }).click();
  await expect(kick.nth(6)).toHaveClass(/extra/);

  // The edit is in the saved song, in the engine's terms.
  await saved(page);
  expect((await storedSong(page)).tracks[0]!.patterns[0]![6]).toMatchObject({ ratchet: 3, condition: 21, locks: { kick_tune: 48 } });

  // And it plays.
  await play(page);
  await expect.poll(() => meter(page, 'master')).toBeGreaterThan(0.5);
});

test('patterns switch on the next loop and keep their own steps', async ({ page }) => {
  await fresh(page);
  const kick = page.locator('section:has(h2:text-is("Drums"))').locator('.row').first().locator('.cell');
  await page.getByRole('button', { name: '2', exact: true }).click();
  await expect(kick.nth(0)).not.toHaveClass(/on/); // pattern 2 starts empty
  await kick.nth(3).click();
  await page.getByRole('button', { name: '1', exact: true }).click();
  await expect(kick.nth(0)).toHaveClass(/on/);
  await expect(kick.nth(3)).not.toHaveClass(/on/);

  await play(page);
  await page.getByRole('button', { name: '2', exact: true }).click();
  await expect(page.locator('.pattern.queued')).toHaveText('2');
  // One loop at 122 BPM is under 8 s; then 2 is playing.
  await expect(page.locator('.pattern.playing')).toHaveText('2', { timeout: 10_000 });
});

test('undo and redo restore steps exactly, and the song survives a reload', async ({ page }) => {
  await fresh(page);
  const kick = page.locator('section:has(h2:text-is("Drums"))').locator('.row').first().locator('.cell');
  await kick.nth(1).click();
  await kick.nth(2).click();
  await expect(kick.nth(2)).toHaveClass(/on/);
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(kick.nth(2)).not.toHaveClass(/on/);
  await expect(kick.nth(1)).toHaveClass(/on/);
  await page.keyboard.press('ControlOrMeta+z');
  await expect(kick.nth(1)).not.toHaveClass(/on/);
  await page.keyboard.press('ControlOrMeta+Shift+z');
  await expect(kick.nth(1)).toHaveClass(/on/);
  await saved(page);
  await page.reload();
  await expect(page.locator('body[data-ready]')).toBeAttached();
  await expect(kick.nth(1)).toHaveClass(/on/);
  await expect(kick.nth(2)).not.toHaveClass(/on/);
});

test('song mode plays the arrangement', async ({ page }) => {
  await fresh(page);
  await page.getByRole('button', { name: 'Song', exact: true }).click();
  await page.getByRole('button', { name: '+ Add row' }).click();
  await page.getByRole('button', { name: '+ Add row' }).click();
  await page.locator('.arrangement li').nth(1).locator('select').selectOption('1');
  await expect(page.locator('.arrangement')).toContainText('8 bars');
  await play(page);
  await expect(page.locator('.arrangement li.now')).toHaveCount(1);
  await expect(page.locator('.arrangement li').first()).toHaveClass(/now/);
});

test('holding tape stop silences the whole mix; releasing brings it back', async ({ page }) => {
  await fresh(page);
  await play(page);
  await expect.poll(() => meter(page, 'master'), { timeout: 5_000 }).toBeGreaterThan(0.5);
  const tape = page.getByRole('button', { name: 'Tape', exact: true });
  await tape.dispatchEvent('pointerdown');
  // A one-beat stop at 122 BPM: silent (delay and reverb included) well within 3 s.
  await expect.poll(() => meter(page, 'master'), { timeout: 3_000 }).toBe(0);
  await tape.dispatchEvent('pointerup');
  await expect.poll(() => meter(page, 'master'), { timeout: 3_000 }).toBeGreaterThan(0.5);
  // The same gesture from the keyboard.
  await page.keyboard.down('h');
  await expect.poll(() => meter(page, 'master'), { timeout: 3_000 }).toBe(0);
  await page.keyboard.up('h');
  await expect.poll(() => meter(page, 'master'), { timeout: 3_000 }).toBeGreaterThan(0.5);
});

test('a mute lands on the next bar; solo silences the others', async ({ page }) => {
  await fresh(page);
  await play(page);
  await expect.poll(() => meter(page, 'Drums'), { timeout: 5_000 }).toBeGreaterThan(0.3);
  const mute = (name: string) => page.locator('.mutes button', { hasText: new RegExp(`^${name}$`) });
  for (const name of ['Kick', 'Snare', 'Clap', 'Hat', 'Open']) await mute(name).click();
  // Waiting for the bar, then silent (a bar at 122 BPM is under 2 s).
  await expect(mute('Kick')).toHaveClass(/queued/);
  await expect(mute('Kick')).not.toHaveClass(/queued/, { timeout: 3_000 });
  await expect.poll(() => meter(page, 'Drums'), { timeout: 3_000 }).toBe(0);
  // Shift unmutes at once; solo on Bass silences the drums again.
  for (const name of ['Kick', 'Snare', 'Clap', 'Hat', 'Open']) await mute(name).click({ modifiers: ['Shift'] });
  await expect.poll(() => meter(page, 'Drums'), { timeout: 3_000 }).toBeGreaterThan(0.3);
  await page.locator('.mutes button', { hasText: /^Solo$/ }).click();
  await mute('Bass').click({ modifiers: ['Shift'] });
  await expect.poll(() => meter(page, 'Drums'), { timeout: 3_000 }).toBe(0);
  await expect.poll(() => meter(page, 'Bass'), { timeout: 3_000 }).toBeGreaterThan(0.1);
});

test('scenes: save two sounds and morph between them', async ({ page }) => {
  await fresh(page);
  await play(page);
  await expect.poll(() => meter(page, 'Drums'), { timeout: 5_000 }).toBeGreaterThan(0.3);
  const scenes = page.locator('.scenes');
  await scenes.getByRole('button', { name: 'Save A' }).click();
  await setSlider(page, 'Drums', 'Level', 0);
  await scenes.getByRole('button', { name: 'Save B' }).click();
  await setSlider(page, 'Drums', 'Level', 0.8);
  const fade = async (x: number) =>
    scenes.locator('input.crossfade').evaluate((el, v) => {
      const input = el as HTMLInputElement;
      input.value = String(v);
      input.dispatchEvent(new Event('input'));
    }, x);
  await fade(1); // scene B: drums silent
  await expect.poll(() => meter(page, 'Drums'), { timeout: 3_000 }).toBe(0);
  await fade(0); // scene A: drums back
  await expect.poll(() => meter(page, 'Drums'), { timeout: 3_000 }).toBeGreaterThan(0.3);
  // Scenes are part of the song: they survive a reload.
  await saved(page);
  const stored = (await storedSong(page)) as unknown as { scenes: { params: Record<string, unknown> }[] };
  expect(Object.keys(stored.scenes[1]!.params).length).toBeGreaterThan(0);
});

test('a step edit survives switching songs before autosave', async ({ page }) => {
  await fresh(page);
  await page.getByRole('button', { name: 'New', exact: true }).click();
  const picker = page.locator('.songs select');
  await expect(picker.locator('option')).toHaveCount(2);
  await expect(picker.locator('option:checked')).toHaveText('Song 2');
  await page.evaluate(() => {
    const kick = document.querySelectorAll<HTMLButtonElement>('.grid .row .cell')[2]!;
    const select = document.querySelector<HTMLSelectElement>('.songs select')!;
    kick.click();
    select.selectedIndex = 1;
    select.dispatchEvent(new Event('change'));
  });
  await expect(picker.locator('option:checked')).toHaveText('Demo');
  await picker.selectOption({ label: 'Song 2' });
  const kick = page.locator('.grid .row').first().locator('.cell').nth(2);
  await expect(kick).toHaveClass(/on/);
  await saved(page);
  await page.reload();
  await expect(kick).toHaveClass(/on/);
});

test('an immediate reversal supersedes a queued mute', async ({ page }) => {
  await fresh(page);
  await play(page);
  const bass = page.locator('.mutes button', { hasText: /^Bass$/ });
  // Queue and reverse Bass in one task, then use a Lead mute queued for the
  // same bar to observe the boundary from the engine's playhead telemetry.
  await bass.evaluate((button) => {
    const track = (name: string) => Array.from(document.querySelectorAll<HTMLButtonElement>('.mutes button'))
      .find((button) => button.textContent === name)!;
    (button as HTMLButtonElement).click();
    const queued = track('Bass');
    if (!queued.classList.contains('queued')) throw new Error('Bass mute did not queue');
    queued.dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: true }));
    track('Lead').click();
    if (!track('Lead').classList.contains('queued')) throw new Error('Lead mute did not queue');
  });
  await expect(bass).not.toHaveClass(/queued|silenced/);
  const lead = page.locator('.mutes button', { hasText: /^Lead$/ });
  await expect(lead).not.toHaveClass(/queued/, { timeout: 5_000 });
  await expect(lead).toHaveClass(/silenced/);
  // Sample the meter over multiple notes to allow for envelope gaps.
  const control = page.locator('section:has(h2:text-is("Bass")) h2 .meter i');
  const peak = await control.evaluate(async (element) => {
    let peak = 0;
    for (let i = 0; i < 50; i++) {
      peak = Math.max(peak, Number((element as HTMLElement).style.getPropertyValue('--level')));
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    return peak;
  });
  expect(peak).toBeGreaterThan(0.1);
});
