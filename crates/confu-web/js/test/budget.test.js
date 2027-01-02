// Budgets for the engine as a browser runs it (F4), measured on the built
// site: what a first visit downloads, how soon the first note sounds, the
// engine's memory, and its load on the reference song. Each budget has
// headroom over the measurement beside it so CI passes; they catch
// regressions of a kind, not of a percent. The figures go to the report.

import assert from 'node:assert/strict';
import { join } from 'node:path';
import { test } from 'node:test';
import { gzipSync } from 'node:zlib';
import { Audio, records } from '../host.js';
import { Interface, Module } from '../ui.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle, steady } from './fake-audio.js';
import { input, served, worklet } from './site.js';

globalThis.AudioWorkletNode = FakeAudioWorkletNode;
const patch = input('patch.json').toString('utf8');
const stress = input('stress.json').toString('utf8');

/** Gzip, as a static host serves it, by CI's figure. The sound engine has 16
 * drums of 60,000 bytes; nearly half of the interface is egui and its text
 * shaping, without the readers of fonts it does not have
 * (xtask/src/lean.rs). Functions that look alike stand together, which packs
 * the page 136 KB smaller (xtask/src/order.rs).
 * PL-1's and MX-1's faces and the letters past western Europe are fetched
 * at idle, outside this. The limit sits just above today's figure, so the
 * next growth shows: raise it knowingly, and say in the commit what grew. */
const FIRST_LOAD_BYTES = 2_510_000;
/** A Mac packs the same page about this much smaller than CI does, so a run
 * there adds it, and fails before a push instead of after. */
const MAC_PACKS_SMALLER = process.platform === 'darwin' ? 20_000 : 0;
/** From the interface's bytes to its first frame painted: compiling the
 * module, opening the song, laying out and shaping text into a fresh font
 * atlas. Measured 2026-12-24: 126 ms on a laptop, and 155 to 432 ms for the
 * same bytes on shared CI machines. So a laptop holds it before a push, and
 * CI only catches a step of a kind. */
const INTERFACE_START_MS = process.env.CI ? 1_000 : 250;
/** From a cold start to the factory song's first sound, in two parts. The
 * audio part, the blocks the load and the first note take, is the same on
 * every machine at 48 kHz: measured 2026-12-12, 66.7 ms, 23 blocks to load.
 * The machine part, compiling and starting the engine and parsing the
 * song, is this machine's: measured 2026-12-12, 14 ms on a laptop and
 * 95 ms on a shared CI machine. Its budget catches a step of a kind, such
 * as a parse that grows with the song or a compile that blocks. */
const FIRST_NOTE_AUDIO_MS = 100;
const FIRST_NOTE_WORK_MS = 400;
/** The engine's memory, all taken at creation at 48 kHz. Measured
 * 2026-12-12: 770 pages, of which the heaviest demo's loads use 543. */
const MEMORY_PAGES = 1024;
/** The factory song's mean load in the shipped engine, a share of real
 * time. Measured 2026-12-12 on a laptop: 5.5%. CI machines are shared and
 * slower; this catches the engine losing its SIMD build or its release
 * profile, and the per-module budgets run natively (crates/confu-render/
 * tests/cpu.rs). */
const SONG_LOAD = 0.5;

/** Staging a load as a share of one block's budget: the patch parsed in
 * one block, then a module built in each. Measured 2026-12-13 on a laptop,
 * the heaviest demo inserted, removed and the removal undone: 38% for its
 * first parse (53% for the first song on a cold engine, in code the
 * browser has not optimised yet) and 19% warm, so staging stays on the
 * audio thread. The whole callback peaks at 90% cold and 48% warm, on the
 * block the new graph switches in, where every fresh module renders
 * awake: the render's cost, not staging's. The budget, on the warm undo,
 * catches a parse or a build that grows with the song. */
const STAGING_SHARE = 1;

const PAGE = 65536;

async function start(t, { realClock = false } = {}) {
  const bytes = new Uint8Array(served('confu_web.wasm')).buffer;
  const context = new FakeAudioContext();
  await context.audioWorklet.addModule(worklet);
  // The engine times its blocks on this machine's clock.
  if (realClock) context.scope.performance.now = () => performance.now();
  const audio = new Audio(context, bytes, await WebAssembly.compile(bytes), () => patch);
  const booting = audio.boot();
  await settle();
  await booting;
  // Its status watch would keep the process alive past a failure.
  t.after(() => audio.close());
  const pages = () => context.nodes.at(-1).processor.x.memory.buffer.byteLength / PAGE;
  return { context, audio, pages };
}

/** Renders a block at a time, as the device would, until `promise`
 * settles; returns the blocks it took. */
async function until(context, promise) {
  let done = false;
  promise.then(
    () => (done = true),
    () => (done = true),
  );
  let blocks = 0;
  for (; !done; blocks++) {
    context.render(1);
    await settle(1);
  }
  await promise;
  return blocks;
}

async function play(context, audio, seconds) {
  audio.edit(records.play());
  await settle();
  const blocks = Math.round((seconds * context.sampleRate) / context.renderQuantumSize);
  for (let b = 0; b < blocks; b += 12) {
    context.render(12);
    await settle(1);
  }
}

test('pattern.F4: a first visit downloads the page, the interface, the engine and the song within budget', (t) => {
  const files = ['index.html', 'manifest.webmanifest', 'icon-32.png', 'host.js', 'life.js', 'midi.js', 'output.js', 'worklet.js', 'ui.js', 'painter.js', 'wire.js', 'songs.js', 'mirror.js', 'stopwatch.js', 'words.js', 'confu_web.wasm', 'confu_app.wasm', 'trailer.json'];
  const bytes = files.reduce((n, f) => n + gzipSync(served(f)).length, MAC_PACKS_SMALLER);
  t.diagnostic(`first load: ${bytes} bytes gzipped (budget ${FIRST_LOAD_BYTES})`);
  assert.ok(bytes <= FIRST_LOAD_BYTES, `${bytes} bytes`);
});

test('pattern.F4: the interface paints its first frame soon after its bytes arrive', async (t) => {
  const song = served('trailer.json').toString('utf8');
  // The best of up to three starts, for a machine at other work. Each has a
  // custom section of its own, or the second would find the first's compiled code.
  let ms = Infinity;
  for (let start = 0; start < 3 && ms > INTERFACE_START_MS; start++) {
    const bytes = Buffer.concat([served('confu_app.wasm'), Buffer.from([0, 2, 1, 0x30 + start])]);
    const began = performance.now();
    const { instance } = await WebAssembly.instantiate(bytes, {});
    const ui = new Interface({ style: {} }, new Module(instance.exports, song), { setTexture() {}, freeTexture() {}, geometry() {}, paint() {} });
    ui.frame(0);
    ms = Math.min(ms, performance.now() - began);
  }
  t.diagnostic(`interface start: ${ms.toFixed(1)} ms (budget ${INTERFACE_START_MS})`);
  assert.ok(ms <= INTERFACE_START_MS, `${ms} ms`);
});

test('pattern.F4: the first note sounds soon after a cold start', async (t) => {
  const began = performance.now();
  const { context, audio } = await start(t);
  const loading = audio.load(patch);
  const blocks = await until(context, loading);
  audio.edit(records.play());
  await settle();
  let sound = 0;
  for (; !context.render(1)[0].some((x) => x !== 0); sound++) await settle(1);
  const work = performance.now() - began;
  const heard = ((blocks + sound + 1) * context.renderQuantumSize * 1000) / context.sampleRate;
  t.diagnostic(
    `first note: ${(work + heard).toFixed(1)} ms: ${heard.toFixed(1)} ms of audio, ${blocks} blocks to load (budget ${FIRST_NOTE_AUDIO_MS}), ` +
      `and ${work.toFixed(1)} ms of this machine's work (budget ${FIRST_NOTE_WORK_MS})`,
  );
  assert.ok(heard <= FIRST_NOTE_AUDIO_MS, `${heard} ms of audio`);
  assert.ok(work <= FIRST_NOTE_WORK_MS, `${work} ms of work`);
});

test('pattern.F4: the engine takes its memory at creation, and loads and play never grow it', async (t) => {
  const { context, audio, pages } = await start(t);
  const created = pages();
  assert.equal(audio.hello.memoryPages, created);
  await until(context, audio.load(patch));
  await play(context, audio, 2);
  // Fresh loads of the heaviest demo, each built beside the last: two graphs at
  // once, and the allocator's spread over the memory they free.
  for (let i = 0; i < 6; i++) await until(context, audio.load(stress));
  await play(context, audio, 2);
  t.diagnostic(`engine memory: ${created} pages, ${(created / 16).toFixed(1)} MiB (budget ${MEMORY_PAGES})`);
  assert.equal(pages(), created, 'the memory grew');
  assert.ok(created <= MEMORY_PAGES, `${created} pages`);
});

test('pattern.F4: the shipped engine plays the factory song within its load budget', async (t) => {
  const { context, audio } = await start(t, { realClock: true });
  await until(context, audio.load(patch));
  // The mean over the run, timed around each block as the worklet renders
  // it. The engine's own meter holds its peaks, and the worst block is a
  // record only: a pause of this process is not one of a browser's audio
  // thread, and either would decide the test on one block.
  const processor = context.nodes.at(-1).processor;
  const render = processor.render.bind(processor);
  let spent = 0;
  let frames = 0;
  processor.render = (out, offset, n) => {
    const began = performance.now();
    render(out, offset, n);
    spent += performance.now() - began;
    frames += n;
  };
  await play(context, audio, 8);
  const load = spent / 1000 / (frames / context.sampleRate);
  const { load: meter, worst } = audio.status;
  t.diagnostic(`factory song: mean load ${(load * 100).toFixed(1)}% (budget ${SONG_LOAD * 100}%), meter ${(meter * 100).toFixed(1)}%, worst block ${(worst * 100).toFixed(1)}%`);
  assert.ok(frames > 0 && meter > 0, 'the engine timed no blocks');
  assert.ok(load <= SONG_LOAD, `mean load ${load}`);
});

// Build the same test console around either routing graph, so the deck and
// its incoming fader can carry on through the live loads.
function withDeck(source, take, [deckSlot, mixerSlot], channel, carry = false) {
  const song = JSON.parse(source);
  const deck = JSON.parse(take.patch).modules[0];
  const [slot, left, right = left] = song.output;
  song.modules.push({ ...deck, slot: deckSlot });
  song.modules.push({ slot: mixerSlot, type: 'confu.clubmixer', params: { ch2_fader: 0 } });
  song.cables.push(...['l', 'r'].flatMap((side, i) => [
    { from: [slot, [left, right][i]], to: [mixerSlot, `ch1_${side}`] },
    { from: [deckSlot, side], to: [mixerSlot, `ch${channel}_${side}`] },
  ]));
  song.output = [mixerSlot, 'l', 'r'];
  song.assets = { ...song.assets, [take.hash]: take.bytes.length - 32 };
  if (carry) song.carry = [[deckSlot, deckSlot], [mixerSlot, mixerSlot]];
  return JSON.stringify(song);
}

function incomingFader(slot, value) {
  // SetParam, with ch2_fader after the four parameters of the first strip.
  const v = new DataView(new ArrayBuffer(12));
  v.setUint16(0, 1, true);
  v.setUint16(2, 8, true);
  v.setUint16(4, slot, true);
  v.setUint16(6, 4, true);
  v.setFloat32(8, value, true);
  return v.buffer;
}

function callbackTrace(processor) {
  const rows = [];
  const exports = processor.x;
  let phase = 'start';
  let renders = 0;
  let reports = 0;
  let cost = {};
  const timed = (key, f) => (...args) => {
    const part = typeof key === 'function' ? key() : key;
    const began = performance.now();
    const result = f(...args);
    cost[part] = (cost[part] ?? 0) + (performance.now() - began) / 1000;
    return result;
  };
  for (const method of ['apply', 'upload', 'report']) {
    processor[method] = timed(method, processor[method].bind(processor));
  }
  processor.x = {
    ...exports,
    confu_stage: timed(() => processor.staging ? 'buildOrInstall' : 'reclaimOrIdle', exports.confu_stage),
    confu_load: timed('parse', exports.confu_load),
    confu_timed(web, seconds) {
      renders++;
      cost.dsp = (cost.dsp ?? 0) + seconds;
      return exports.confu_timed(web, seconds);
    },
    confu_callback(web, frames, seconds) {
      rows.push({ phase, ...cost, whole: seconds });
      cost = {};
      return exports.confu_callback(web, frames, seconds);
    },
    confu_status(...args) {
      assert.equal(renders, rows.length, 'the report describes completed callbacks');
      reports++;
      return exports.confu_status(...args);
    },
  };
  return { rows, phase: (name) => { phase = name; }, reports: () => reports };
}

test('audio-host.edit-load: callback distributions during upload, a fader ride and routing changes', async (t) => {
  const { context, audio } = await start(t, { realClock: true });
  const processor = context.nodes.at(-1).processor;
  const budget = context.renderQuantumSize / context.sampleRate;
  const trace = callbackTrace(processor);
  const warnings = [];
  audio.onwarning = (message) => warnings.push(message);
  const take = steady(0x71, 0.125, context.sampleRate * 4);
  const high = Math.max(...[patch, stress].flatMap((song) => JSON.parse(song).modules.map((m) => m.slot)));
  const slots = [high + 1, high + 2];

  await until(context, audio.load(patch));
  await play(context, audio, 1);
  trace.phase('upload');
  await until(context, audio.prepareTake(take.bytes, () => {}));
  assert.ok(audio.has(take.hash));
  trace.phase('deck joins');
  await until(context, audio.load(withDeck(patch, take, slots, 2)));
  await play(context, audio, 0.25);
  trace.phase('fader');
  for (const gain of [0.25, 0.5, 0.75, 1, 0.75, 0.5]) {
    assert.ok(audio.edit(incomingFader(slots[1], gain)));
    await settle();
    context.render(12);
    await settle();
  }
  assert.equal(audio.ticket, audio.drained, 'the worklet applied the fader changes');
  for (const [phase, song, channel] of [['insert', stress, 2], ['route', patch, 3], ['undo', stress, 2]]) {
    trace.phase(phase);
    await until(context, audio.load(withDeck(song, take, slots, channel, true)));
    await play(context, audio, 0.5);
  }

  const s = audio.status;
  assert.ok(trace.reports() > 0, 'the worklet published its timing');
  assert.deepEqual(warnings, []);
  assert.equal(processor.fault, undefined);
  assert.ok(s.worst > 0 && s.load > 0, 'the render was not timed');
  assert.ok(s.callbackWorst >= s.worst, `callback ${s.callbackWorst} under render ${s.worst}`);
  assert.ok(s.callbackLoad > 0, 'the callback was not timed');
  assert.equal(s.callbackOver > 0, s.callbackWorst >= 1);
  assert.ok(trace.rows.every(({ whole, dsp }) => dsp > 0 && whole >= dsp));
  const maximum = (rows, key) => Math.max(...rows.map((row) => row[key] ?? 0));
  const undo = trace.rows.filter((row) => row.phase === 'undo');
  assert.ok(maximum(undo, 'apply') <= STAGING_SHARE * budget, 'warm staging exceeds one block');
  const ms = (s) => (s * 1000).toFixed(3);
  const distribution = (key) => {
    const samples = trace.rows.map((row) => row[key]).sort((a, b) => a - b);
    const quantile = (p) => ms(samples[Math.ceil(samples.length * p) - 1]);
    return `p95 ${quantile(0.95)}, p99 ${quantile(0.99)}, worst ${quantile(1)} ms`;
  };
  const overflow = trace.rows.filter(({ whole }) => whole >= budget).length;
  const load = trace.rows.reduce((sum, { whole }) => sum + whole, 0) / (trace.rows.length * budget);
  const parts = ['parse', 'buildOrInstall', 'reclaimOrIdle', 'apply', 'upload', 'report'];
  const stage = parts.map((key) => `${key} ${ms(maximum(trace.rows, key))}`).join(', ');
  assert.ok(parts.every((key) => maximum(trace.rows, key) > 0), 'all stages were timed');
  t.diagnostic(
    `synthetic worklet at ${context.sampleRate} Hz, ${context.renderQuantumSize} frames, ${trace.rows.length} callbacks: ` +
    `whole ${distribution('whole')}; DSP ${distribution('dsp')}; mean load ${(load * 100).toFixed(1)}%; ${overflow} over ${ms(budget)} ms; stage maxima (ms) ${stage}. ` +
    'Device deadline misses and CPU slowdown are unmeasured by this harness.',
  );
});
