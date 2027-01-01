// The store of recordings (`pattern.E2`) over a stand-in for the database;
// the browser journeys use the real one.

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { Sounds } from '../sounds.js';
import { decode as decodeWav, study as studyPcm, wavOf } from '../importer.js';
import { decodeTake, rateOf, studyTake } from '../take.js';
import { Disk } from './disk.js';
import { served } from './site.js';

/** A file whose sound is all but its first byte, which stands for a header. */
const file = (name, ...bytes) => new File([new Uint8Array(bytes)], name);
let decodes = 0;
const decode = async (from) => {
  decodes++;
  const pcm = new Uint8Array(await from.arrayBuffer()).subarray(1);
  return { bytes: new Uint8Array([...createHash('sha256').update(pcm).digest(), ...pcm]) };
};

test('pattern.E2: a sound is kept once however many files it came in, a file is decoded once, and both outlive the page', async () => {
  const disk = new Disk();
  const first = new Sounds(disk);
  const kick = await first.import(file('kick.wav', 1, 10, 20, 30), decode);
  assert.deepEqual([kick.name, kick.bytes, kick.hash.length], ['kick.wav', 3, 64]);

  const later = new Sounds(disk);
  const again = await later.import(file('copy.wav', 1, 10, 20, 30), decode);
  assert.deepEqual([again, decodes], [{ ...kick, name: 'copy.wav' }, 1], 'the same file is not decoded again');
  const other = await later.import(file('kick 2.wav', 2, 10, 20, 30), decode);
  assert.deepEqual([other.hash, decodes, disk.stores.get('pcm').size], [kick.hash, 2, 1], 'another file of the same sound adds none');

  const found = await later.find(kick.hash);
  assert.equal(Buffer.from(found.subarray(0, 32)).toString('hex'), kick.hash);
  assert.deepEqual([...found.subarray(32)], [10, 20, 30]);
  assert.equal(await later.find('00'.repeat(32)), undefined);
});

test('pattern.E2: a full disk refuses a sound and keeps none of it', async () => {
  const disk = new Disk();
  const sounds = new Sounds(disk);
  disk.full = true;
  await assert.rejects(sounds.import(file('kick.wav', 1, 2), decode), { name: 'QuotaExceededError' });
  assert.deepEqual([...disk.stores.values()].map((store) => store.size), [0, 0]);
  disk.full = false;
  await sounds.import(file('kick.wav', 1, 2), decode);
  assert.deepEqual([...disk.stores.values()].map((store) => store.size), [1, 1]);
});

test('pattern.E2: a sound is packed for a song file once, and each time where the disk is full', async () => {
  const disk = new Disk();
  const { hash } = await new Sounds(disk).import(file('kick.wav', 1, 10, 20, 30), decode);
  const packs = [];
  const pack = (pcm) => packs.push([...pcm]) && new Uint8Array([7, 8]);
  const made = new Uint8Array([...Buffer.from(hash, 'hex'), 7, 8]);
  disk.full = true;
  assert.deepEqual(await new Sounds(disk).packed(hash, pack), made);
  disk.full = false;
  assert.deepEqual(await new Sounds(disk).packed(hash, pack), made);
  assert.deepEqual(await new Sounds(disk).packed(hash, pack), made);
  assert.deepEqual(packs, [[10, 20, 30], [10, 20, 30]]);
  assert.deepEqual([...(await new Sounds(disk).find(hash)).subarray(32)], [10, 20, 30]);
  assert.equal(await new Sounds(disk).packed('00'.repeat(32), pack), undefined);
});

test('pattern.E2: on a full disk packed sounds make room, and no recording does', async () => {
  const disk = new Disk();
  const sounds = new Sounds(disk);
  const { hash } = await sounds.import(file('kick.wav', 1, 10), decode);
  await sounds.packed(hash, () => new Uint8Array([7]));
  disk.room = 2;
  const other = await sounds.import(file('snare.wav', 1, 20), decode);
  assert.deepEqual([...disk.stores.get('pcm').keys()], [hash, other.hash]);
  await assert.rejects(sounds.import(file('hat.wav', 1, 30), decode), { name: 'QuotaExceededError' });
  assert.deepEqual([...disk.stores.get('pcm').keys()], [hash, other.hash], 'both recordings stay');
  // Packing one for a file still works, though it is not kept.
  assert.deepEqual([...(await sounds.packed(hash, () => new Uint8Array([7]))).subarray(32)], [7]);
  assert.equal(disk.stores.get('pcm').size, 2);
});

test('pattern.E2: a sound out of a song file is kept once', async () => {
  const disk = new Disk();
  const sounds = new Sounds(disk);
  const pcm = [10, 20, 30];
  const bytes = new Uint8Array([...createHash('sha256').update(new Uint8Array(pcm)).digest(), ...pcm]);
  await sounds.keep(bytes);
  await sounds.keep(bytes);
  assert.deepEqual([...disk.stores.values()].map((store) => store.size), [1, 0]);
  assert.deepEqual(await new Sounds(disk).find(Buffer.from(bytes.subarray(0, 32)).toString('hex')), bytes);
});

test('pattern.E2: a device takes a sound as long as it has room for, and says how long that is', async (t) => {
  const module = served('confu_take.wasm');
  t.mock.method(globalThis, 'fetch', async () => new Response(module, { headers: { 'content-type': 'application/wasm' } }));
  /** `frames` of silence in 16-bit mono at 8 kHz. */
  const wav = (frames) => {
    const bytes = Buffer.alloc(44 + 2 * frames);
    bytes.write('RIFF');
    bytes.write('WAVEfmt ', 8);
    bytes.write('data', 36);
    [[4, 36 + 2 * frames], [16, 16], [24, 8000], [28, 16_000], [40, 2 * frames]].forEach(([at, n]) => bytes.writeUInt32LE(n, at));
    [[20, 1], [22, 1], [32, 2], [34, 16]].forEach(([at, n]) => bytes.writeUInt16LE(n, at));
    return new File([bytes], 'a.wav');
  };
  const room = { seconds: 60, bytes: 64 * 1024 * 1024 };
  assert.equal((await decodeWav(wav(480_000), room)).bytes.length, 48 + 4 * 480_000);
  // The wave comes beside the sound for a player's screen, and small for a list.
  const { bytes, wave, card } = await decodeWav(wav(8000), room);
  assert.equal(bytes.length, 48 + 4 * 8000);
  const [rate, frames, step, bars] = [0, 4, 8, 12].map((at) => new DataView(wave.buffer, wave.byteOffset).getUint32(at, true));
  // No bars, and in the top byte no key.
  assert.deepEqual([rate, frames, bars, wave.length], [8000, 8000, 0xff00_0000, 16 + 3 * Math.ceil(frames / step)]);
  assert.deepEqual([card.length, card[4]], [16 + 3 * 88, wave[4]]);
  await assert.rejects(decodeWav(wav(480_001), room), { message: 'This device takes a sound of up to 1 min.' });
  await assert.rejects(decodeWav(wav(10), { ...room, bytes: 50 }), { message: 'This device takes a sound of up to 1 min.' });
});

test('proto.flac-media: a compressed file is decoded once, at its own rate, into what a song file keeps exactly', async (t) => {
  const module = served('confu_take.wasm');
  t.mock.method(globalThis, 'fetch', async () => new Response(module, { headers: { 'content-type': 'application/wasm' } }));
  const [rates, made] = [[], []];
  let seconds = 1;
  const browser = {
    seconds: async () => seconds,
    decode: async (bytes, sampleRate) => {
      rates.push(sampleRate);
      const channels = [new Float32Array([0, 1.25, -0.5]), new Float32Array([0.3, 0, -1.25])];
      made.push(channels);
      return { numberOfChannels: 2, length: 3, sampleRate, getChannelData: (c) => channels[c] };
    },
  };
  const worker = () => ({
    postMessage(job, moved) {
      // As a worker gets it: what is handed over leaves the page.
      const { file, sound, room } = structuredClone(job, { transfer: moved });
      decodeWav(file ?? wavOf(sound), room).then((data) => this.onmessage({ data }), (e) => this.onmessage({ data: { error: e.message } }));
    },
    terminate() {},
  });
  const decode = (from) => decodeTake(from, worker, browser);
  // An MP3 frame's head: 44.1 kHz.
  const song = () => new File([new Uint8Array([0xff, 0xfb, 0x90, 0x00])], 'loop.mp3');
  const disk = new Disk();
  const { hash } = await new Sounds(disk).import(song(), decode);
  assert.equal((await new Sounds(disk).import(song(), decode)).hash, hash);
  const found = await new Sounds(disk).find(hash);
  assert.deepEqual(rates, [44_100], 'once, over a second load and a new page');
  assert.deepEqual(made[0].map((channel) => channel.length), [0, 0], 'the sound is handed over, not copied');
  const view = new DataView(found.buffer, found.byteOffset + 32);
  assert.equal(view.getUint32(4, true), 44_100);
  const heard = Array.from({ length: 6 }, (_, i) => view.getFloat32(16 + 4 * i, true));
  assert.deepEqual([Math.max(...heard), Math.min(...heard)], [1 - 2 ** -23, -1], 'an overshoot is turned down, not cut');
  assert.ok(heard.every((x) => Number.isInteger(x * 2 ** 23)), 'whole steps of 24 bits');

  seconds = 3600;
  await assert.rejects(decode(song()), /takes a sound of up to/);
  assert.equal(rates.length, 1, 'nothing that long is decoded');
  seconds = 0;
  browser.decode = async () => { throw new DOMException('no', 'EncodingError'); };
  await assert.rejects(decode(song()), { message: 'This browser cannot read that file.' });
});

test('proto.flac-media: a file tells the rate it was made in', () => {
  const at = (length, ...parts) => {
    const bytes = Buffer.alloc(length);
    for (const [where, what] of parts) Buffer.from(what).copy(bytes, where);
    return new Uint8Array(bytes);
  };
  const mp3 = [0xff, 0xf3, 0x94, 0];
  const cases = {
    'MP3 of half rate': [at(8, [0, mp3]), 24_000],
    'MP3 behind a tag': [at(300, [0, 'ID3'], [8, [1, 2]], [140, [0xff, 0xfb, 0x90, 0]]), 44_100],
    FLAC: [at(40, [0, 'fLaC'], [18, [0x17, 0x70, 0x03]]), 96_000],
    Vorbis: [at(60, [0, 'OggS'], [26, [1]], [28, '\x01vorbis'], [40, [0x44, 0xac]]), 44_100],
    Opus: [at(60, [0, 'OggS'], [26, [1]], [28, 'OpusHead']), 48_000],
    M4A: [at(200, [4, 'ftypmp42'], [100, 'mp4a'], [128, [0xac, 0x44]]), 44_100],
    'M4A with its top apart': [at(200, [4, 'ftypmp42'], [100, 'mp4a'], [128, [0x56, 0x22]]), 44_100],
    // Over 65,535 the place in the common part holds half of it.
    ALAC: [at(200, [4, 'ftypM4A '], [100, 'alac'], [128, [0xbb, 0x80]], [136, 'alac'], [164, [0, 1, 0x77, 0]]), 96_000],
    'ALAC of a low rate': [at(200, [4, 'ftypM4A '], [100, 'alac'], [128, [0x56, 0x22]], [136, 'alac'], [164, [0, 0, 0x56, 0x22]]), 22_050],
    'M4A whose sound comes first and spells it': [at(400, [0, [0, 0, 0, 16]], [4, 'ftypmp42'], [16, [0, 0, 0, 100]], [20, 'mdat'], [30, 'mp4a'], [58, [0x1f, 0x40]], [200, 'mp4a'], [228, [0xbb, 0x80]]), 48_000],
    AIFF: [at(60, [0, 'FORM'], [8, 'AIFFCOMM'], [28, [0x40, 0x0e, 0xac, 0x44]]), 44_100],
    'AIFF behind a note': [at(80, [0, 'FORM'], [8, 'AIFCANNO'], [19, [5]], [26, 'COMM'], [42, [0x40, 0x0f, 0xbb, 0x80]]), 96_000],
    'AAC frames': [at(8, [0, [0xff, 0xf1, 0x50, 0x80]]), 44_100],
    'anything else': [at(8), 48_000],
  };
  for (const [name, [bytes, rate]] of Object.entries(cases)) assert.equal(rateOf(bytes), rate, name);
});

test('sampler.wave: the page studies a recording as the screen reads it, and says why it cannot', async (t) => {
  const module = served('confu_take.wasm');
  t.mock.method(globalThis, 'fetch', async () => new Response(module, { headers: { 'content-type': 'application/wasm' } }));
  const frames = 48_000;
  const pcm = Buffer.alloc(16 + 4 * frames);
  pcm.write('CFP1');
  [48_000, 1, frames].forEach((n, i) => pcm.writeUInt32LE(n, 4 + 4 * i));
  // Two clicks, the second half as loud.
  [[0, 0.8], [24_000, 0.4]].forEach(([at, level]) => {
    for (let i = 0; i < 2_000; i++) pcm.writeFloatLE((i % 40 < 20 ? level : -level) * (1 - i / 2_000), 16 + 4 * (at + i));
  });
  const study = new DataView((await studyPcm(pcm)).buffer);
  const word = (n) => study.getUint32(4 * n, true);
  assert.deepEqual([word(0), word(1)], [48_000, frames]);
  assert.equal(word(3), 2, 'both clicks');
  assert.ok(word(4) === 0 && Math.abs(word(6) - 24_000) <= 48, `${word(6)}`);
  await assert.rejects(studyPcm(pcm.subarray(0, 100)), /sample/i);
});

test('sampler.wave: a worker answers one question and ends', async () => {
  let ended = 0;
  const worker = (data) => ({
    postMessage(job) {
      this.job = job;
      queueMicrotask(() => this.onmessage({ data }));
    },
    terminate: () => ended++,
  });
  const bytes = new Uint8Array([1, 2]);
  const good = worker({ bytes });
  assert.equal(await studyTake('ab', () => good), bytes);
  assert.deepEqual(good.job, { hash: 'ab' });
  assert.equal(await studyTake('ab', () => worker({ bytes: undefined })), undefined);
  await assert.rejects(decodeTake(new File(['RIFF'], 'kick.wav'), () => worker({ error: 'Too long.' })), { message: 'Too long.' });
  assert.equal(ended, 3);
});

const drawn = (n) => ({ wave: new Uint8Array([n, n]), card: new Uint8Array([n]) });

test('studio.library: the recordings are listed once each, the newest first, and same names get a number', async () => {
  const disk = new Disk();
  const sounds = new Sounds(disk);
  let n = 0;
  const decoded = async (from) => ({ ...(await decode(from)), ...drawn(++n) });
  const one = await sounds.import(file('take.wav', 1, 10), decoded);
  const two = await sounds.import(file('take.wav', 1, 20), decoded);
  await sounds.import(file('again.wav', 2, 10), decoded);
  const three = await sounds.import(file('take.wav', 1, 30), decoded);
  assert.deepEqual([one, two, three].map(({ name }) => name), ['take.wav', 'take 2.wav', 'take 3.wav']);
  const list = await new Sounds(disk).list();
  assert.deepEqual(list.map(({ name, card }) => [name, ...card]), [['take 3.wav', 4], ['take 2.wav', 2], ['take.wav', 1]]);
});

test('studio.library: a player gets a recording with its wave, drawn once where the browser has none', async () => {
  const disk = new Disk();
  const { hash } = await new Sounds(disk).import(file('kick.wav', 1, 10, 20), decode);
  let draws = 0;
  const draw = async (of) => {
    draws++;
    assert.equal(of, hash);
    return drawn(7);
  };
  disk.full = true;
  assert.deepEqual([...(await new Sounds(disk).take(hash, draw)).wave], [7, 7], 'also on a full disk');
  disk.full = false;
  for (let i = 0; i < 2; i++) {
    const take = await new Sounds(disk).take(hash, draw);
    assert.deepEqual([take.name, ...take.bytes.subarray(32), ...take.wave], ['kick.wav', 10, 20, 7, 7]);
  }
  assert.equal(draws, 2);
  assert.deepEqual([...(await new Sounds(disk).list())[0].card], [7]);
  assert.equal(await new Sounds(disk).take('00'.repeat(32), draw), undefined);
});

test('pl1.key-display: a recording kept before keys were told gets its own, and keeps its bars', async () => {
  const disk = new Disk();
  const old = (n) => new Uint8Array(20).fill(n).fill(0, 15, 16);
  const { hash } = await new Sounds(disk).import(file('set.wav', 1, 10, 20), async (from) => ({
    ...(await decode(from)), wave: old(3), card: old(4),
  }));
  let draws = 0;
  const draw = async () => {
    draws++;
    return { wave: new Uint8Array(20).fill(9), card: new Uint8Array(20).fill(9) };
  };
  const keyed = (n) => [...new Uint8Array(20).fill(n).fill(9, 15, 16)];
  for (let i = 0; i < 2; i++) assert.deepEqual([...(await new Sounds(disk).take(hash, draw)).wave], keyed(3));
  assert.deepEqual([...(await new Sounds(disk).list())[0].card], keyed(4));
  assert.equal(draws, 1, 'listened to once');
});
