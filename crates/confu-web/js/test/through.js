// studio.play-through in the browser: the way through a song in 7/8 that
// crates/confu-app/tests/app/play_through.rs goes without a window. Both
// begin with the same song and are held to the same one at the end, to the
// same hits, and to the same frames in the file.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { HEARD, PLAYING, SILENCE, STOPPED, boot, holds, press, steps } from './page.js';
import { asks, catchSong, choose, told } from './sampler.js';

const SHARED = new URL('../../../../tests/project/play-through.json', import.meta.url);
/** Frames in a sixteenth at 120 BPM and in two bars of 7/8, as an export has them. */
const RATE = 48_000;
const SIXTEENTH = 6_000;
const SONG = 28 * SIXTEENTH;
/** Takes tried until both hits land: a busy machine can be late itself. */
const TAKES = 6;

/** The steps that are on, from 0. */
const ON = `[...document.querySelectorAll('#mirror [aria-pressed="true"]')].map((el) => /^Step (\\d+)$/.exec(el.getAttribute('aria-label') ?? el.textContent)?.[1] - 1).filter((n) => n >= 0).join()`;

/** Every frame the speakers get, in blocks with the frame each begins at,
 * from an audio node of its own: an analyser's windows would overlap or
 * leave gaps. */
const TAPE = `(async () => {
  const code = \`registerProcessor('tape', class extends AudioWorkletProcessor {
    process([[left]]) { if (left) this.port.postMessage([currentFrame, left.slice()]); return true; }
  })\`;
  const { context } = __ear;
  await context.audioWorklet.addModule(URL.createObjectURL(new Blob([code], { type: 'text/javascript' })));
  globalThis.__tape = [];
  const tape = new AudioWorkletNode(context, 'tape', { numberOfOutputs: 0 });
  tape.port.onmessage = ({ data }) => __tape.push(data);
  __speaks.connect(tape);
})()`;

/** Where each hit of `sound` begins: the first frame over a tenth of the
 * loudest, after a tenth of a second under it. */
function onsets(sound, rate) {
  const loudest = sound.reduce((peak, x) => Math.max(peak, Math.abs(x)), 0);
  const found = [];
  let quiet = Infinity;
  sound.forEach((x, n) => {
    if (Math.abs(x) <= loudest / 10) return quiet++;
    if (quiet >= rate / 10) found.push(n);
    quiet = 0;
  });
  return found;
}

/** The left side of a stereo 24-bit WAV. */
function left(wav) {
  let at = 12;
  while (wav.toString('latin1', at, at + 4) !== 'data') at += 8 + wav.readUInt32LE(at + 4);
  const frames = wav.readUInt32LE(at + 4) / 6;
  return Float32Array.from({ length: frames }, (_, i) => wav.readIntLE(at + 8 + 6 * i, 3) / 2 ** 23);
}

/** Holds the hits `heard` to `want`, both counted from the first and `off` by
 * so many frames at most: the tail of the hit before moves where one is
 * found, and live the device's rate rounds it. */
function same(name, heard, want, off = 4, rate = RATE) {
  const from = heard[0];
  const hits = heard.map((n) => (n - from) * RATE / rate).filter((n) => n < SONG - 100);
  if (hits.length !== want.length || hits.some((n, i) => Math.abs(n - want[i]) > off)) {
    throw new Error(`${name}: the hits are at ${hits.map(Math.round)}, not ${want}`);
  }
}

/** Gives the mirrored control `name` the focus, and the interface two frames
 * to take it, so that the next key is its own. */
const focus = (page, name) => page.until(`new Promise((done) => {
  const named = [...document.querySelectorAll('#mirror *')].find((el) => (el.getAttribute('aria-label') ?? el.textContent) === ${JSON.stringify(name)});
  named?.focus();
  requestAnimationFrame(() => requestAnimationFrame(() => done(!!named?.isConnected && document.activeElement === named)));
})`, `${name} has the focus`);

/** Plays, and hits the kick's key at each of `sixteenths` of the bar after the
 * count-in. The first click on the tape says when that is, to the block: the
 * screen would tell it a picture late. From there on the page draws three
 * times a second at most, as a slow phone may, and nothing in the `STILL` ms
 * before a hit, which a picture in the making would hold up. */
const STILL = 250;
async function hits(page, sixteenths, play) {
  await page.eval('__tape.length = 0');
  await play();
  const { x, y } = await page.eval(`new Promise((done) => {
    const { context } = __ear;
    const look = () => {
      const click = __tape.find(([, block]) => block.some((x) => Math.abs(x) > 0.1));
      if (!click) return setTimeout(look, 10);
      const until = (at) => (click[0] / context.sampleRate + (14 + at) / 8 - context.currentTime) * 1000;
      const draw = globalThis.__draw = requestAnimationFrame;
      let [still, waits] = [false, []];
      globalThis.__still = (on) => {
        still = on;
        if (!on) waits.splice(0).forEach((frame) => draw(frame));
      };
      globalThis.requestAnimationFrame = (frame) => setTimeout(() => still ? waits.push(frame) : draw(frame), 300);
      globalThis.__hits = ${JSON.stringify(sixteenths)}.map((at) => {
        setTimeout(__still, until(at) - ${STILL}, true);
        return new Promise((hit) => setTimeout(hit, until(at)));
      });
      const key = [...document.querySelectorAll('#mirror *')].find((el) => (el.getAttribute('aria-label') ?? el.textContent) === 'Kick').getBoundingClientRect();
      done({ x: key.x + key.width / 2, y: key.y + key.height / 2 });
    };
    look();
  })`);
  const mouse = (type) => page.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
  for (const n of sixteenths.keys()) {
    await page.eval(`__hits[${n}]`);
    await mouse('mousePressed');
    await page.eval('new Promise((done) => setTimeout(done, 40))');
    await mouse('mouseReleased');
    await page.eval('__still(false)');
  }
  await page.eval('globalThis.requestAnimationFrame = __draw; 0');
  await page.did('two hits on the kick');
}

/** Goes the whole way on `page`; `confu` is the command line. */
export async function through(page, url, confu, mod) {
  const shared = JSON.parse(readFileSync(SHARED));
  // A tap a drawn frame, as a hand is never faster.
  const tap = async (name) => {
    await holds(page, name, true, `${name} is there`);
    await press(page, name);
    await page.eval('new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))');
  };
  const stop = async () => {
    await tap('Stop');
    await page.until(STOPPED, 'Stop stops');
    await page.until(`${HEARD} < ${SILENCE}`, 'the speakers fall silent', 10_000);
  };
  const reads = (count, what) => page.until(`${steps()} === '${count}/14 steps'`, what);
  /** The song's two bars as the speakers get them. */
  const listen = async (name, want) => {
    await page.eval('__tape.length = 0');
    await tap('Play');
    await page.until(PLAYING, 'it plays');
    const rate = await page.eval('__ear.context.sampleRate');
    await page.until(`__tape.length * 128 > ${4.2 * rate}`, 'two bars were heard', 10_000);
    const heard = await page.eval(`(${onsets})(__tape.flatMap(([, block]) => [...block]), ${rate})`);
    await stop();
    same(name, heard, want, 10, rate);
  };
  /** Takes the last pattern, the copy, in hand: the pads stand where the
   * song was stopped. */
  const copy = async () => {
    const last = `document.querySelector('#mirror [aria-label="Next pattern"]')?.getAttribute('aria-disabled') === 'true'`;
    if (!await page.eval(last)) await tap('Next pattern');
    await page.until(last, 'the copy is in hand');
  };
  /** The next file the page saves, as bytes. */
  const saved = async (name, ending) => {
    await catchSong(page);
    await tap(name);
    await page.until(`globalThis.__song?.name.endsWith('${ending}')`, `${name} saves a file`, 10_000);
    return Buffer.from(await page.eval(`new Promise((done) => {
      const reader = new FileReader();
      reader.onload = () => done(reader.result.split(',')[1]);
      reader.readAsDataURL(__song);
    })`), 'base64');
  };

  // Few pixels: a browser that draws in software plays in time too.
  await page.send('Emulation.setDeviceMetricsOverride', { width: 1180, height: 820, deviceScaleFactor: 0.5, mobile: false });
  await boot(page, url);
  await page.eval(TAPE);
  await stop();
  await tap('Project');
  await tap('File');
  await holds(page, 'Import', true, 'the Project screen shows');
  await asks(page, 'Import', 'song');
  await choose(page, 'song', `new File([${JSON.stringify(JSON.stringify(shared.begins))}], 'through.confu')`);
  await told(page, 'Undo brings back', 'the song opens');
  await tap('Time signature 4/4');
  await tap('Show …/8');
  await tap('Time signature 7/8');
  await tap('Sequencer');
  await tap('Kick');
  for (const count of [15, 14]) {
    await holds(page, 'One step shorter', true, 'the length has its keys');
    await focus(page, 'One step shorter');
    await page.key('Enter', 'Enter', 8);
    await page.until(`document.querySelector('#mirror [aria-label="Steps"]').valueAsNumber === ${count}`, `the length is ${count}`);
  }

  // Two hits after a bar of count-in: one a little late, one so late that
  // it is the next bar's first. A computer that is slow to press plays them
  // again, as much earlier as they were late; but whenever they land, both
  // are in the take.
  const landed = [];
  let early = 0;
  for (let on; on !== '0,4'; landed.push(on)) {
    if (landed.length === TAKES) throw new Error(`the hits landed on steps ${landed.join(' then ')} (from 0), not on 0 and 4`);
    if (on) await page.key('KeyZ', 'z', mod);
    await reads(0, 'nothing is on');
    await tap('Track pad play mode');
    await tap('Record');
    await hits(page, [4.1, 13.8].map((at) => at - early), () => tap('Play'));
    await stop();
    await tap('Record');
    await tap('Track pad play mode');
    on = await page.eval(ON);
    const [low, high] = on.split(',').map(Number);
    if (!(high > low)) throw new Error(`the take lost a hit: it has steps ${on || 'none'} (from 0)`);
    // The second is a bar less four steps after the first, so in the next
    // bar the first is the higher; both in one bar came too soon.
    early += high - low > 8 ? -0.5 : high - 4;
  }

  // The bar twice, and the kick a copy the second time.
  await tap('Project');
  for (const name of ['Patterns', 'Add A01 to the song', 'Add A01 to the song', 'Copy: A01 P1', 'Song', 'Row 2 A01, 1 bar', 'Tracks', 'Kick A01 in this row', 'Play song', 'Sequencer']) await tap(name);
  await listen('the take', shared.twice);
  await copy();
  await tap('Step 12');
  await reads(3, 'a hit more in the copy');
  await listen('a hit in the second bar alone', shared.changed);
  await copy();
  await page.key('KeyZ', 'z', mod);
  await reads(2, 'undo takes it back');
  await page.key('KeyZ', 'z', mod | 8);
  await reads(3, 'redo brings it again');
  await tap('Clear');
  await reads(0, 'Clear empties the pattern in view');
  await listen('Clear leaves the first bar', shared.cleared);
  await copy();
  await page.key('KeyZ', 'z', mod);
  await reads(3, 'undo brings it back');

  // Opened again it is the song the way without a window ends with, and
  // its sound file is the one the command line writes.
  await boot(page, url);
  await stop();
  await tap('Project');
  await tap('File');
  const folder = mkdtempSync(join(tmpdir(), 'confu-through-'));
  try {
    const [song, native] = ['through.confu', 'native.wav'].map((name) => join(folder, name));
    writeFileSync(song, await saved('Export', '.confu'));
    assert.deepEqual(JSON.parse(execFileSync(confu, ['open', song])), shared.ends, 'it ends with another song than the way without a window');
    await tap('Export WAV');
    await holds(page, 'Save WAV', true, 'the sound file is ready');
    const wav = await saved('Save WAV', '.wav');
    execFileSync(confu, ['export', song, '--out', native], { stdio: 'ignore' });
    if (!wav.equals(readFileSync(native))) throw new Error('the sound file is not the command line\'s');
    const heard = onsets(left(wav), RATE);
    if (heard[0] > 4) throw new Error(`the file begins ${heard[0]} frames late`);
    same('the sound file', heard, shared.changed);
    return `${landed.length === 1 ? 'one take' : `${landed.length} takes (steps ${landed.join(' then ')})`}, ${wav.length} bytes of sound the same`;
  } finally {
    rmSync(folder, { recursive: true });
  }
}
