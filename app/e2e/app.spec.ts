import { expect, type Page, test } from '@playwright/test';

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

  await page.goto('/');
  await page.evaluate(() => localStorage.clear());
  await page.reload();
  await play(page);
  await expect(page.locator('.status')).toContainText('kHz');

  // Sound reaches the master bus, and the playhead walks the grid.
  await expect.poll(() => meter(page, 'master'), { timeout: 5_000 }).toBeGreaterThan(0.5);
  const steps = new Set<number>();
  for (let i = 0; i < 10; i++) {
    steps.add(await page.locator('section').first().locator('.row').first().locator('.cell').evaluateAll((cells) => cells.findIndex((c) => c.classList.contains('now'))));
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
  await page.goto('/');
  await page.evaluate(() => localStorage.clear());
  await page.reload();
  const kick = page.locator('section').first().locator('.row').first().locator('.cell');
  await expect(kick.nth(2)).not.toHaveClass(/on/);
  await kick.nth(2).click();
  await play(page);
  await page.reload();
  await expect(kick.nth(2)).toHaveClass(/on/);
  await expect(page.getByRole('button', { name: 'Play' })).toBeVisible();
  await expect(page.locator('.status')).toHaveText('click Play to start audio');
});

test('the grid fits the screen with comfortable touch targets', async ({ page }) => {
  await page.goto('/');
  const width = page.viewportSize()?.width ?? 0;
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
  const cell = await page.locator('.cell').first().boundingBox();
  expect(cell?.height).toBeGreaterThanOrEqual(width < 640 ? 32 : 24);
  expect(cell?.width).toBeGreaterThanOrEqual(width < 640 ? 30 : 24);
});

test('the step editor sets chance, condition, ratchet and a sound lock', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => localStorage.clear());
  await page.reload();
  const kick = page.locator('section').first().locator('.row').first().locator('.cell');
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
  const saved = await page.evaluate(() => JSON.parse(localStorage.getItem('confu.song.v2')!).tracks[0].patterns[0][6]);
  expect(saved).toMatchObject({ ratchet: 3, condition: 21, locks: { kick_tune: 48 } });

  // And it plays.
  await play(page);
  await expect.poll(() => meter(page, 'master')).toBeGreaterThan(0.5);
});

test('patterns switch on the next loop and keep their own steps', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => localStorage.clear());
  await page.reload();
  const kick = page.locator('section').first().locator('.row').first().locator('.cell');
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
