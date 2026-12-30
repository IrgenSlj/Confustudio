// Long FLACs (`pl1.media`): a page of a few frames is that of the whole file.
// Our own reader's tests are in crates/confu-media/src/flac/tests.rs.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import * as format from '../flac.js';
import { decode } from '../importer.js';
import { bring, soundOf } from '../long.js';
import { Sounds } from '../sounds.js';
import { WORDS } from '../words.js';
import { plays, wavOf, whole } from './coded.js';
import { Disk } from './disk.js';
import { served } from './site.js';

const [RATE, FRAMES] = [48_000, 100_000];
const module = served('confu_take.wasm');
globalThis.fetch = async () => new Response(module);

const whole16 = (frame, channel) => (((frame + 7 * channel) * 7919) % 65_536) - 32_768;
const noise = (frame, channel) => whole16(frame, channel) / 32_768;

const sum = (width, by) => (bytes) => bytes.reduce((crc, b) => {
  crc ^= b << (width - 8);
  for (let i = 0; i < 8; i++) crc = (crc << 1) ^ (crc >> (width - 1) ? by | (1 << width) : 0);
  return crc;
}, 0);
const [crc8, crc16] = [sum(8, 0x07), sum(16, 0x8005)];

/** A frame's number as UTF-8 codes a character, those it has none for too. */
function coded(n) {
  if (n < 128) return [n];
  const more = n < 2 ** 11 ? 1 : n < 2 ** 16 ? 2 : 3;
  const low = Array.from({ length: more }, (_, i) => 0x80 | ((n >> (6 * (more - 1 - i))) & 63));
  return [((0xff00 >> (more + 1)) & 0xff) | (n >> (6 * more)), ...low];
}

/** Frame `number` of `length` samples from `first` on, plainly written. */
function frame(number, first, length, channels = 2, varies = 0) {
  const b = [0xff, 0xf8 | varies, 0x70, (channels - 1) << 4, ...coded(number), (length - 1) >> 8, (length - 1) & 255];
  b.push(crc8(b));
  for (let c = 0; c < channels; c++) {
    b.push(2);
    for (let f = first; f < first + length; f++) b.push((whole16(f, c) >> 8) & 255, whole16(f, c) & 255);
  }
  const crc = crc16(b);
  return new Uint8Array([...b, crc >> 8, crc & 255]);
}

const block = (kind, bytes) => [new Uint8Array([kind, bytes.length >> 16, (bytes.length >> 8) & 255, bytes.length & 255]), bytes];
/** What a stream says first, with a cover in which another stream's first
 * frame stands. */
function start(frames, { channels = 2, rate = RATE, bits = 16, longest = 4096 } = {}) {
  const info = new DataView(new ArrayBuffer(34));
  info.setUint16(0, 16);
  info.setUint16(2, longest);
  info.setUint32(10, rate * 4096 + (channels - 1) * 512 + (bits - 1) * 16 + Math.floor(frames / 2 ** 32));
  info.setUint32(14, frames % 2 ** 32);
  return ['fLaC', ...block(0, new Uint8Array(info.buffer)), ...block(6 | 128, frame(0, 0, 64, channels))];
}

/** A stream of frames as long as `lengths` by turns. */
function stream(lengths, { channels = 2, frames = FRAMES, varies = 0 } = {}) {
  const parts = [];
  for (let first = 0, n = 0; first < frames; n++) {
    const length = Math.min(lengths[n % lengths.length], frames - first);
    parts.push(frame(varies ? first : n, first, length, channels, varies));
    first += length;
  }
  return parts;
}
const parts = stream([4096]);

/** A variable stream longer than the reader looks through at once, with a
 * frame's header across that edge. */
function edged(look = 1 << 20) {
  const all = [];
  let [first, size] = [0, 0];
  const add = (length) => {
    all.push(frame(first, first, length, 2, 1));
    first += length;
    size += all.at(-1).length;
  };
  while (look - size > 20_000) add(4096);
  add(Math.floor((look - size - 22) / 4));
  assert.ok(size < look - 1 && size > look - 12, `${look - size} bytes before the edge`);
  for (let i = 0; i < 9; i++) add(4096);
  return new File([...start(first, { longest: 8192 }), ...all], 'long.flac');
}
const flac = (frames = parts, said = {}, ...more) => new File([...start(FRAMES, said), ...frames, ...more], 'mix.flac');

test('pl1.media: a page of a FLAC is that of the whole file', async () => {
  const kinds = {
    'one length': [flac(), 2],
    'one channel, a name at the end': [flac(stream([4096], { channels: 1 }), { channels: 1 }, 'TAG and a name'), 1],
    'more than one look': [edged(), 2],
    'other lengths': [new File([...start(60_000), ...stream([4096, 16, 700], { frames: 60_000, varies: 1 })], 'a.flac'), 2],
  };
  for (const [what, [file, channels]] of Object.entries(kinds)) {
    const sound = await format.open(file);
    assert.deepEqual([sound?.rate, sound?.channels], [RATE, channels], what);
    await whole(format, sound, 0, noise);
  }
  const file = flac();
  let reads = 0;
  const counted = { name: file.name, size: file.size, slice: (...at) => (reads++, file.slice(...at)) };
  const { wave, hash } = await bring(await soundOf(counted), new Sounds(new Disk()));
  assert.ok(reads < 20, `${reads} reads: it is looked through once`);
  assert.deepEqual(wave, (await decode(wavOf(FRAMES, RATE, 0, noise), { seconds: 240, bytes: 1e8 })).wave);
  assert.equal((await bring(await soundOf(flac()), new Sounds(new Disk()))).hash, hash);
});

test('pl1.media: the engine plays the pages of a FLAC, from the disk and from its file', (t) => plays(t, flac(), 0, noise));

test('pl1.media: a FLAC our reader does not take goes the old way, and a damaged one says so', async () => {
  for (const said of [{ channels: 3 }, { bits: 32 }, { rate: 0 }]) assert.equal(await soundOf(flac(parts, said)), undefined, JSON.stringify(said));
  assert.equal(await soundOf(new File([...start(0), ...parts], 'a.flac')), undefined, 'one that does not say how long it is');
  assert.equal(await soundOf(new File(['fLaC'], 'a.flac')), undefined);
  assert.equal(await soundOf(new File(start(FRAMES).slice(0, 2), 'a.flac')), undefined);
  const flipped = parts[9].slice();
  flipped[500] ^= 1;
  const damaged = {
    'cut short': [flac().slice(0, 200_000), WORDS.SOUND_UNREAD],
    'a frame lost': [flac(parts.toSpliced(9, 1)), WORDS.SOUND_UNREAD],
    'its start cut': [flac().slice(0, 100), WORDS.SOUND_UNREAD],
    'nothing after its start': [new File(start(FRAMES).slice(0, 3), 'a.flac'), WORDS.SOUND_UNREAD],
    'a bit flipped': [flac(parts.with(9, flipped)), 'Damaged FLAC.'],
  };
  for (const [what, [file, message]] of Object.entries(damaged)) await assert.rejects(bring(await soundOf(file), new Sounds(new Disk())), { message }, what);
});
