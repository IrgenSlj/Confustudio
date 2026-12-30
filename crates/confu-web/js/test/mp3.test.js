// Long MP3s (`pl1.media`): a page decoded by itself is that of the whole file,
// however late the browser's decoder is.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { decode } from '../importer.js';
import { bring, soundOf } from '../long.js';
import { CLICK_AT } from '../mp3.js';
import { Sounds } from '../sounds.js';
import { WORDS } from '../words.js';
import { decoderOf, plays, wavOf, whole } from './coded.js';
import { Disk } from './disk.js';
import { served } from './site.js';

const [LENGTH, RATE] = [1152, 48_000];
const module = served('confu_take.wasm');
globalThis.fetch = async () => new Response(module);

/** Packet `n` of a stereo file at 128 kbit/s, which names itself. */
function packet(n, header = 0xfffb9404) {
  const padded = n % 25 === 0;
  const b = new Uint8Array(384 + padded);
  const view = new DataView(b.buffer);
  view.setUint32(0, header | (padded << 9));
  view.setUint32(100, n);
  return b;
}

/** The first packet, in which an encoder says how much silence it put `before`
 * the sound and `after` it. */
function tag(before, after) {
  const b = packet(1).fill(0, 4);
  b.set(new TextEncoder().encode('Info'), 36);
  b[43] = 15;
  b.set([before >> 4, ((before & 15) << 4) | (after >> 8), after & 255], 36 + 120 + 21);
  return b;
}

/** A name and a picture of over a megabyte in which another MP3 stands, and an
 * end of the old kind. */
const picture = () => {
  const b = new Uint8Array(10 + 80 * 128 * 128);
  b.set([73, 68, 51, 4, 0, 0, 0, 80, 0, 0]);
  for (let n = 1; n < 20; n++) b.set(packet(n, 0xfffb9004), 1000 + 417 * n);
  return b;
};
const end = new Uint8Array(128).fill(0xff).fill(32, 0, 60);

/** A browser's decoder, `late` frames late. */
const decoder = (late) => decoderOf({ codec: 'mp3', length: LENGTH, leans: 9, late, click: CLICK_AT,
  number: (data) => new DataView(data.buffer, data.byteOffset).getUint32(100) });

/** Three pages and a bit, in more than one look at the file. */
const [PACKETS, BEFORE, AFTER] = [2800, 576, 1000];
const packets = Array.from({ length: PACKETS }, (_, n) => packet(n));
const mix = () => new File([picture(), tag(BEFORE, AFTER), ...packets, end], 'mix.mp3');

test('pl1.media: a page of an MP3 is that of the whole file, in a browser that decodes late too', async (t) => {
  t.after(() => delete globalThis.AudioDecoder);
  const frames = PACKETS * LENGTH - BEFORE - AFTER;
  const said = [];
  for (const late of [0, 529]) {
    globalThis.AudioDecoder = decoder(late);
    // Another browser, which has yet to find out how late its decoder is.
    const format = await import(`../mp3.js?late=${late}`);
    const sound = await format.open(mix());
    assert.deepEqual([sound.frames, sound.rate, sound.channels], [frames, RATE, 2]);
    const { hash, loose, wave, header } = await bring({ format, ...sound }, new Sounds(new Disk()));
    assert.equal(loose, false);
    assert.deepEqual([...new Uint32Array(header.slice(4).buffer)], [RATE, 2, frames]);
    said.push([hash, wave]);
    await whole(format, sound, BEFORE);
  }
  assert.deepEqual(said[0], said[1], 'one name and one wave in every browser');

  // The same as a WAV, which the engine's own reader takes whole.
  const { wave } = await decode(wavOf(frames, RATE, BEFORE), { seconds: 240, bytes: 1e8 });
  assert.deepEqual(said[0][1], wave);
});

test('pl1.media: the engine plays the pages of an MP3, from the disk and from its file', async (t) => {
  globalThis.AudioDecoder = decoder(529);
  t.after(() => delete globalThis.AudioDecoder);
  await plays(t, mix(), BEFORE);
});

test('pl1.media: what is no MP3, or one a page cannot be made of, goes the old way', async (t) => {
  const few = (...more) => new File([...packets.slice(0, 50), ...more], 'a.mp3');
  assert.equal(await soundOf(few()), undefined, 'this browser has no decoder');
  globalThis.AudioDecoder = decoder(0);
  t.after(() => delete globalThis.AudioDecoder);
  assert.equal((await soundOf(few())).frames, 50 * LENGTH);
  assert.equal((await soundOf(few(end, end))).frames, 50 * LENGTH, 'what follows the sound');
  assert.equal((await soundOf(few(new Uint8Array(50), packets[50], new Uint8Array(900)))).frames, 50 * LENGTH, 'one by chance');
  assert.equal((await soundOf(few(packets[50].subarray(0, 200)))).frames, 50 * LENGTH, 'cut short');
  assert.equal(await soundOf(few(packet(50, 0xfffb9004))), undefined, 'another rate half way');
  assert.equal(await soundOf(few(packet(50, 0xfffb94c4))), undefined, 'one channel from there on');
  assert.equal(await soundOf(new File([new Uint8Array(3e6), ...packets.slice(0, 50)], 'a.m4a')), undefined, 'a few that look like it');
  assert.equal(await soundOf(new File([packets[0], new Uint8Array(1e5), packets[1], packets[2], new Uint8Array(1e5)], 'a.ogg')), undefined);
  assert.equal(await soundOf(new File([], 'a.mp3')), undefined);
  assert.equal(await soundOf(new File(['ID3 and the rest'], 'a.mp3')), undefined, 'a name longer than the file');
  globalThis.AudioDecoder.prototype.flush = async () => { throw new DOMException('Decoding error.', 'EncodingError'); };
  await assert.rejects(bring(await soundOf(few()), new Sounds(new Disk())), { message: WORDS.SOUND_UNREAD }, 'a damaged one');
  globalThis.AudioDecoder.isConfigSupported = async () => { throw new TypeError('mp3'); };
  assert.equal(await soundOf(few()), undefined, 'a decoder without MP3');
});
