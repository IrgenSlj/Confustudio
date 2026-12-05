import { expect, test, type Page } from '@playwright/test';

const instrumentPanel = (page: Page) => page.getByRole('region', { name: 'Instrument', exact: true });
const faceDialog = (page: Page, name: string) => page.getByRole('dialog', { name: new RegExp(`^${name} `, 'i') });

async function addFace(page: Page, name: string) {
  await page.goto('/');
  await page.getByRole('button', { name: 'Add track', exact: true }).click();
  await instrumentPanel(page).getByRole('button', { name, exact: true }).click();
  await instrumentPanel(page).getByRole('button', { name: 'Open synth face' }).click();
  const face = faceDialog(page, name);
  await expect(face).toBeVisible();
  return face;
}

test('Acid saves a base sound and a separate sequence lock', async ({ page, hasTouch }) => {
  const face = await addFace(page, 'AcidLove');
  await face.getByRole('button', { name: 'Filter', exact: true }).click();
  const cutoff = face.getByRole('slider', { name: 'Cutoff', exact: true });
  await cutoff.press('End');
  await expect(cutoff).toHaveAttribute('aria-valuenow', '100');
  const step = face.getByRole('button', { name: 'Lock step 1', exact: true });
  if (hasTouch) await step.tap(); else await step.click();
  await cutoff.press('Home');
  await expect(cutoff).toHaveAttribute('aria-valuenow', '0');
  await expect(face.getByRole('button', { name: 'Lock step 1', exact: true })).toHaveClass(/has-lock/);
  await face.getByRole('button', { name: 'Done' }).click();
  await expect(cutoff).toHaveAttribute('aria-valuenow', '100');
  await face.getByRole('button', { name: 'Accent', exact: true }).click();
  const accent = face.getByRole('switch', { name: 'Accent Note', exact: true });
  await expect(face.getByRole('figure', { name: 'Envelope preview' }).locator('.cx-preview-trace')).toBeVisible();
  await accent.click();
  await expect(accent).toBeChecked();
  await step.click();
  await expect(accent).not.toBeChecked();
  await accent.click();
  await expect(accent).toBeChecked();
  await face.getByRole('button', { name: 'Done' }).click();
  await page.keyboard.press('Escape');
  await expect(face).toHaveCount(0);
  const trigger = instrumentPanel(page).getByRole('button', { name: 'Open synth face' });
  await expect(trigger).toBeFocused();
  const closePanel = instrumentPanel(page).getByRole('button', { name: 'Close panel' });
  if (await closePanel.count()) await closePanel.click();
  await page.getByRole('navigation', { name: 'Gear' }).getByRole('button', { name: 'Song', exact: true }).click();
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await page.getByRole('region', { name: 'Tracks', exact: true }).getByRole('button', { name: 'Acid', exact: true }).click();
  if (!await trigger.isVisible()) {
    await page.getByRole('button', { name: 'Browse instruments and sounds' }).click();
    await instrumentPanel(page).getByRole('button', { name: 'Cancel' }).click();
  }
  await trigger.click();
  await face.getByRole('button', { name: 'Filter', exact: true }).click();
  await expect(cutoff).toHaveAttribute('aria-valuenow', '100');
  await face.getByRole('button', { name: 'Lock step 1', exact: true }).click();
  await expect(cutoff).toHaveAttribute('aria-valuenow', '0');
  await face.getByRole('combobox', { name: 'Remove a step lock' }).selectOption({ label: 'Cutoff' });
  await expect(cutoff).toHaveAttribute('aria-valuenow', '100');
  await face.getByRole('button', { name: 'Voice', exact: true }).click();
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
      await face.getByRole('navigation', { name: 'Signal flow' }).getByRole('button', { name: section, exact: true }).click();
      const panel = face.getByRole('region', { name: section, exact: true });
      const control = panel.getByRole('slider', { name: param, exact: true });
      await expect(control).toBeVisible();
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
  await page.goto('/');
  await page.getByRole('button', { name: 'Add track', exact: true }).click();
  const picker = instrumentPanel(page).getByRole('button', { name: 'Piano', exact: true });
  if (hasTouch) await picker.tap(); else await picker.click();
  const trigger = instrumentPanel(page).getByRole('button', { name: 'Open piano controls' });
  await trigger.click();
  const face = faceDialog(page, 'Piano');
  const felt = face.getByRole('slider', { name: 'Felt Hardness', exact: true });
  await expect(felt).toBeVisible();
  await felt.press('End');
  await expect(felt).toHaveAttribute('aria-valuenow', '100');
  const audition = face.getByRole('button', { name: 'Audition note', exact: true });
  if (hasTouch) await audition.tap(); else await audition.click();
  await expect(audition).toBeEnabled();
  await face.getByRole('navigation', { name: 'Signal flow' }).getByRole('button', { name: 'Pedal' }).click();
  const pedal = face.getByRole('button', { name: 'Sustain Pedal: Down', exact: true });
  if (hasTouch) await pedal.tap(); else await pedal.click();
  await expect(pedal).toHaveAttribute('aria-pressed', 'true');
  await face.getByRole('button', { name: 'Lock step 1', exact: true }).click();
  await face.getByRole('button', { name: 'Sustain Pedal: Up', exact: true }).click();
  await expect(face.getByRole('button', { name: 'Lock step 1', exact: true })).toHaveClass(/has-lock/);
  await face.getByRole('button', { name: 'Done' }).click();
  await expect(pedal).toHaveAttribute('aria-pressed', 'true');
  await face.getByRole('button', { name: 'Play', exact: true }).click();
  await expect(face.getByRole('button', { name: 'Pause', exact: true })).toBeVisible();
  await expect(face.locator('.cf-face-steps .is-playing')).toHaveCount(1);
  await face.getByRole('button', { name: 'Pause', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect(trigger).toBeFocused();
  const closePanel = instrumentPanel(page).getByRole('button', { name: 'Close panel' });
  if (await closePanel.count()) await closePanel.click();
  await page.getByRole('navigation', { name: 'Gear' }).getByRole('button', { name: 'Song', exact: true }).click();
  await expect(page.locator('.cx-song-tools output')).toHaveText('saved');
  await page.reload();
  await page.getByRole('region', { name: 'Tracks', exact: true }).getByRole('button', { name: 'Piano', exact: true }).click();
  if (!await trigger.isVisible()) {
    await page.getByRole('button', { name: 'Browse instruments and sounds' }).click();
    await instrumentPanel(page).getByRole('button', { name: 'Cancel' }).click();
  }
  await trigger.click();
  await expect(felt).toHaveAttribute('aria-valuenow', '100');
});
