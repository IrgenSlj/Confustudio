import { expect, test, type Page } from '@playwright/test';

const instrumentPanel = (page: Page) => page.getByRole('region', { name: 'Instrument', exact: true });
const faceRegion = (page: Page, name: string) => instrumentPanel(page).getByRole('region', { name: new RegExp(`^${name} `, 'i') });

async function addFace(page: Page, name: string) {
  await page.goto('/');
  await page.getByRole('button', { name: 'Add track', exact: true }).click();
  await instrumentPanel(page).getByRole('button', { name, exact: true }).click();
  const face = faceRegion(page, name);
  await expect(face.getByRole('heading', { level: 2 })).toBeVisible();
  await expect(page.getByRole('dialog', { name: new RegExp(`^${name} `, 'i') })).toHaveCount(0);
  await expect(instrumentPanel(page).getByRole('button', { name: 'Open synth face', exact: true })).toHaveCount(0);
  return face;
}

async function closeDrawer(page: Page) {
  const close = instrumentPanel(page).getByRole('button', { name: 'Close panel' });
  if (await close.count()) await close.click();
}

async function editFirstStep(page: Page) {
  await closeDrawer(page);
  await page.getByRole('navigation', { name: 'Gear' }).getByRole('button', { name: 'Seq', exact: true }).click();
  await page.getByRole('button', { name: /^Step 1,/ }).press('Shift+Enter');
  if (!await instrumentPanel(page).count()) await page.getByRole('button', { name: 'Instrument controls' }).click();
  await expect(instrumentPanel(page).getByRole('status', { name: '' }).filter({ hasText: 'Editing step 1 locks' })).toBeVisible();
}

async function reloadFace(page: Page, name: string, track: string) {
  await closeDrawer(page);
  await page.getByRole('navigation', { name: 'Gear' }).getByRole('button', { name: 'Project', exact: true }).click();
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await page.getByRole('region', { name: 'Tracks', exact: true }).getByRole('button', { name: track, exact: true }).click();
  if (!await faceRegion(page, name).count()) {
    await page.getByRole('button', { name: 'Instrument controls', exact: true }).click();
  }
  await expect(faceRegion(page, name)).toBeVisible();
}

test('Acid saves a base sound and a separate sequence lock', async ({ page, hasTouch }) => {
  const face = await addFace(page, 'AcidLove');
  const circuit = face.getByRole('button', { name: 'Voicing: Circuit' });
  const original = face.getByRole('button', { name: 'Voicing: Original' });
  await expect(circuit).toHaveAttribute('aria-pressed', 'true');
  if (hasTouch) await original.tap(); else await original.click();
  await expect(original).toHaveAttribute('aria-pressed', 'true');
  const cutoff = face.getByRole('slider', { name: 'Cutoff', exact: true });
  await cutoff.press('End');
  await expect(cutoff).toHaveAttribute('aria-valuenow', '100');
  await editFirstStep(page);
  await cutoff.press('Home');
  await expect(cutoff).toHaveAttribute('aria-valuenow', '0');
  await expect(face.getByRole('combobox', { name: 'Remove a step lock' })).toBeVisible();
  await face.getByRole('button', { name: 'Done' }).click();
  await expect(cutoff).toHaveAttribute('aria-valuenow', '100');
  const accent = face.getByRole('switch', { name: 'Accent Note', exact: true });
  await accent.scrollIntoViewIfNeeded();
  await expect(face.getByRole('figure', { name: 'Envelope preview' })).toHaveCount(0);
  await accent.click();
  await expect(accent).toBeChecked();
  await editFirstStep(page);
  await expect(accent).not.toBeChecked();
  await accent.click();
  await expect(accent).toBeChecked();
  await face.getByRole('button', { name: 'Done' }).click();
  await reloadFace(page, 'AcidLove', 'Acid');
  await expect(original).toHaveAttribute('aria-pressed', 'true');
  await expect(cutoff).toHaveAttribute('aria-valuenow', '100');
  await editFirstStep(page);
  await expect(cutoff).toHaveAttribute('aria-valuenow', '0');
  await face.getByRole('combobox', { name: 'Remove a step lock' }).selectOption({ label: 'Cutoff' });
  await expect(cutoff).toHaveAttribute('aria-valuenow', '100');
  const waveform = face.getByRole('group', { name: 'Waveform', exact: true });
  const choices = waveform.getByRole('button');
  const unselected = waveform.locator('button[aria-pressed="false"]');
  const label = (await unselected.getAttribute('aria-label'))!;
  if (hasTouch) await unselected.tap(); else await unselected.click();
  await expect(choices.filter({ hasText: label.split(': ')[1]! })).toHaveAttribute('aria-pressed', 'true');
  await face.getByRole('combobox', { name: 'Remove a step lock' }).selectOption({ label: 'Waveform' });
  await expect(waveform.getByRole('button', { name: label })).toHaveAttribute('aria-pressed', 'false');
});

for (const synth of [
  { name: 'MonoCeros', sections: [['Controllers', 'Glide'], ['Oscillators', 'Osc 2 Tune'], ['Mixer', 'Loop'], ['Filter', 'Emphasis'],
    ['Loudness', 'Amp Decay'], ['Output', 'Level'], ['Strip', 'Bend']] },
  { name: 'PolyPragmon', sections: [['LFO', 'LFO Rate'], ['Oscillator', 'Sub'], ['High-pass', 'High-pass'], ['Filter', 'Cutoff'],
    ['Amp', 'Amp Level'], ['Envelope', 'Release'], ['Voice', 'Detune'], ['Arpeggio', 'Arpeggio'], ['Chorus', 'Chorus'],
    ['Bender', 'Bend'], ['Output', 'Level']] },
]) {
  test(`${synth.name} exposes each section and edits Bend on its face`, async ({ page }) => {
    const face = await addFace(page, synth.name);
    for (const [section, param] of synth.sections) {
      const panel = face.getByRole('region', { name: section, exact: true });
      const control = panel.getByRole('slider', { name: param, exact: true });
      await control.scrollIntoViewIfNeeded();
      await expect(control).toBeInViewport();
      if (section === 'Chorus') {
        await expect(panel.getByRole('figure', { name: 'Chorus delay preview' }).locator('.cx-preview-trace')).toHaveCount(2);
      }
      if (param === 'Bend') {
        await control.press('End');
        await expect(control).toHaveAttribute('aria-valuenow', '100');
      }
    }
  });
}


test('Piano plays and preserves its touch controls', async ({ page, hasTouch }) => {
  if (hasTouch) await page.setViewportSize({ width: 375, height: 812 });
  const face = await addFace(page, 'Piano');
  const bridge = face.getByRole('slider', { name: 'Bridge Coupling' });
  await expect(bridge).toHaveAttribute('aria-valuenow', '0');
  await bridge.press('End');
  await expect(bridge).toHaveAttribute('aria-valuenow', '100');
  const felt = face.getByRole('slider', { name: 'Felt Hardness', exact: true });
  await expect(felt).toBeVisible();
  await felt.press('End');
  await expect(felt).toHaveAttribute('aria-valuenow', '100');
  // The panel header's track cap auditions the instrument.
  const audition = page.getByRole('region', { name: 'Instrument', exact: true }).getByRole('button', { name: /^Audition track / });
  if (hasTouch) await audition.tap(); else await audition.click();
  await expect(audition).toBeEnabled();
  const pedal = face.getByRole('button', { name: 'Sustain Pedal: Down', exact: true });
  if (hasTouch) await pedal.tap(); else await pedal.click();
  await expect(pedal).toHaveAttribute('aria-pressed', 'true');
  await editFirstStep(page);
  await face.getByRole('button', { name: 'Sustain Pedal: Up', exact: true }).click();
  await expect(face.getByRole('combobox', { name: 'Remove a step lock' })).toBeVisible();
  await face.getByRole('button', { name: 'Done' }).click();
  await expect(pedal).toHaveAttribute('aria-pressed', 'true');
  await expect(face.getByRole('button', { name: 'Play instrument pattern' })).toHaveCount(0);
  await closeDrawer(page);
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
  await reloadFace(page, 'Piano', 'Piano');
  await expect(bridge).toHaveAttribute('aria-valuenow', '100');
  await expect(felt).toHaveAttribute('aria-valuenow', '100');
});


test('a landscape touch viewport keeps instrument controls unscaled', async ({ page, hasTouch }) => {
  test.skip(!hasTouch, 'touch sizing applies to coarse pointer layouts');
  await page.setViewportSize({ width: 1180, height: 820 });
  const face = await addFace(page, 'PolyPragmon');
  const drawer = page.getByRole('dialog', { name: 'Instrument drawer', exact: true });
  await expect(drawer.getByRole('heading', { name: /PolyPragmon/ })).toBeVisible();
  const fader = face.getByRole('slider', { name: 'Release', exact: true });
  await fader.scrollIntoViewIfNeeded();
  expect((await fader.boundingBox())!.width).toBeGreaterThanOrEqual(44);
  expect((await fader.boundingBox())!.height).toBeGreaterThanOrEqual(185);
  const close = drawer.getByRole('button', { name: 'Close panel' });
  await expect(close).toBeInViewport();
  await close.tap();
  await expect(drawer).toHaveCount(0);
});

test('a synth face keeps the section order the player drags', async ({ page }) => {
  const face = await addFace(page, 'AcidLove');
  const order = () => face.locator('.cf-face-panel').evaluateAll((nodes) => nodes.map((node) => node.getAttribute('aria-label')));
  await expect.poll(order).toEqual(['Voice', 'Filter', 'Accent', 'Output']);
  await face.getByRole('button', { name: 'Move the Filter section' }).press('Alt+ArrowUp');
  await expect.poll(order).toEqual(['Filter', 'Voice', 'Accent', 'Output']);
  await expect(face.getByRole('button', { name: 'Move the Filter section' })).toBeFocused();
  const grip = face.getByRole('button', { name: 'Move the Output section' });
  await grip.scrollIntoViewIfNeeded();
  await face.getByRole('region', { name: 'Voice', exact: true }).scrollIntoViewIfNeeded();
  const target = (await face.getByRole('region', { name: 'Voice', exact: true }).boundingBox())!;
  const start = (await grip.boundingBox())!;
  await page.mouse.move(start.x + start.width / 2, start.y + start.height / 2);
  await page.mouse.down();
  await page.mouse.move(start.x + start.width / 2, target.y + 10, { steps: 6 });
  await page.mouse.up();
  await expect.poll(order).toEqual(['Filter', 'Output', 'Voice', 'Accent']);
  await reloadFace(page, 'AcidLove', 'Acid');
  await expect.poll(order).toEqual(['Filter', 'Output', 'Voice', 'Accent']);
});
