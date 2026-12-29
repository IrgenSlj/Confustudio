// The page half of `studio.wave-sync`: what the screen draws of the engine
// waits for the speaker. The other half, each deck's wave, is
// `studio_wave_sync` in crates/confu-app/tests/app/deck.rs.

import { boot } from './page.js';

/** How far behind the engine the speaker is, as a wireless one. */
const BEHIND = 0.15;
/** Milliseconds a report may be drawn off its sound, either way, as a frame
 * bears the time it was asked for: half of them within 14 here, and 57 on
 * CI's runner, which draws in software. */
const OFF = 100;

/** Plays through a speaker `BEHIND` and times each report the interface
 * takes against the moment its sound leaves. */
export async function heard(page, url) {
  // Few pixels: a browser that draws in software keeps up too.
  await page.send('Emulation.setDeviceMetricsOverride', { width: 1180, height: 820, deviceScaleFactor: 0.5, mobile: false });
  await boot(page, url);
  const late = await page.eval(`(async () => {
    const from = (name) => import(new URL(name, document.baseURI).href);
    const [{ Audio }, { Interface }] = [await from('host.js'), await from('ui.js')];
    const wrap = (on, name, by) => {
      const own = on[name];
      on[name] = function (...given) { return by.call(this, own, ...given); };
      return () => { on[name] = own; };
    };
    const leaves = new WeakMap();
    const late = [];
    let taken;
    const undo = [
      wrap(AudioContext.prototype, 'getOutputTimestamp', function (own) {
        const { contextTime, performanceTime } = own.call(this);
        return { contextTime: contextTime - ${BEHIND}, performanceTime };
      }),
      wrap(Audio.prototype, 'hear', function (own, bytes, frame) {
        const { contextTime, performanceTime } = this.context.getOutputTimestamp();
        leaves.set(bytes, performanceTime + (frame / this.context.sampleRate - contextTime) * 1000);
        return own.call(this, bytes, frame);
      }),
      wrap(Interface.prototype, 'status', function (own, bytes) {
        taken = leaves.get(bytes);
        return own.call(this, bytes);
      }),
      wrap(Interface.prototype, 'reports', function (own) {
        if (taken !== undefined) late.push(this.time - taken);
        taken = undefined;
        return own.call(this);
      }),
    ];
    await new Promise((done) => setTimeout(done, 2000));
    for (const back of undo) back();
    return late;
  })()`);
  // The first few were on their way when the speaker fell behind.
  const sorted = late.slice(5).sort((a, b) => a - b);
  const [first, middle] = [sorted[0], sorted[sorted.length >> 1]];
  if (sorted.length < 20) throw new Error(`the screen took ${late.length} reports as they were heard`);
  if (first < -OFF || middle > OFF) throw new Error(`reports are drawn ${first} ms, half of them ${middle} ms after their sound`);
  return `${sorted.length} reports, half of them within ${middle.toFixed(1)} ms of their sound`;
}
