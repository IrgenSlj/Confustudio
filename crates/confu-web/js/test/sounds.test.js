// The store of recordings (`pattern.E2`) over a stand-in for the database;
// the browser journeys use the real one.

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { Sounds } from '../sounds.js';
import { decode as decodeWav, study as studyPcm } from '../importer.js';
import { decodeTake, studyTake } from '../take.js';

/** As much of a database as the store asks for; what it holds outlives the
 * page. `full` makes every write fail. */
class Disk {
  constructor() {
    this.stores = new Map();
    this.full = false;
  }

  open() {
    const asked = {};
    const later = (request, result) => {
      queueMicrotask(() => {
        request.result = result;
        request.onsuccess?.();
      });
      return request;
    };
    const db = {
      createObjectStore: (name) => this.stores.set(name, new Map()),
      close() {},
      transaction: () => {
        const puts = [];
        const tx = {
          objectStore: (name) => ({
            get: (key) => later({}, this.stores.get(name).get(key)),
            count: (key) => later({}, Number(this.stores.get(name).has(key))),
            put: (value, key) => puts.push([name, key, structuredClone(value)]),
          }),
          commit: () => queueMicrotask(() => {
            if (this.full) {
              tx.error = new DOMException('test', 'QuotaExceededError');
              return tx.onabort();
            }
            for (const [name, key, value] of puts) this.stores.get(name).set(key, value);
            tx.oncomplete();
          }),
        };
        return tx;
      },
    };
    queueMicrotask(() => {
      asked.result = db;
      if (!this.stores.size) asked.onupgradeneeded();
      asked.onsuccess();
    });
    return asked;
  }
}

/** A file whose sound is all but its first byte, which stands for a header. */
const file = (name, ...bytes) => new File([new Uint8Array(bytes)], name);
let decodes = 0;
const decode = async (from) => {
  decodes++;
  const pcm = new Uint8Array(await from.arrayBuffer()).subarray(1);
  return new Uint8Array([...createHash('sha256').update(pcm).digest(), ...pcm]);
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
  const module = readFileSync(join(process.env.CONFU_SITE, 'confu_take.wasm'));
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
  assert.equal((await decodeWav(wav(480_000), room)).length, 48 + 4 * 480_000);
  await assert.rejects(decodeWav(wav(480_001), room), { message: 'This device takes a WAV of up to 1 min.' });
  await assert.rejects(decodeWav(wav(10), { ...room, bytes: 50 }), { message: 'This device takes a WAV of up to 1 min.' });
});

test('sampler.wave: the page studies a recording as the screen reads it, and says why it cannot', async (t) => {
  const module = readFileSync(join(process.env.CONFU_SITE, 'confu_take.wasm'));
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
  assert.equal(await studyTake('ab', good), bytes);
  assert.deepEqual(good.job, { hash: 'ab' });
  assert.equal(await studyTake('ab', worker({ bytes: undefined })), undefined);
  await assert.rejects(decodeTake(file('kick.wav', 1), worker({ error: 'Too long.' })), { message: 'Too long.' });
  assert.equal(ended, 3);
});
