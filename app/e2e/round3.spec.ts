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
