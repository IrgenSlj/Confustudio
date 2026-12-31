// The Sampler's and the library's journeys, and the sounds journeys load.

import { CLICK, CLICK_AT } from '../mp3.js';
import { m4a } from './m4a.js';
import { SOUND, boot, holds, press } from './page.js';

/** A WAV `file` of `seconds` of a sine at `hz`, for the page to make. */
export const tone = (file, hz, seconds) => `(() => {
  const rate = 48000;
  const frames = ${seconds} * rate;
  const bytes = new Uint8Array(44 + 2 * frames);
  const v = new DataView(bytes.buffer);
  for (const [at, text] of [[0, 'RIFF'], [8, 'WAVEfmt '], [36, 'data']]) bytes.set(new TextEncoder().encode(text), at);
  for (const [at, n] of [[4, bytes.length - 8], [16, 16], [24, rate], [28, 2 * rate], [40, 2 * frames]]) v.setUint32(at, n, true);
  for (const [at, n] of [[20, 1], [22, 1], [32, 2], [34, 16]]) v.setUint16(at, n, true);
  for (let i = 0; i < frames; i++) v.setInt16(44 + 2 * i, 16000 * Math.sin(i * 2 * Math.PI * ${hz} / rate), true);
  return new File([bytes], '${file}', { type: 'audio/wav' });
})()`;

/** Presses `name`, which opens the chooser of the file input `id`; none opens
 * here. */
export async function asks(page, name, id) {
  await page.eval(`document.getElementById('${id}').addEventListener('click', (event) => {
    event.preventDefault();
    globalThis.__chooser = '${id}';
  }, { once: true })`);
  await press(page, name);
  await page.until(`globalThis.__chooser === '${id}'`, `${name} opens the file chooser`);
  await page.eval('globalThis.__chooser = undefined');
}

/** Gives the file input `id` the file the page makes of `file`. */
export const choose = (page, id, file) => page.eval(`(() => {
  const input = document.getElementById('${id}');
  const chosen = new DataTransfer();
  chosen.items.add(${file});
  input.files = chosen.files;
  input.dispatchEvent(new Event('change'));
})()`);

export const told = (page, words, what) =>
  page.until(`document.getElementById('told').textContent.includes(${JSON.stringify(words)})`, what, 10_000);

/** Has the next song the page exports land in `__song`. */
export const catchSong = (page) => page.eval(`(() => {
  globalThis.__song = undefined;
  const click = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () {
    HTMLAnchorElement.prototype.click = click;
    fetch(this.href).then((r) => r.blob()).then((b) => (globalThis.__song = new File([b], this.download)));
  };
})()`);

/** How much of what is heard is a sine at `hz`: its amplitude. */
const heard = (hz) => `(() => {
  const samples = new Float32Array(__ear.fftSize);
  __ear.getFloatTimeDomainData(samples);
  let sine = 0, cosine = 0;
  samples.forEach((x, i) => {
    const phase = i * 2 * Math.PI * ${hz} / __ear.context.sampleRate;
    sine += x * Math.sin(phase);
    cosine += x * Math.cos(phase);
  });
  return 2 * Math.hypot(sine, cosine) / samples.length;
})()`;

/** Loads a tone on a new sampler track and puts it on a step: the song plays
 * it, also after a reload, and out of its file where the browser has lost
 * the recording. */
export async function sampler(page, url) {
  const HZ = 3000;
  const plays = (what) => page.until(`${heard(HZ)} > ${5 * SOUND}`, what, 10_000);
  await boot(page, url);
  const before = await page.eval(heard(HZ));
  await page.key('Insert', 'Insert');
  await holds(page, 'Sampler', true, 'the picker offers a sampler');
  await press(page, 'Sampler');
  await holds(page, 'Load sound', true, 'the new sampler asks for a sound');
  await asks(page, 'Load sound', 'take');
  await choose(page, 'take', tone('tone.wav', HZ, 1));
  await told(page, 'tone.wav is loaded', 'the sound is loaded');
  await press(page, 'Close panel');
  const step = (on) => page.until(`document.querySelector('#mirror [aria-label="Step 1"]')?.getAttribute('aria-pressed') === '${on}'`, `the first step is on: ${on}`);
  await step(false);
  await press(page, 'Step 1');
  await step(true);
  await plays('the step plays the sound');
  await boot(page, url);
  await plays('the reopened song plays it');

  await catchSong(page);
  await press(page, 'Project');
  await holds(page, 'File', true, 'the Project screen shows');
  await press(page, 'File');
  await holds(page, 'Export', true, 'the Project screen can export the song');
  await press(page, 'Export');
  await page.until(`globalThis.__song?.name.endsWith('.confu')`, 'Export saves a .confu file', 10_000);
  // The file outlives the page in the session's store, as on another device.
  const file = await page.eval(`__song.arrayBuffer().then((b) => btoa(Array.from(new Uint8Array(b), (x) => String.fromCharCode(x)).join('')))`);
  await page.eval(`new Promise((done, fail) => {
    const gone = indexedDB.deleteDatabase('confu.sounds');
    gone.onsuccess = () => done(true);
    gone.onerror = gone.onblocked = () => fail(new Error('the recordings are held open'));
  })`);
  await boot(page, url);
  await told(page, 'not in this browser', 'a song without its recording says so');
  if (await page.eval(`${heard(HZ)} > ${SOUND}`)) throw new Error('a lost recording plays');
  await choose(page, 'song', `new File([Uint8Array.from(atob('${file}'), (c) => c.charCodeAt(0))], 'song.confu')`);
  await told(page, 'Undo brings back', 'the file opens');
  await plays('the song out of its file plays the sound');
  await press(page, 'Kick');
  return `${Math.round(file.length * 0.75)} bytes; ${before.toFixed(4)} of the tone before`;
}

/** PL-1's page that lists the takes. */
async function browse(page) {
  await press(page, 'PLAYER');
  await holds(page, 'Browse page', true, 'PL-1 has a page that lists');
  await press(page, 'Browse page');
  await holds(page, 'Open file', true, 'it brings in a file');
}

/** A take a deck loads stays in the browser: after a reload PL-1 lists it and
 * loads it, and so does the song's sampler. */
export async function library(page, url) {
  const loaded = 'PL-1 loaded evening.wav.';
  await boot(page, url);
  await browse(page);
  await holds(page, 'evening', false, 'the take is new');
  await asks(page, 'Open file', 'take');
  await choose(page, 'take', tone('evening.wav', 2000, 2));
  await told(page, loaded, 'the deck loads the file');
  await holds(page, 'evening', true, 'and lists it');

  await boot(page, url);
  await browse(page);
  await holds(page, 'evening', true, 'the take outlives a reload');
  await press(page, 'evening');
  await page.until(`document.querySelector('#mirror [aria-label="Load"]')?.getAttribute('aria-disabled') !== 'true'`, 'a picked take can be loaded');
  await press(page, 'Load');
  await told(page, loaded, 'a deck loads it out of the library');

  await press(page, 'GROOVER');
  await holds(page, 'Sampler', true, 'the song has the first journey\'s sampler');
  await press(page, 'Sampler');
  await press(page, 'Instrument controls');
  await holds(page, 'Load sound', true, 'its panel can load a sound');
  await press(page, 'Load sound');
  await holds(page, 'evening: 0:02', true, 'the sampler lists the same take');
  await press(page, 'evening: 0:02');
  await told(page, 'evening.wav is loaded', 'and loads it');
  await holds(page, 'evening: 0:02', false, 'the list closes');
  await press(page, 'Close panel');
}

const bytes = (text) => Buffer.from(text, 'base64');
/** Packets of a click, and of nothing: the click is on frame `at` of the first
 * one. The MP3's is seven packets of 24 bytes, for a decoder with no silence of
 * its own. */
const CLICKS = {
  mp3: { codec: 'mp3', rate: 24_000, length: 576, at: CLICK_AT, click: Array.from({ length: 7 }, (_, i) => bytes(CLICK).subarray(24 * i, 24 * i + 24)),
    nothing: Buffer.alloc(24, bytes(CLICK).subarray(0, 4)).fill(0, 4), file: async (packets) => Buffer.concat(packets) },
  m4a: { codec: 'mp4a.40.2', rate: 32_000, length: 1024, at: 1524, nothing: bytes('ARggBw=='),
    click: ['AQSb2D4Pr+d5qyrrGwTvWidORvvIBCBDkEpIQ3kEgn0BNkUnMnk6E4nJg0WfJiyESWQn0CE6UQcXuEmZ5OLJJ16pOhIwNuCLIR55CrXIT5ZCIv0EmaCTkzidCeThNu80oAIIeQhxSEWEQcfvXJ5yboROLFJw3Y/RyNnQhA6SCUECh2h7eTGcmlPA',
      'ARib3k35JD5513CUj0PmP/8QCLXEWrAAAAIwUewAAAAYMAkQwAAABJSiSCAAAAfTuhSIjEUqAAAAAAAAIqQRKDNmDBAAAAAAAAJIYSc4kxFnDAAAAAAAA/NIgKRQoipJEwd6gAAAAAAAAAAAfliREElKJJNZwsPAAAAAAAAAAAAIhORW0i5pFRfZbSAAAAAAAAAAAAASMok1xJqiRgYvnUpFTSLmgAAAAAAAAAAAAAAAf/L9R8+/8L//X/7fzXXgAAAc', 'ARjgBw=='].map(bytes),
    file: async (packets) => Buffer.from(await m4a(packets, { rate: 32_000, channels: 1, before: 0, runs: [21], last: true }).arrayBuffer()) },
};

/** Tells the page how many frames the long take `name` has and where its clicks
 * are, from every page it is kept in. In a worker: on the page itself, each of
 * 220 pages waits behind some 30 drawings of a slow machine, 5 s a page. */
async function clicksOf(name) {
  const { Sounds } = await import(`${BASE}sounds.js`);
  const sounds = new Sounds();
  const { hash, bytes } = (await sounds.list()).find((take) => take.long && take.name.startsWith(name));
  const [frames, found] = [(bytes - 16) / 4, []];
  for (let n = 0; n * 32768 < frames; n++) {
    const page = new Float32Array(await sounds.page(hash, n)).subarray(128, 128 + 32768);
    // The top of each click: another is thousands of frames away.
    page.forEach((x, i) => {
      const top = Math.abs(x);
      if (top > 0.1 && page.subarray(Math.max(i - 1000, 0), i + 1000).every((near) => Math.abs(near) <= top)) found.push(n * 32768 + i);
    });
  }
  postMessage([frames, found]);
}

/** Five minutes of `kind` go onto a deck in pages, each click on its frame;
 * where the browser cannot decode a page, the deck says how long a take may
 * be. */
export async function longTake(page, kind) {
  const { codec, rate, length, at, click, nothing, file } = CLICKS[kind];
  const packets = Array.from({ length: Math.ceil((300 * rate) / length) }, () => nothing);
  // At the start, near it, in the last page and about an edge between two.
  const starts = [0, 63, Math.floor((150 * 32_768 - at) / length), packets.length - 20];
  for (const n of starts) packets.splice(n, click.length, ...click);
  const name = `long ${kind}`;
  await page.eval(`globalThis.__long = new File([Uint8Array.from(atob('${(await file(packets)).toString('base64')}'), (c) => c.charCodeAt(0))], '${name}.${kind}')`);
  await browse(page);
  await asks(page, 'Open file', 'take');
  await choose(page, 'take', 'globalThis.__long');
  const config = JSON.stringify({ codec, sampleRate: rate, numberOfChannels: 1 });
  if (!(await page.eval(`globalThis.AudioDecoder?.isConfigSupported(${config}).then((told) => told.supported, () => false) ?? false`))) {
    await told(page, 'This device takes a sound of up to', 'a browser without a decoder says how long a take may be');
    return 'this browser decodes no pages';
  }
  await told(page, `PL-1 loaded ${name}.${kind}.`, 'the deck loads the long one');
  // A worker tells its page of what is thrown, not of a promise that fails.
  const code = JSON.stringify(`(${clicksOf})(${JSON.stringify(name)}).catch((error) => setTimeout(() => { throw error; }));`);
  const [frames, found] = await page.eval(`new Promise((done, fail) => {
    const base = new URL('.', document.baseURI).href;
    const from = URL.createObjectURL(new Blob(['const BASE = ' + JSON.stringify(base) + ';' + ${code}], { type: 'text/javascript' }));
    const worker = new Worker(from, { type: 'module' });
    worker.onmessage = ({ data }) => done(data);
    worker.onerror = ({ message }) => fail(new Error('the pages are not read: ' + message));
  })`);
  const meant = starts.map((n) => n * length + at);
  if (frames !== packets.length * length || found.join() !== meant.join()) throw new Error(`of ${frames} frames, clicks at ${found}, not ${meant}`);
  return `${found.length} clicks in ${(frames / rate / 60).toFixed(1)} minutes, each on its frame`;
}

/** The deck with its take, a cue on it and the mixer stand after a reload as
 * they were: goes after `library`, whose take is on the deck. */
export async function sessions(page, url) {
  const says = (name) => page.eval(`document.querySelector('#mirror [aria-label="${name}"]')?.getAttribute('aria-valuetext') ?? ''`);
  const kept = (what) => `(localStorage.getItem('confu.studio') ?? '').includes(${JSON.stringify(what)})`;
  const shows = (words, what) => page.until(`[...document.querySelectorAll('#mirror *')].some((el) => el.textContent.startsWith('Deck screen: evening · ${words}'))`, what, 10_000);
  const cued = () => shows('B 00:0', 'the screen lists the cue');
  await page.until(kept('evening'), 'the page keeps the take');
  await boot(page, url);
  await press(page, 'PLAYER');
  await holds(page, 'Hot cue B', true, 'the player is on the bench');
  await shows('00:02', 'the take is back');
  await press(page, 'Play or pause deck');
  await new Promise((done) => setTimeout(done, 500));
  await press(page, 'Hot cue B');
  await press(page, 'Play or pause deck');
  await press(page, 'Cues page');
  await cued();
  await press(page, 'MIXER');
  await holds(page, 'Channel 1 low EQ', true, 'the mixer has its low EQ');
  const set = (name, value) => page.eval(`(() => {
    const range = document.querySelector('#mirror [aria-label="${name}"]');
    range.value = ${value};
    range.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);
  await set('Channel 1 low EQ', 0.25);
  await set('Channel 2 fader', 0.75);
  await page.until(`${kept('ch1_eq_low')} && ${kept('ch2_fader')} && ${kept('tracks')}`, 'the page keeps them', 10_000);
  // What assistive technology reads follows the picture; a slow machine kept
  // the move before it told of it.
  const low = '25%';
  const reads = `document.querySelector('#mirror [aria-label="Channel 1 low EQ"]')?.getAttribute('aria-valuetext') === '${low}'`;
  await page.until(reads, 'the low EQ is told as it was set', 10_000);
  // The last move goes in as the page closes.
  await set('Channel 2 fader', 0.5);

  await boot(page, url);
  await press(page, 'MIXER');
  await holds(page, 'Channel 1 low EQ', true, 'the mixer comes back');
  if ((await says('Channel 1 low EQ')) !== low) throw new Error(`the low EQ was ${low}, now ${await says('Channel 1 low EQ')}`);
  if ((await says('Channel 2 fader')) !== '50%') throw new Error(`the fader was 50%, now ${await says('Channel 2 fader')}`);
  await press(page, 'PLAYER');
  await holds(page, 'Hot cue B', true, 'the player is on the bench');
  await press(page, 'Cues page');
  await cued();
  await press(page, 'Play or pause deck');
  await page.until(`${heard(2000)} > 0.1`, 'the deck plays its take', 10_000);
  await press(page, 'Play or pause deck');
  return `low EQ ${low}`;
}
