// Budgets for the engine as a browser runs it (F4), measured on the built
// site: what a first visit downloads, how soon the first note sounds, the
// engine's memory, and its load on the reference song. Each budget has
// headroom over the measurement beside it so CI passes; they catch
// regressions of a kind, not of a percent. The figures go to the report.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { gzipSync } from 'node:zlib';
import { Audio, records } from '../host.js';
import { Interface, Module } from '../ui.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle } from './fake-audio.js';

const site = process.env.CONFU_SITE;
assert.ok(site, 'run through `cargo xtask web test`');
globalThis.AudioWorkletNode = FakeAudioWorkletNode;
const read = (name) => readFileSync(join(site, name));
const patch = read('patch.json').toString('utf8');
const stress = read('stress.json').toString('utf8');

/** Gzip, as a static host serves it. Measured 2026-12-12: 1,621,923, of
 * which the interface module is 1,353,000 (the platform plan's cost of
 * egui, its text crates built for size, and four font subsets) and the
 * engine 246,000. */
const FIRST_LOAD_BYTES = 1_700_000;
/** From the interface's bytes to its first frame painted: compiling the
 * module, opening the song, laying out and shaping text into a fresh font
 * atlas. Measured 2026-12-12: 44 ms on a laptop. */
const INTERFACE_START_MS = 400;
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

const PAGE = 65536;

async function start(t, { realClock = false } = {}) {
  const bytes = new Uint8Array(read('confu_web.wasm')).buffer;
  const context = new FakeAudioContext();
  await context.audioWorklet.addModule(join(site, 'worklet.js'));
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
  const files = ['index.html', 'host.js', 'life.js', 'output.js', 'worklet.js', 'ui.js', 'stopwatch.js', 'confu_web.wasm', 'confu_app.wasm', 'song.json'];
  const bytes = files.reduce((n, f) => n + gzipSync(read(f)).length, 0);
  t.diagnostic(`first load: ${bytes} bytes gzipped (budget ${FIRST_LOAD_BYTES})`);
  assert.ok(bytes <= FIRST_LOAD_BYTES, `${bytes} bytes`);
});

test('pattern.F4: the interface paints its first frame soon after its bytes arrive', async (t) => {
  const bytes = read('confu_app.wasm');
  const song = read('song.json').toString('utf8');
  const began = performance.now();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const ui = new Interface({ style: {} }, new Module(instance.exports, song), { setTexture() {}, freeTexture() {}, geometry() {}, paint() {} });
  ui.frame(0);
  const ms = performance.now() - began;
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
