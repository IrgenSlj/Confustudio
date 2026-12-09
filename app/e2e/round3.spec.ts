// Round 3 UI notes (docs/UI-NOTES-2026-12-08.md, U19-U31).
import { expect, type Page, test } from '@playwright/test';

function gear(page: Page) {
  return page.getByRole('navigation', { name: 'Gear' });
}

function panel(page: Page, name: string) {
  return page.getByRole('region', { name, exact: true });
}

function pad(page: Page, number: number) {
  return page.getByRole('button', { name: new RegExp(`^Step ${number},`) });
}

async function openArea(page: Page, name: string) {
  const button = gear(page).getByRole('button', { name, exact: true });
  if (await button.getAttribute('aria-pressed') !== 'true') await button.click();
}

test('return knobs match the pan knobs and every fader readout stays on one line', async ({ page }) => {
  await page.goto('/');
  await openArea(page, 'Mixer');
  const mixer = panel(page, 'Mixer channels').locator('xpath=..');
  const size = (selector: string) => page.locator(selector).first().evaluate((el) => el.getBoundingClientRect().width);
  const pan = await size('.cx-ch-pan .cf-knob-body');
  expect(Math.abs(await size('.cx-ch-bus .cf-knob-body') - pan)).toBeLessThan(1);
  await expect(mixer).toBeVisible();
  // U31: one line each, at any width (-10.5 dB on a track, +12.0 dB on the master).
  const lines = await page.locator('.cx-strip-ch .cf-fader .cf-legend-block .value-11').evaluateAll((els) =>
    els.map((el) => {
      const range = document.createRange();
      range.selectNodeContents(el);
      const tops = new Set([...range.getClientRects()].map((r) => Math.round(r.top)));
      return { text: el.textContent ?? '', lines: tops.size };
    }));
  expect(lines.length).toBeGreaterThan(5);
  for (const line of lines) expect(line.lines, line.text).toBe(1);
});

test('the performance strip sits centred above the pads and the function column has its own panel', async ({ page }) => {
  await page.setViewportSize({ width: 412, height: 915 });
  await page.goto('/');
  const r = (selector: string) => page.locator(selector).first().boundingBox().then((b) => b!);
  const [screenBox, strip, middle] = await Promise.all([r('.cx-screen'), r('.cx-under'), r('.cx-middle')]);
  // U29: equal chassis above and below the strip.
  expect(Math.abs((strip.y - (screenBox.y + screenBox.height)) - (middle.y - (strip.y + strip.height)))).toBeLessThan(2);
  // U30: one darker panel behind the four function pads, beside the 4x4 pads.
  const column = page.getByRole('group', { name: 'Pad functions' });
  const panelBox = (await column.boundingBox())!;
  const pads = await column.getByRole('button').all();
  for (const fn of pads) {
    const b = (await fn.boundingBox())!;
    expect(b.x).toBeGreaterThanOrEqual(panelBox.x - 1);
    expect(b.x + b.width).toBeLessThanOrEqual(panelBox.x + panelBox.width + 1);
  }
  const step = (await pad(page, 4).boundingBox())!;
  expect(step.x + step.width).toBeLessThan(panelBox.x);
  expect(await column.evaluate((el) => getComputedStyle(el).backgroundColor)).not.toBe('rgba(0, 0, 0, 0)');
});

test('the instrument picker is two columns of square tiles with the owner artwork and a drum choice', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Add track', exact: true }).click();
  const picker = panel(page, 'Instrument').getByRole('region', { name: 'Machine picker' });
  const names = ['Sampler', 'Piano', 'Kick – Clap', 'PolyPragmon', 'MonoCeros', 'AcidLove', 'MIDI', 'Return track', 'Import instrument or track'];
  const tiles = picker.locator('.cx-machine-tile');
  await expect(tiles).toHaveCount(names.length);
  for (const [index, name] of names.entries()) await expect(tiles.nth(index)).toHaveAccessibleName(name);
  const [a, b, c] = await Promise.all([0, 1, 2].map((i) => tiles.nth(i).boundingBox().then((box) => box!)));
  expect(Math.abs(a!.y - b!.y)).toBeLessThan(1);
  expect(c!.y).toBeGreaterThan(a!.y + a!.height - 1);
  const art = (await tiles.nth(1).locator('.cf-pedal-card-art').boundingBox())!;
  expect(Math.abs(art.width - art.height)).toBeLessThan(2);
  for (const name of ['Piano', 'PolyPragmon', 'MonoCeros', 'AcidLove']) {
    await expect(picker.getByRole('button', { name, exact: true }).locator('img')).toHaveAttribute('src', /\.webp/);
  }
  await expect(picker.getByRole('button', { name: 'MIDI', exact: true })).toBeDisabled();
  await picker.getByRole('button', { name: 'Kick – Clap', exact: true }).click();
  await expect(picker.getByRole('group', { name: 'Drum voices' }).getByRole('button')).toHaveText(['Kick', 'Snare', 'Hat', 'Open', 'Clap', 'Back']);
  await picker.getByRole('button', { name: 'Back', exact: true }).click();
  await picker.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(picker).toHaveCount(0);
});

test('a track exported from its instrument panel imports as a new track with its sound and its face art', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Add track', exact: true }).click();
  const instrument = panel(page, 'Instrument');
  await instrument.getByRole('button', { name: 'MonoCeros', exact: true }).click();
  await expect(instrument.locator('.cf-face-header .cf-face-art img')).toHaveAttribute('src', /\.webp/);
  const [download] = await Promise.all([
    page.waitForEvent('download', { timeout: 5000 }),
    instrument.getByRole('button', { name: 'Export track', exact: true }).click(),
  ]);
  const file = JSON.parse(await (await import('node:fs/promises')).readFile((await download.path())!, 'utf8'));
  expect(file).toMatchObject({ format: 'confustudio-track', version: 1, module: 'confu.mono', machine: { kind: 'melodic' } });
  // On a phone the open panel covers the track keys.
  if (await instrument.getByRole('button', { name: 'Close panel' }).isVisible()) await instrument.getByRole('button', { name: 'Close panel' }).click();
  await page.getByRole('button', { name: 'Add track', exact: true }).click();
  await instrument.getByLabel('Track file').setInputFiles({ name: 'rhino.json', mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify({ ...file, name: 'Rhino', params: { glide: 0.5 } })) });
  await expect(instrument.getByRole('textbox', { name: 'Track name' })).toHaveValue('Rhino');
  await expect(instrument.locator('.cf-face-header .cf-face-art img')).toHaveAttribute('src', /\.webp/);
});
