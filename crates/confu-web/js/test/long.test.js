// Long recordings (`pl1.media`): kept a page at a time, and played by the real
// engine from the pages made of them.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { decode } from '../importer.js';
import { keyOf } from '../host.js';
import { play, recall, sample } from '../library.js';
import { Pages, bring, isLong, soundOf } from '../long.js';
import { Sounds, sizeOf } from '../sounds.js';
import { Disk } from './disk.js';
import { run, start, until } from './running.js';
import { served } from './site.js';

const PAGE = 32_768;
const RATE = 8000;
const module = served('confu_take.wasm');
globalThis.fetch = async () => new Response(module);

/** The importer's worker, on the same browser. */
const worker = (disk) => class {
  async postMessage({ long, hash }) {
    assert.ok(long, `nothing else is asked for, not the wave of ${hash}`);
    this.onmessage({ data: await bring(await soundOf(long), new Sounds(disk)) });
  }

  terminate() {}
};

const chunk = (name, body) => {
  const head = Buffer.alloc(8);
  head.write(name);
  head.writeUInt32LE(body.length, 4);
  return Buffer.concat([head, body, Buffer.alloc(body.length & 1)]);
};

/** A 16-bit WAV of `frames` at 8 kHz, each channel's sample `at(frame, channel)`,
 * with chunks around its sound that say nothing of it. */
function wav(frames, at, channels = 1, bars) {
  const fmt = Buffer.alloc(16);
  [1, channels].forEach((n, i) => fmt.writeUInt16LE(n, 2 * i));
  [RATE, 2 * channels * RATE].forEach((n, i) => fmt.writeUInt32LE(n, 4 + 4 * i));
  [2 * channels, 16].forEach((n, i) => fmt.writeUInt16LE(n, 12 + 2 * i));
  const samples = new Int16Array(channels * frames);
  for (let i = 0; i < samples.length; i++) samples[i] = at(Math.floor(i / channels), i % channels);
  const data = chunk('data', Buffer.from(samples.buffer));
  const all = [chunk('LIST', Buffer.from('odd')), chunk('fmt ', fmt), ...(bars ? [chunk('bars', bars)] : []), data, chunk('id3 ', Buffer.from('tail'))];
  return new File([chunk('RIFF', Buffer.concat([Buffer.from('WAVE'), ...all]))], 'set.wav');
}

const noise = (frame, channel) => ((frame * 7919 + channel * 104_729) % 65_536) - 32_768;
/** A level of its own for each second, in thousandths. */
const seconds = (frame) => Math.round((1 + Math.floor(frame / RATE)) * 32.768);
const entries = (disk) => [...disk.stores.get('pcm').keys()].map((key) => key.replace(/^\w{64}/, '')).sort();

test('pl1.media: a kept page, the wave and the bars are those of the whole recording', async () => {
  const frames = 3 * PAGE + 100;
  const bars = Buffer.from(new Uint32Array([960, 0, 3840, 16_000, 3840, 32_000, 0]).buffer);
  const file = wav(frames, noise, 2, bars);
  const whole = await decode(file, { seconds: 60, bytes: 1e8 });
  const disk = new Disk();
  const { hash, header, wave, loose, name } = await bring(await soundOf(file), new Sounds(disk));
  assert.deepEqual([loose, name, wave.length], [false, 'set.wav', whole.wave.length]);
  assert.deepEqual(wave, whole.wave);
  assert.deepEqual(entries(disk), ['', '.0', '.1', '.2', '.3', '.wave']);

  const later = new Sounds(disk);
  const [listed] = await later.list();
  assert.deepEqual([listed.hash, listed.name, listed.bytes, listed.long], [hash, 'set.wav', 16 + 8 * frames, true]);
  assert.deepEqual(listed.card, whole.card);
  const found = await later.find(hash);
  assert.deepEqual([keyOf(found), found.subarray(32), sizeOf(found)], [hash, header, 16 + 8 * frames]);
  assert.equal(sizeOf(whole.bytes), 16 + 8 * frames);

  const pcm = new Float32Array(whole.bytes.slice(48).buffer);
  for (const n of [3, 0, 1, 2]) {
    const page = new Float32Array(await later.page(hash, n));
    const from = n * PAGE - 128;
    const at = (c, i) => (from + i >= 0 && from + i < frames ? pcm[c * frames + from + i] : 0);
    assert.equal(page.length, 2 * (PAGE + 256));
    const wrong = page.findIndex((x, i) => x !== at(Math.floor(i / (PAGE + 256)), i % (PAGE + 256)));
    assert.equal(wrong, -1, `page ${n}, sample ${wrong}`);
  }
  assert.equal(await later.page(hash, 4), undefined);
  assert.equal(await later.page('00'.repeat(32), 0), undefined);
});

test('pl1.media: an import the disk cut short leaves nothing, and its file plays all the same', async () => {
  const disk = new Disk();
  const file = wav(3 * PAGE, noise);
  const sounds = new Sounds(disk);
  await sounds.list();
  disk.room = 3;
  const { loose, hash } = await bring(await soundOf(file), sounds);
  assert.deepEqual([loose, entries(disk)], [true, []]);
  const pages = new Pages(sounds);
  const known = await soundOf(file);
  pages.met.set(hash, known);
  const page = await pages.page(hash, 1);

  // One that a closed tab left is cleared by the next import.
  disk.room = Infinity;
  disk.stores.get('pcm').set(`${'ab'.repeat(32)}.7`, new Uint8Array(4));
  assert.equal((await bring(known, sounds)).loose, false);
  assert.deepEqual(entries(disk), ['', '.0', '.1', '.2', '.wave']);
  assert.deepEqual(await sounds.page(hash, 1), page);
});

test('pl1.media: files that are no WAV, cut short or too long are told apart', async () => {
  const whole = wav(100, noise);
  assert.equal(await soundOf(new File(['ID3 and the rest'], 'a.mp3')), undefined);
  assert.equal(await soundOf(new File([], 'a.wav')), undefined);
  assert.equal(await soundOf(whole.slice(0, whole.size - 100)), undefined, 'cut short');
  let reads = 0;
  const damaged = new File(['RIFF....WAVE', new Uint8Array(1e5)], 'a.wav');
  const counted = { size: damaged.size, slice: (...at) => (reads++, damaged.slice(...at)) };
  assert.equal(await soundOf(counted), undefined, 'thousands of empty chunks');
  assert.ok(reads < 300, `${reads} reads`);
  const room = { seconds: 60, bytes: 64 * 1024 * 1024 };
  const lasting = (frames, more) => ({ file: { size: 100 }, channels: 2, rate: 48_000, frames, ...more });
  assert.deepEqual([60, 60.001].map((s) => isLong(lasting(Math.ceil(s * 48_000)), room)), [false, true]);
  assert.ok(isLong(lasting(48_000, { file: { size: room.bytes + 1 } }), room));
  // More than the engine takes whole on any device.
  assert.ok(isLong(lasting(13e6), { seconds: 1e9, bytes: 1e12 }));
  await assert.rejects(bring(lasting(48_000 * 1200 + 1)), { message: 'This device takes a sound of up to 20 min.' });
});

test('pl1.media: a ten-minute WAV plays, jumps and loops from the library, in the memory it began with', async (t) => {
  const disk = new Disk();
  globalThis.Worker = worker(disk);
  t.after(() => delete globalThis.Worker);
  const { context, audio } = await start(t);
  const sounds = new Sounds(disk);
  const takes = [];
  const ui = { take: (take, to) => takes.push([take, to]), library: () => {} };
  audio.sounds = (hash) => sounds.find(hash);
  audio.pages = (hash, n) => sounds.page(hash, n);
  const page = { audio, ui, sounds };
  const frames = 600 * RATE;
  assert.equal(await until(context, play(wav(frames, seconds), page)), 'PL-1 loaded set.wav.');
  const [[{ hash, bytes, name }, to]] = takes;
  assert.deepEqual([bytes, name, to], [16 + 4 * frames, 'set.wav', 0]);
  // The sampler has its sounds whole: it refuses this one, kept or as a file.
  for (const from of [hash, wav(frames, seconds)]) await assert.rejects(sample(from, 1, page), { message: 'This device takes a sound of up to 4 min.' });
  assert.equal(await recall(JSON.stringify({ decks: [{ id: 1, hash }] }), page), false);
  assert.deepEqual([takes.length, takes[1][0].bytes, takes[1][1]], [2, bytes, 5]);

  const key = [...new Uint16Array(Uint8Array.from(hash.match(/../g), (b) => parseInt(b, 16)).buffer)];
  const deck = { slot: 0, type: 'confu.deck', params: { play: 1 }, data: [[0, ...key]] };
  await until(context, audio.load(JSON.stringify({ tempo: 120, modules: [deck], cables: [], output: [0, 'l', 'r'], assets: { [hash]: bytes } })));
  /** The second that plays after `wait` more of them. */
  const second = async (wait) => {
    await run(context, wait);
    return Math.round(context.lastBlock[0].at(-1) * 1000) - 1;
  };
  /** WriteData: `values` to the deck at `offset`. */
  const press = (offset, ...values) => {
    const v = new DataView(new ArrayBuffer(12 + 4 * values.length));
    [7, 8 + 4 * values.length, 0, 0].forEach((n, i) => v.setUint16(2 * i, n, true));
    v.setUint32(8, offset, true);
    values.forEach((x, i) => v.setFloat32(12 + 4 * i, x, true));
    assert.ok(audio.edit(v.buffer));
  };
  const [SEEK, LOOP, JUMP] = [1, 6, 10];
  assert.equal(await second(0.5), 0);
  const memory = audio.node.processor.x.memory.buffer.byteLength;
  assert.equal(await second(4), 4, 'over the edge of a page');
  press(SEEK, 590 * RATE);
  assert.equal(await second(0.5), 590, 'nearly at the end');
  press(SEEK, 300 * RATE);
  assert.equal(await second(0.2), 300);
  press(JUMP, 200);
  assert.equal(await second(0.2), 500, 'on');
  press(JUMP, -100);
  assert.equal(await second(0.2), 400, 'and back');
  press(LOOP, 0.25);
  for (let i = 0; i < 6; i++) assert.equal(await second(0.4), 400, 'round and round');
  // More pages than there are slots for.
  for (let n = 0; n < 40; n++) {
    press(SEEK, n * 14 * RATE);
    assert.equal(await second(0.1), n * 14);
  }
  assert.equal(audio.node.processor.x.memory.buffer.byteLength, memory, 'the pages take the room of older ones');
});

test('pl1.media: the audio thread asks a worker for its pages, and the page only when that is lost', async (t) => {
  const disk = new Disk();
  const sounds = new Sounds(disk);
  await sounds.list();
  // Its first pages come from the disk, and those of the next from its file.
  const frames = 40 * RATE;
  const [first, second] = [wav(frames, seconds), wav(frames, (frame) => 30 * seconds(frame))];
  const kept = await bring(await soundOf(first), sounds);
  disk.room = 1;
  const sound = await soundOf(second);
  const loose = await bring(sound, sounds);
  assert.deepEqual([kept.loose, loose.loose], [false, true]);
  (await sounds.pages()).met.set(loose.hash, sound);

  const { context, audio } = await start(t);
  const idb = globalThis.indexedDB;
  globalThis.indexedDB = disk;
  await import('../pager.js');
  const { onmessage } = globalThis;
  t.after(() => {
    globalThis.indexedDB = idb;
    delete globalThis.onmessage;
  });
  const lines = [];
  const worker = {
    postMessage({ port, files }, moved) {
      const data = structuredClone({ port, files }, { transfer: moved });
      lines.push(data.port);
      onmessage({ data });
    },
  };
  t.after(() => lines.forEach((port) => port.close()));
  const asked = [];
  audio.pages = async (hash, n) => {
    asked.push(n);
    return sounds.page(hash, n);
  };
  let starts = () => worker;
  audio.pager = (port, lost) => sounds.serve(port, lost, () => starts());
  const deck = async ({ hash, header }) => {
    const key = Uint8Array.from(hash.match(/../g), (b) => parseInt(b, 16));
    await until(context, audio.prepareTake(new Uint8Array([...key, ...header]), () => {}));
    const set = { slot: 0, type: 'confu.deck', params: { play: 1 }, data: [[0, ...new Uint16Array(key.buffer)]] };
    await until(context, audio.load(JSON.stringify({ tempo: 120, modules: [set], cables: [], output: [0, 'l', 'r'], assets: { [hash]: 16 + 4 * frames } })));
    await run(context, 1.5);
    return Math.round(context.lastBlock[0].at(-1) * 1000);
  };
  assert.equal(await deck(kept), 2, 'the one that is kept');
  assert.equal(await deck(loose), 60, 'the one that found no room');
  assert.deepEqual([asked, lines.length], [[], 2], 'nobody asked the page');

  starts = () => assert.fail('no worker');
  worker.onerror();
  assert.equal(await deck(kept), 2, 'the worker is gone, and the page helps out');
  assert.ok(asked.length > 0);
});
