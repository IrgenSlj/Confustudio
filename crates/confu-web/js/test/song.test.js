// The song as a file (`pattern.E1`): what the interface hands over goes
// into a `.confu` file and back through the real modules, in one undo step.

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { WHAT, open as opened, pack as packed, read, save } from '../song.js';
import { Sounds } from '../sounds.js';
import { Module } from '../ui.js';
import { WORDS } from '../words.js';
import { Disk } from './disk.js';
import { input, served } from './site.js';

const load = (name) => new WebAssembly.Instance(new WebAssembly.Module(served(name)), {}).exports;
const files = () => load('confu_file.wasm');
const song = input('song.json').toString('utf8');
const saves = fileURLToPath(new URL('../../../../tests/project/', import.meta.url));

/** The record the interface writes to save `json` as `name`. */
function record(name, json, track = 0) {
  const [n, s] = [name, json].map((t) => new TextEncoder().encode(t));
  const bytes = new Uint8Array(8 + n.length + s.length);
  const v = new DataView(bytes.buffer);
  v.setUint32(0, track, true);
  v.setUint32(4, n.length, true);
  bytes.set(n, 8);
  bytes.set(s, 8 + n.length);
  return bytes;
}

/** A song's file and its opening, where no recording is to be had. */
const pack = async (from, w) => (await packed(from, { packed: async () => undefined }, w)).file;
const open = (file, w) => opened(file, async () => assert.fail('no recording'), w);

const text = (bytes) => new TextDecoder().decode(bytes);

test('project.exports-current-song-imports-separate-copy: a song goes out as a file and comes back the same', async () => {
  const w = files();
  const file = await pack(record('Nächte.confu', song), w);
  assert.equal(file.name, 'Nächte.confu');
  const back = await open(file, w);
  assert.deepEqual([back.what, JSON.parse(text(back.song))], [WHAT.SONG, JSON.parse(song)]);

  const module = new Module(load('confu_app.wasm'));
  module.open(song);
  assert.doesNotThrow(() => module.import(back.song, back.what));
  assert.throws(() => module.import(new TextEncoder().encode('{}'), WHAT.SONG), /version/);
});

test('pattern.E1: a song of any earlier version opens, and a newer one says so', async () => {
  const w = files();
  const names = readdirSync(saves).filter((n) => /^v\d+\.json$/.test(n));
  assert.ok(names.length > 5);
  for (const name of names) {
    const { what, song: now } = await open(new File([readFileSync(join(saves, name))], name), w);
    assert.equal(what, WHAT.SONG, name);
    assert.equal(JSON.parse(text(now)).version, JSON.parse(song).version, name);
  }
  const later = JSON.stringify({ ...JSON.parse(song), version: 99 });
  assert.equal((await open(new File([later], 'later.json'), w)).what, WHAT.NEWER);
});

test('pattern.E1: another file says why and the module goes on', async () => {
  const w = files();
  await assert.rejects(open(new File(['RIFF'], 'a.wav'), w), { message: 'This is not a CONFUstudio song or track.' });
  const file = await pack(record('a.confu', song), w);
  const cut = file.slice(0, file.size - 9);
  await assert.rejects(open(new File([cut], 'a.confu'), w), /^Error: The file cannot be read: /);
  const long = { size: 0, arrayBuffer: async () => new ArrayBuffer((64 << 20) + 1) };
  await assert.rejects(open(long, w), { message: WORDS.LONG_SONG });
  assert.equal((await open(file, w)).what, WHAT.SONG);
});

test('project.track-exported-from-instrument-panel-imports: a track goes out as a file and joins a song', async () => {
  const w = files();
  const file = await pack(record('Kick.confu', song, 1), w);
  const back = await open(file, w);
  assert.equal(back.what, WHAT.TRACK);
  const module = new Module(load('confu_app.wasm'));
  module.open(song);
  assert.doesNotThrow(() => module.import(back.song, back.what));
});

/** A recording of one sample as the engine takes it: its key, then its canonical bytes. */
const take = (sample) => {
  const pcm = Buffer.alloc(20);
  pcm.write('CFP1');
  [48_000, 1, 1].forEach((word, i) => pcm.writeUInt32LE(word, 4 + 4 * i));
  pcm.writeFloatLE(sample, 16);
  const key = createHash('sha256').update(pcm).digest();
  return { hash: key.toString('hex'), bytes: new Uint8Array([...key, ...pcm]) };
};

test('pattern.E1: a song takes its recordings along, one at a time, and says how many it could not', async () => {
  const w = files();
  const takes = [0.5, -1.5].map(take);
  const gone = take(0.25);
  const recordings = [...takes, gone].map(({ hash }, i) => ({ id: i, hash, name: `take ${i}`, bytes: 20 }));
  const json = JSON.stringify({ ...JSON.parse(song), recordings });
  const store = new Map(takes.map(({ hash, bytes }) => [hash, bytes.subarray(32)]));
  const disk = { get: (name) => store.get(name), put: (name, bytes) => store.set(name, bytes) };
  const sounds = Object.assign(new Sounds(), {
    get: async (_, ask) => ask(disk),
    put: async (bytes, { hash }) => disk.put(hash, bytes),
  });
  const { file, lacks } = await packed(record('a.confu', json), sounds, w);
  assert.equal(lacks, 1);
  // Kept as they were packed, they go into the next file without their PCM.
  takes.forEach(({ hash }) => store.set(hash, undefined));
  const again = await packed(record('a.confu', json), sounds, w);
  assert.deepEqual(await again.file.bytes(), await file.bytes());

  const kept = [];
  const back = await opened(file, async (sound) => kept.push(sound), files());
  assert.deepEqual(JSON.parse(text(back.song)).recordings.map((r) => r.hash).sort(), recordings.map((r) => r.hash).sort());
  const order = (list) => list.map((b) => Buffer.from(b).toString('hex')).sort();
  assert.deepEqual(order(kept), order(takes.map((t) => t.bytes)));
  await assert.rejects(opened(file, async () => Promise.reject(new Error('full')), w), { message: 'full' });
});

test('pattern.E1: a song is packed in a worker of its own, which ends, and says why it could not', async (t) => {
  const links = [];
  t.mock.method(URL, 'createObjectURL', (file) => links.push(file) && 'blob:test');
  t.mock.method(URL, 'revokeObjectURL', () => {});
  t.mock.method(globalThis, 'setTimeout', () => 0);
  globalThis.document = { createElement: () => ({ click() {} }) };
  t.after(() => delete globalThis.document);
  let ended = 0;
  const worker = (data) => ({
    postMessage(job) {
      this.job = job;
      queueMicrotask(() => this.onmessage({ data }));
    },
    terminate: () => ended++,
  });
  const from = record('a.confu', song);
  const file = new File(['packed'], 'a.confu');
  const good = worker({ file, lacks: 2 });
  assert.deepEqual(await save(from, good), { name: 'a.confu', lacks: 2 });
  assert.deepEqual([good.job, links], [from, [file]]);
  await assert.rejects(save(from, worker({ error: 'Too long.' })), { message: 'Too long.' });
  assert.deepEqual([ended, links.length], [2, 1]);
});

test('pattern.E1: a song is saved with its recordings and opened again, each in a worker', async (t) => {
  const module = served('confu_file.wasm');
  const saved = [];
  const revoked = [];
  t.mock.timers.enable({ apis: ['setTimeout'] });
  t.mock.method(globalThis, 'fetch', async () => new Response(module, { headers: { 'content-type': 'application/wasm' } }));
  t.mock.method(URL, 'createObjectURL', (file) => saved.push(file) && 'blob:test');
  t.mock.method(URL, 'revokeObjectURL', (url) => revoked.push(url));
  let disk;
  let started = 0;
  /** The worker's module, run on this side. */
  class Worker {
    async postMessage(data) {
      globalThis.postMessage = (answer) => this.onmessage({ data: answer });
      // A new one each time, as a worker is.
      await import(`../packer.js?${++started}`);
      globalThis.onmessage({ data });
    }

    terminate() {}
  }
  const browser = () => (globalThis.indexedDB = disk = new Disk());
  Object.assign(globalThis, { Worker, document: { createElement: () => ({ click() {} }) } });
  t.after(() => ['Worker', 'indexedDB', 'document', 'onmessage', 'postMessage'].forEach((name) => delete globalThis[name]));

  const kept = take(0.5);
  browser();
  await new Sounds(disk).keep(kept.bytes);
  const recordings = [kept, take(0.25)].map(({ hash }, i) => ({ id: i, hash, name: `take ${i}`, bytes: 20 }));
  const json = JSON.stringify({ ...JSON.parse(song), recordings });
  assert.deepEqual(await save(record('a.confu', json)), { name: 'a.confu', lacks: 1 });
  await assert.rejects(save(record('a.confu', '{}')), /version|song/i);
  t.mock.timers.tick(59_999);
  assert.deepEqual(revoked, []);
  t.mock.timers.tick(1);
  assert.deepEqual(revoked, ['blob:test']);
  t.mock.timers.tick(60_000);
  assert.deepEqual(revoked, ['blob:test']);

  // In another browser, which has none of its recordings.
  browser();
  const back = await read(saved[0]);
  assert.deepEqual([back.what, back.sounds], [WHAT.SONG, [kept.hash]]);
  assert.deepEqual(JSON.parse(text(back.song)).recordings.map((r) => r.hash).sort(), recordings.map((r) => r.hash).sort());
  assert.deepEqual(Buffer.from(await new Sounds(disk).find(kept.hash)), Buffer.from(kept.bytes));
  await assert.rejects(read(new File(['RIFF'], 'a.wav')), { message: 'This is not a CONFUstudio song or track.' });
});
