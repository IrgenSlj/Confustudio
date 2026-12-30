// Long M4As (`pl1.media`): a page decoded by itself is that of the whole file,
// however the file is laid out.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { decode } from '../importer.js';
import { bring, soundOf } from '../long.js';
import * as format from '../m4a.js';
import { Sounds } from '../sounds.js';
import { WORDS } from '../words.js';
import { decoderOf, plays, wavOf, whole } from './coded.js';
import { Disk } from './disk.js';
import { m4a, plain } from './m4a.js';
import { served } from './site.js';

const [LENGTH, RATE, PACKETS] = [1024, 48_000, 101];
const module = served('confu_take.wasm');
globalThis.fetch = async () => new Response(module);

/** Packet `n`, which names itself: no two after each other are as long. */
const packet = (n) => {
  const b = new Uint8Array(6 + ((n * 7) % 40));
  new DataView(b.buffer).setUint32(0, n);
  return b;
};
const packets = Array.from({ length: PACKETS }, (_, n) => packet(n));
const decoder = () => decoderOf({ codec: 'mp4a.40.2', length: LENGTH, leans: 1, number: (data) => new DataView(data.buffer, data.byteOffset).getUint32(0) });

const LAID = {
  'a library writes': { tag: true, before: 2112, after: 800, runs: [22], last: true, cover: 70_000 },
  'an encoder writes': { before: 1024, after: 300, runs: [1], movie: RATE },
  'a camera writes': { before: 2048, runs: [5, 1, 9], video: true, last: true },
  'is long': { before: 1024, runs: [4, 7], wide: true, last: true, movie: RATE },
  'says nothing of silence': { before: 0, edit: false },
  'has one channel': { before: 1024, channels: 1, rate: 44_100 },
};

test('pl1.media: a page of an M4A is that of the whole file, however it is laid out', async (t) => {
  globalThis.AudioDecoder = decoder();
  t.after(() => delete globalThis.AudioDecoder);
  for (const [who, laid] of Object.entries(LAID)) {
    const { before, after = 0, rate = RATE, channels = 2 } = laid;
    const sound = await format.open(m4a(packets, laid));
    assert.deepEqual([sound?.frames, sound?.rate, sound?.channels], [PACKETS * LENGTH - before - after, rate, channels], who);
    await whole(format, sound, before);
  }
  const { before, after } = LAID['a library writes'];
  const { wave } = await bring(await soundOf(m4a(packets, LAID['a library writes'])), new Sounds(new Disk()));
  // The same as a WAV, which the engine's own reader takes whole.
  assert.deepEqual(wave, (await decode(wavOf(PACKETS * LENGTH - before - after, RATE, before), { seconds: 240, bytes: 1e8 })).wave);
});

test('pl1.media: the engine plays the pages of an M4A, from the disk and from its file', async (t) => {
  globalThis.AudioDecoder = decoder();
  t.after(() => delete globalThis.AudioDecoder);
  await plays(t, m4a(packets, LAID['a camera writes']), 2048);
});

test('pl1.media: an M4A a page cannot be made of goes the old way', async (t) => {
  const file = m4a(packets);
  const opens = (laid) => soundOf(m4a(packets, laid));
  assert.equal(await soundOf(file), undefined, 'this browser has no decoder');
  globalThis.AudioDecoder = decoder();
  t.after(() => delete globalThis.AudioDecoder);
  assert.equal((await soundOf(file)).format, format);
  assert.equal(await soundOf(file.slice(0, file.size - 9)), undefined, 'cut short');
  assert.equal(await opens({ kind: 'alac' }), undefined, 'a lossless one');
  assert.equal(await opens({ asc: [0x29, 0x90, 0x88, 0] }), undefined, 'the kind for few bits');
  assert.equal(await opens({ asc: [...plain(48_000, 2), 0x56, 0xe5, 0xa0] }), undefined, 'that kind, told after the plain one');
  assert.equal((await opens({ asc: [...plain(48_000, 2), 0x56, 0xe5, 0] })).rate, RATE, 'told that it is not');
  assert.equal(await opens({ rate: 24_000 }), undefined, 'a low rate may hide it');
  assert.equal(await opens({ asc: plain(48_000, 6) }), undefined, 'six channels');
  assert.equal(await opens({ scale: 600 }), undefined, 'a clock that does not count frames');
  assert.equal(await opens({ step: 960 }), undefined, 'other packets');
  assert.equal(await opens({ before: 200_000 }), undefined, 'nothing but silence');
  assert.equal(await soundOf(m4a([])), undefined, 'no packets here, as in one made for streaming');
  globalThis.AudioDecoder.prototype.flush = async () => { throw new DOMException('Decoding error.', 'EncodingError'); };
  await assert.rejects(bring(await soundOf(file), new Sounds(new Disk())), { message: WORDS.SOUND_UNREAD }, 'a damaged one');
});

test('pl1.media: a damaged M4A is told at once, whichever number is wrong', { timeout: 20_000 }, async (t) => {
  globalThis.AudioDecoder = decoder();
  t.after(() => delete globalThis.AudioDecoder);
  const good = new Uint8Array(await m4a(packets.slice(0, 8), { runs: [2], tag: true, edit: true }).arrayBuffer());
  let opened = 0;
  for (const value of [0, 255, 128]) {
    for (let at = 0; at < good.length; at++) {
      const bad = good.slice();
      bad.fill(value, at, at + 4);
      const sound = await format.open(new File([bad], 'a.m4a'));
      if (!sound) continue;
      opened++;
      assert.ok(sound.frames > 0 && sound.frames <= 8 * LENGTH && sound.starts.length <= 8, `${value} at ${at}`);
      assert.ok(sound.starts.every((p) => p.at < p.end && p.end <= bad.length), `${value} at ${at}`);
    }
  }
  assert.ok(opened > 100, `${opened} opened`);
  // Two that go wrong together, and a length that leads back to itself.
  const one = new Uint8Array(await m4a(packets.slice(0, 8), { runs: [8] }).arrayBuffer());
  const at = (kind, more) => String.fromCharCode(...one).indexOf(kind) + 4 + more;
  for (const [a, b, value] of [[at('stsc', 12), at('stco', 4), 0], [at('stsc', 12), at('stsz', 8), 255]]) {
    const bad = one.slice();
    bad.fill(255, b, b + 4).fill(value, a, a + 4);
    assert.equal(await format.open(new File([bad], 'a.m4a')), undefined, `${a} and ${b}`);
  }
  assert.equal(await format.open(m4a(packets, { told: [6, 255, 255, 255, 255, 0x7a, 0, 0] })), undefined);
});
