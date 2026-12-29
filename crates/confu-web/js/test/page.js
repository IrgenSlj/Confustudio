// What the browser journeys ask of the page and do to it (browser.js).

/** The least peak that is sound. */
export const SOUND = 0.01;

/** The peak the ear calls silence (-60 dB). */
export const SILENCE = 0.001;

/** The peak the speakers got in the last block. */
export const HEARD = `(() => {
  const ear = globalThis.__ear;
  if (!ear) return 0;
  const block = new Float32Array(ear.fftSize);
  ear.getFloatTimeDomainData(block);
  return block.reduce((peak, x) => Math.max(peak, Math.abs(x)), 0);
})()`;

export const RUNNING = `document.getElementById('engine').textContent !== ''`;
export const PLAYING = `document.getElementById('state').textContent.startsWith('Playing')`;
export const STOPPED = `document.getElementById('state').textContent.startsWith('Stopped')`;
export const UNHURT = `document.getElementById('told').textContent === ''`;

/** The canvas's box, which frames the device. */
export const FRAME = `(() => { const r = document.getElementById('ui').getBoundingClientRect(); return r.width + 'x' + r.height; })()`;

/** Opens the page, starts the audio with a press, and plays: the sound
 * reaches the speakers, and the device's frame holds still. */
export async function boot(page, url) {
  // The page before this one never passes for it.
  await page.eval('globalThis.__left = true');
  await page.go(url);
  await page.until(`!globalThis.__left && ${RUNNING}`, 'the engine starts behind the interface, with no window to press', 10_000);
  const frame = await page.eval(FRAME);
  // The first key both starts the audio and plays.
  await page.key('Space', ' ');
  await page.until(PLAYING, 'Space plays');
  await page.until(`${HEARD} > ${SOUND}`, 'the song reaches the speakers');
  // The longer line under the device never moves it.
  await page.until(`/Load \\d/.test(document.getElementById('state').textContent)`, 'the status reads the load');
  await page.until(`!!document.querySelector('#mirror [aria-label="All the status"]')`, 'the status opens from the screen');
  const playing = await page.eval(FRAME);
  if (playing !== frame) throw new Error(`the device's frame moved from ${frame} to ${playing} when the song played`);
}

/** The names of the controls the mirror holds, in Tab order. */
export const NAMES = `[...document.querySelectorAll('#mirror *')].filter((el) => el.tabIndex === 0).map((el) => el.getAttribute('aria-label') ?? el.textContent)`;

/** Presses the mirrored control named `name`, as a screen reader does. */
export const press = (page, name) => page.did(`press ${name}`).then(() => page.eval(`(() => {
  const named = [...document.querySelectorAll('#mirror *')].find((el) => (el.getAttribute('aria-label') ?? el.textContent) === ${JSON.stringify(name)});
  named?.click();
  return !!named;
})()`));

/** Waits until the mirror holds `name`, or no longer holds it. */
export const holds = (page, name, held, what) => page.until(`${NAMES}.includes(${JSON.stringify(name)}) === ${held}`, what);

/** How many steps of the first track are on, as the mirror of `frame` says
 * it. */
export const steps = (frame = 'globalThis') => `[...${frame}.document.querySelectorAll('#mirror *')].map((el) => el.getAttribute('aria-label') ?? el.textContent).find((name) => /^\\d+\\/\\d+ steps$/.test(name))`;
