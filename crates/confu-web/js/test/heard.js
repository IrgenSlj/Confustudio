// The page half of `studio.wave-sync`: what the screen draws of the engine
// waits for the speaker. The other half, each deck's wave, is
// `studio_wave_sync` in crates/confu-app/tests/app/deck.rs.

import { boot } from './page.js';

/** How far behind the engine the speaker is, as a wireless one, whatever this
 * machine plays through. */
const BEHIND = 0.15;
/** Milliseconds a report may reach the screen before its sound, or after a
 * bare timer for the same moment: half of what the speaker is behind. The
 * timer has the machine's own lateness, 2 here and 135 where all runs slower;
 * a frame takes only the newest of the reports that piled up, so there it may
 * well beat the timer. A frame's own time stamp would not do: it is as old as
 * the frame is slow. */
const OFF = (1000 * BEHIND) / 2;
/** Reports to time: the first few were on their way when the speaker fell behind. */
const [REPORTS, EARLY] = [40, 5];

/** Plays through a speaker `BEHIND` and times each report that a frame takes,
 * and a timer of our own, against the moment its sound leaves. */
export async function heard(page, url) {
  // Few pixels: a browser that draws in software keeps up too.
  await page.send('Emulation.setDeviceMetricsOverride', { width: 1180, height: 820, deviceScaleFactor: 0.5, mobile: false });
  await boot(page, url);
  const { late, own } = await page.eval(`(async () => {
    const from = (name) => import(new URL(name, document.baseURI).href);
    const [{ Audio }, { Interface }] = [await from('host.js'), await from('ui.js')];
    const wrap = (on, name, by) => {
      const own = on[name];
      on[name] = function (...given) { return by.call(this, own, ...given); };
      return () => { on[name] = own; };
    };
    const leaves = new WeakMap();
    const [late, timers] = [[], []];
    let taken;
    const undo = [
      wrap(AudioContext.prototype, 'getOutputTimestamp', function () {
        return { contextTime: this.currentTime - ${BEHIND}, performanceTime: performance.now() };
      }),
      wrap(Audio.prototype, 'hear', function (own, bytes, frame) {
        const { contextTime, performanceTime } = this.context.getOutputTimestamp();
        const wait = (frame / this.context.sampleRate - contextTime) * 1000;
        leaves.set(bytes, performanceTime + wait);
        setTimeout(() => timers.push(performance.now() - performanceTime - wait), wait);
        return own.call(this, bytes, frame);
      }),
      wrap(Interface.prototype, 'status', function (own, bytes) {
        taken = performance.now() - leaves.get(bytes);
        return own.call(this, bytes);
      }),
      wrap(Interface.prototype, 'reports', function (own) {
        if (taken !== undefined) late.push(taken);
        taken = undefined;
        return own.call(this);
      }),
    ];
    // A screen that draws slowly takes fewer of them a second.
    for (let n = 0; n < 300 && late.length < ${REPORTS}; n++) await new Promise((done) => setTimeout(done, 100));
    for (const back of undo) back();
    return { late, own: timers };
  })()`);
  if (late.length < REPORTS) throw new Error(`the screen took ${late.length} reports as they were heard`);
  const [reports, timers] = [late, own].map((times) => times.slice(EARLY).sort((a, b) => a - b)[(times.length - EARLY) >> 1]);
  const said = `half of the reports reach the screen ${reports.toFixed(1)} ms after their sound, of bare timers ${timers.toFixed(1)}`;
  if (!(reports > -OFF && reports < timers + OFF)) throw new Error(said);
  return said;
}
