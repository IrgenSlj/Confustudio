// The song as a sound file: what the page renders is the file the command
// line writes, and the export can be stopped, saved and shared.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { crc32 } from 'node:zlib';
import { Export, read, rendered } from '../export.js';
import { records } from '../host.js';
import { render } from '../render.js';
import { input, served } from './site.js';

const RATE = 48_000;
const TAIL = 4 * RATE;

test('capture.exports-arrangement-stereo-24-bit-wav: the page writes the native export byte for byte', async (t) => {
  t.mock.method(globalThis, 'fetch', async (file) => new Response(served(file)));
  const native = input('native-export.wav');
  const v = new DataView(native.buffer, native.byteOffset, native.byteLength);
  const tag = (at) => native.toString('latin1', at, at + 4);
  let data = 12;
  while (tag(data) !== 'data') data += 8 + v.getUint32(data + 4, true);
  const frames = v.getUint32(data + 4, true) / 6;
  const told = [];
  const wav = await render(
    {
      play: frames - TAIL,
      tail: TAIL,
      rate: RATE,
      start: new Uint8Array(records.play()),
      stop: new Uint8Array(records.stop()),
      patch: new Uint8Array(input('patch.json')),
    },
    (percent) => told.push(percent),
  );
  const ours = Buffer.from(await wav.arrayBuffer());
  assert.equal(ours.length, native.length);
  const first = ours.findIndex((byte, i) => byte !== native[i]);
  assert.equal(first, -1, `differs from byte ${first}`);
  assert.ok(native.subarray(data + 8).some((byte) => byte !== 0), 'the reference is not silence');
  assert.deepEqual(told, told.toSorted((a, b) => a - b));
  assert.equal(new Set(told).size, told.length, 'each percent once');
  assert.ok(told.at(-1) >= 99);
});

test('pattern.E2: an export plays the song\'s sounds from the store, and refuses a song that lacks one', async (t) => {
  t.mock.method(globalThis, 'fetch', async (file) => new Response(served(file)));
  const frames = RATE;
  const sound = new Uint8Array(48 + 4 * frames);
  const v = new DataView(sound.buffer);
  sound.fill(0x55, 0, 32);
  sound.set(new TextEncoder().encode('CFP1'), 32);
  [RATE, 1, frames].forEach((n, i) => v.setUint32(36 + 4 * i, n, true));
  for (let i = 0; i < frames; i++) v.setFloat32(48 + 4 * i, 0.25, true);
  const patch = new TextEncoder().encode(JSON.stringify({
    tempo: 120,
    modules: [{ slot: 0, type: 'confu.deck', params: { play: 1 }, data: [[0, ...Array(16).fill(0x5555)]] }],
    cables: [],
    output: [0, 'l', 'r'],
    assets: { ['55'.repeat(32)]: sound.length - 32 },
  }));
  const song = { play: RATE / 2, tail: 0, rate: RATE, start: new Uint8Array(records.play()), stop: new Uint8Array(records.stop()), patch };
  const wav = Buffer.from(await (await render(song, () => {}, async (hash) => hash === '55'.repeat(32) && sound)).arrayBuffer());
  const last = wav.readIntLE(wav.indexOf('data') + 8 + 6 * (RATE / 2 - 1), 3) / 2 ** 23;
  assert.ok(Math.abs(last - 0.25) < 1e-4, `the sound plays: ${last}`);
  await assert.rejects(render(song, () => {}, async () => undefined), /not in this browser/);
});

test('capture.stems: the page packs each stem as a float WAV that starts with the mix, and leaves out the silent', async (t) => {
  t.mock.method(globalThis, 'fetch', async (file) => new Response(served(file)));
  const native = input('native-export.wav');
  const patch = JSON.parse(input('patch.json'));
  // The program itself: what the mix has, before it is made 24-bit.
  const [slot] = patch.output;
  const place = (slot, channel, name) => {
    const text = new TextEncoder().encode(name);
    return Buffer.concat([new Uint8Array(Int32Array.of(slot, channel, text.length).buffer), text]);
  };
  const frames = RATE;
  const zip = Buffer.from(await (await render({
    play: frames, tail: 0, rate: RATE,
    start: new Uint8Array(records.play()),
    stop: new Uint8Array(records.stop()),
    patch: new Uint8Array(input('patch.json')),
    stems: new Uint8Array(Buffer.concat([place(slot, -1, 'Säng stems/01 All'), place(9999, -1, 'Säng stems/02 None')])),
  }, () => {})).arrayBuffer());

  assert.equal(zip.readUInt32LE(0), 0x04034b50);
  const named = 30 + zip.readUInt16LE(26);
  assert.equal(zip.toString('utf8', 30, named), 'Säng stems/01 All.wav');
  const size = zip.readUInt32LE(22);
  const wav = zip.subarray(named, named + size);
  assert.equal(zip.readUInt32LE(14), crc32(wav));
  assert.equal(size, 58 + 8 * frames, 'a whole float WAV');
  const end = zip.length - 22;
  assert.equal(zip.readUInt32LE(end), 0x06054b50);
  assert.equal(zip.readUInt16LE(end + 10), 1, 'nothing for what never sounds');
  assert.equal(zip.readUInt32LE(zip.readUInt32LE(end + 16)), 0x02014b50);

  // The native export plays on, and the master hears a stop a little early.
  let far = 0;
  const data = native.indexOf('data') + 8;
  for (let i = 0; i < 2 * (frames - 512); i++) {
    far = Math.max(far, Math.abs(wav.readFloatLE(58 + 4 * i) - native.readIntLE(data + 3 * i, 3) / 2 ** 23));
  }
  assert.ok(far < 2 ** -23, `frame for frame the mix: ${far}`);
});

/** `App::export_job`, as crates/confu-app/src/app/export.rs lays it out. */
function job(name) {
  const parts = [new TextEncoder().encode(name), Uint8Array.of(1), Uint8Array.of(2), Uint8Array.of(3, 4)];
  const u32 = (n) => new Uint8Array(Uint32Array.of(n).buffer);
  const all = [u32(10), u32(20), u32(RATE), ...parts.flatMap((part) => [u32(part.length), part])];
  return new Uint8Array(Buffer.concat(all));
}

function started(name) {
  const worker = {
    postMessage(message) { this.job = message; },
    terminate() { this.ended = true; },
  };
  const heard = { states: [], errors: [] };
  const sound = new Export(job(name), {
    onstate: (...state) => heard.states.push(state),
    onerror: (why) => heard.errors.push(why),
    worker: () => worker,
  });
  return { sound, worker, heard };
}

test('an export hands its worker the job, counts, and can be stopped', () => {
  const { sound, worker, heard } = started('Night.wav');
  assert.deepEqual(worker.job, {
    play: 10, tail: 20, rate: RATE,
    start: Uint8Array.of(1), stop: Uint8Array.of(2), patch: Uint8Array.of(3, 4),
  });
  assert.equal(sound.name, 'Night.wav');
  worker.onmessage({ data: { percent: 7 } });
  assert.deepEqual(heard.states, [[1, 7]]);
  sound.stop();
  assert.ok(worker.ended);
});

test('sampler.drums-recorded: the page has the file of a render for itself, or why not', async () => {
  const made = (data) => {
    const worker = { postMessage() {}, terminate() {} };
    const file = rendered(job('Dub.wav'), { worker: () => worker });
    worker.onmessage({ data: { percent: 50 } });
    worker.onmessage({ data });
    return file;
  };
  assert.equal((await made({ wav: new Blob(['x']) })).name, 'Dub.wav');
  await assert.rejects(made({ error: 'No.' }), /No\./);
});

test('capture.stems: a job that lists stems hands the list on', () => {
  assert.equal(read(job('Night.wav')).stems, undefined);
  const listed = read(new Uint8Array([...job('Night stems.zip'), 7, 8, 9]));
  assert.deepEqual(listed.stems, Uint8Array.of(7, 8, 9));
});

test('an export that fails says why and is over', () => {
  const { worker, heard } = started('Night.wav');
  worker.onmessage({ data: { error: 'No.' } });
  assert.deepEqual(heard, { states: [[0, 0]], errors: ['No.'] });
  assert.ok(worker.ended);
});

test('a phone shares the file, which stays ready when the sheet is dismissed', async (t) => {
  const { sound, worker, heard } = started('Night.wav');
  worker.onmessage({ data: { wav: new Blob(['x']) } });
  assert.deepEqual(heard.states, [[2, 100]]);
  let answer = () => Promise.reject(new DOMException('', 'AbortError'));
  const shared = [];
  // Not `t.mock.property`: on `navigator` it never ends (Node 26).
  const own = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  const phone = {
    canShare: () => true,
    share: ({ files }) => {
      shared.push(files[0].name);
      return answer();
    },
  };
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: phone });
  globalThis.matchMedia = () => ({ matches: true });
  t.after(() => {
    Object.defineProperty(globalThis, 'navigator', own);
    delete globalThis.matchMedia;
  });
  await sound.save();
  assert.equal(heard.states.length, 1, 'still ready');
  answer = () => Promise.resolve();
  await sound.save();
  assert.deepEqual(shared, ['Night.wav', 'Night.wav']);
  assert.deepEqual(heard.states.at(-1), [0, 0]);
});
