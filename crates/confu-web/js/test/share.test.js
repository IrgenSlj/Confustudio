// SHARE on the real engine and WAV writer: a take from a bar line to a bar
// line, ended early, sent on, and what a page that falls behind gets.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Audio, records } from '../host.js';
import { decode } from '../importer.js';
import { STATE, TO, Take } from '../share.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle } from './fake-audio.js';
import { input, served, worklet } from './site.js';

const wasm = new Uint8Array(served('confu_web.wasm')).buffer;
const module = new WebAssembly.Module(wasm);
const patch = input('patch.json').toString();
globalThis.AudioWorkletNode = FakeAudioWorkletNode;

/** The song loaded and stopped, and a take of `bars` asked for. */
async function asked(t, bars, play = async () => true) {
  t.mock.method(globalThis, 'fetch', async (file) => new Response(served(file)));
  const context = new FakeAudioContext();
  await context.audioWorklet.addModule(worklet);
  const audio = new Audio(context, wasm, module, () => patch, context.devices);
  await audio.boot();
  t.after(() => audio.close());
  let loaded = false;
  audio.load(patch).then(() => (loaded = true));
  while (!loaded) await run(context, 1);
  const states = [];
  const errors = [];
  const take = new Take(bars, audio, { onstate: (...s) => states.push(s), onerror: (why) => errors.push(why), play });
  await take.begun;
  return { context, audio, take, states, errors };
}

async function run(context, quanta) {
  for (let done = 0; done < quanta; done += 8) {
    context.render(Math.min(8, quanta - done));
    await settle();
  }
}

async function until(context, done) {
  for (let i = 0; i < 4000 && !done(); i++) await run(context, 8);
  assert.ok(done(), 'it came');
}

/** The format, frames, marks and bar lines of a WAV. */
async function look(file) {
  const bytes = Buffer.from(await file.arrayBuffer());
  const found = { cues: [] };
  assert.equal(bytes.toString('latin1', 0, 4), 'RIFF');
  assert.equal(bytes.readUInt32LE(4), bytes.length - 8, 'the file is as long as it says');
  for (let at = 12; at < bytes.length; ) {
    const [id, len, body] = [bytes.toString('latin1', at, at + 4), bytes.readUInt32LE(at + 4), at + 8];
    if (id === 'fmt ') Object.assign(found, { channels: bytes.readUInt16LE(body + 2), rate: bytes.readUInt32LE(body + 4), bits: bytes.readUInt16LE(body + 14) });
    if (id === 'data') Object.assign(found, { frames: len / 6, loud: bytes.subarray(body, body + len).some((b) => b) });
    if (id === 'cue ') found.cues = Array.from({ length: bytes.readUInt32LE(body) }, (_, i) => bytes.readUInt32LE(body + 4 + 24 * i + 20));
    if (id === 'bars') found.grid = Array.from({ length: len / 4 }, (_, i) => bytes.readUInt32LE(body + 4 * i));
    at = body + len + (len & 1);
  }
  return found;
}

test('capture.share-bars: whole bars from a bar line, 24-bit, a mark at each', async (t) => {
  const { context, audio, take, states, errors } = await asked(t, 2);
  await run(context, 400);
  assert.deepEqual(states, [[STATE.WAITING, 0]], 'stopped, it waits for Play');
  audio.edit(records.play());
  await until(context, () => take.file);
  assert.deepEqual(states, [[STATE.WAITING, 0], [STATE.BAR, 1], [STATE.BAR, 2], [STATE.READY, 0]]);
  assert.deepEqual(errors, []);
  const { channels, rate, bits, frames, loud, cues } = await look(take.file);
  assert.deepEqual([channels, rate, bits, loud], [2, 48_000, 24, true]);
  assert.equal(cues.length, 2);
  assert.equal(cues[0], 0);
  assert.ok(Math.abs(frames - 2 * cues[1]) <= 1, `${frames} frames, the second bar at ${cues[1]}`);

  // It goes on a sampler track or PL-1, and stays while that refuses it.
  let takes = false;
  take.keep = async (file) => file === take.file && takes;
  await take.send(TO.TRACK);
  assert.equal(states.at(-1)[0], STATE.READY);
  take.play = async (file) => file === take.file && takes;
  await take.send(TO.PLAYER);
  assert.equal(states.at(-1)[0], STATE.READY);
  takes = true;
  await take.send(TO.PLAYER);
  assert.deepEqual([states.at(-1), take.file], [[STATE.IDLE, 0], undefined]);
});

test('studio.take-tempo: a take keeps its bars and their ticks, and a player reads them back', async (t) => {
  const { context, audio, take } = await asked(t, 2);
  audio.edit(records.play());
  await until(context, () => take.file);
  const { frames, cues, grid } = await look(take.file);
  assert.deepEqual(grid, [960, 0, 3840, cues[1], 3840, frames, 0], '960 ticks a beat, two bars and the end');
  const { wave } = await decode(take.file, { seconds: 600, bytes: 1 << 26 }, true);
  const words = new Uint32Array(wave.slice(12, 16 + 4 * grid.length).buffer);
  // The first word's top byte is the key: two bars tell none.
  assert.deepEqual([...words], [0xff00_0000 + 4 * grid.length, ...grid]);

  // Ended inside its second bar it knows the first; inside the first, none.
  for (const bars of [2, 1]) {
    const states = [];
    const cut = new Take(8, audio, { onstate: (...s) => states.push(s), onerror: assert.fail });
    await until(context, () => states.length > bars);
    await run(context, 40);
    cut.end();
    await until(context, () => cut.file);
    const found = await look(cut.file);
    assert.equal(found.cues.length, bars);
    assert.deepEqual(found.grid, bars === 2 ? [960, 0, 3840, found.cues[1], 3840] : undefined);
  }
});

test('capture.last-bars: the bars that played, also after a stop and to a page that is slow', async (t) => {
  const { context, audio, take, states } = await asked(t, 4);
  take.end();
  await until(context, () => states.at(-1)[0] === STATE.IDLE);
  audio.edit(records.play());
  await settle();
  await run(context, Math.ceil((9 * 48000) / 128));
  audio.edit(records.stop());
  await settle();
  await run(context, 80);
  const caught = [];
  const errors = [];
  const last = new Take(-2, audio, { onstate: (...s) => caught.push(s), onerror: (why) => errors.push(why) });
  await last.begun;
  // The page hears nothing for a second, which holds every buffer.
  context.render(400);
  await until(context, () => caught.at(-1)[0] === STATE.READY);
  assert.deepEqual(errors, []);
  assert.deepEqual(caught.slice(0, 3), [[STATE.WAITING, 0], [STATE.BAR, 1], [STATE.BAR, 2]]);
  const found = await look(last.file);
  assert.equal(found.cues.length, 2);
  assert.equal(found.cues[0], 0);
  assert.ok(Math.abs(found.frames - 2 * found.cues[1]) <= 1, 'two whole bars');
  assert.ok(found.loud);
});

test('capture.last-bars: with nothing played it says so', async (t) => {
  const { context, states, errors } = await asked(t, -4);
  await until(context, () => states.at(-1)[0] === STATE.IDLE);
  assert.deepEqual(errors, ['no whole bar has played yet.']);
});

test('capture.share-bars: ended early it keeps what it has, and nothing before it began', async (t) => {
  const { context, audio, take, states } = await asked(t, 64);
  audio.edit(records.play());
  await until(context, () => states.length === 2);
  await run(context, 200);
  take.end();
  await until(context, () => take.file);
  const { frames, cues } = await look(take.file);
  assert.deepEqual(cues, [0]);
  assert.ok(frames >= 200 * 128 && frames < 300 * 128 + 4096, `${frames}`);

  audio.edit(records.stop());
  await run(context, 40);
  const told = [];
  const none = new Take(4, audio, { onstate: (...s) => told.push(s), onerror: assert.fail });
  await none.begun;
  none.end();
  await until(context, () => told.length === 2);
  assert.deepEqual([told, none.file], [[[STATE.WAITING, 0], [STATE.IDLE, 0]], undefined]);
});

test('capture.share-bars: a page that falls behind or a new processor ends it, and says so', async (t) => {
  const { context, audio, take, states, errors } = await asked(t, 64);
  audio.edit(records.play());
  await until(context, () => states.length === 2);
  // The page answers nothing for longer than the buffers hold.
  context.render(1200);
  await until(context, () => take.file);
  assert.equal(errors.length, 1);
  // What the 32 buffers of 4096 frames held is all there, and no gap.
  const { frames } = await look(take.file);
  assert.ok(frames > 31 * 4096 && frames < 150_000, `${frames}`);

  const second = new Take(64, audio, { onstate: (...s) => states.push(s), onerror: (why) => errors.push(why) });
  await second.begun;
  await until(context, () => states.at(-1)[0] === STATE.BAR);
  await run(context, 100);
  const again = audio.rebuild('a test');
  await until(context, () => second.file);
  let done = false;
  again.then(() => (done = true));
  await until(context, () => done);
  assert.equal(errors.length, 2);
});

test('capture.share-bars: a file or the share sheet', async (t) => {
  const { audio } = await asked(t, 1);
  const states = [];
  const take = new Take(1, audio, { onstate: (...s) => states.push(s), onerror: assert.fail });
  await take.begun;
  const links = [];
  const was = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  t.after(() => {
    if (was) Object.defineProperty(globalThis, 'navigator', was);
    delete globalThis.document;
  });
  let sheet = async () => { throw new DOMException('closed', 'AbortError'); };
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { share: (what) => sheet(what) } });
  globalThis.document = { createElement: () => ({ click() { links.push(this.download); } }) };
  t.mock.method(globalThis, 'setTimeout', () => 0);
  const file = new File(['x'], 'CONFUstudio take.wav');

  take.file = file;
  await take.send(TO.APPS);
  assert.equal(take.file, file, 'a sheet closed keeps it');
  let given;
  sheet = async (what) => (given = what.files);
  await take.send(TO.APPS);
  assert.deepEqual([given, take.file, states.at(-1)], [[file], undefined, [STATE.IDLE, 0]]);
  take.file = file;
  await take.send(TO.FILE);
  assert.deepEqual([links, take.file], [['CONFUstudio take.wav'], undefined]);
  take.file = file;
  await take.send(TO.NOWHERE);
  assert.deepEqual([links.length, take.file], [1, undefined]);
});
