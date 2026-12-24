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

/** Gzip, as a static host serves it, by CI's figure: about 2,417,700 on
 * 2026-12-24, of which the sound's pictures and their points are 16,300,
 * the piano roll 16,000, PL-1's three screens, the decks' skins and the
 * rows that slide 15,300, the scenes in hand, with A, B and their fader,
 * 11,400, a tape and a plus on every console, which drag it along the row,
 * and the strip's own looks 8,500, each console's own colours and skin 4,700,
 * three more sets of keys, the settings' file, 15 scales and ten chords 3,300,
 * what recording hears, keeps and writes 28,000, what a pattern automates
 * on the mixes, saved and played, 4,500, groups made, moved and folded on
 * the track keys, with their strips and their row in the rack, 11,000,
 * the MIDI devices' page and their setups 8,500, the lights and the edits
 * that follow broken sound 5,200, the page's words as a file 1,200, the
 * page's MIDI, which this left out until then, 1,600, the song as sound,
 * without the parts fetched on demand, 2,300,
 * SHARE, its key, its sheet and the engine's ear, 3,800,
 * the settings' five pages, with the consoles in small to order, add and
 * delete, 8,500, the paper tapes, the scale's light and the screen's three columns with
 * their digital knobs 10,500, the song's key and scale, with their dials and folded rows,
 * 6,000, the stick's five effects on a mix 5,000, two of a kind side by
 * side with the switch key 3,500, the ribbon both views share with the
 * roll's letters 3,000, and the height the panels share on a tall screen,
 * the setup's zoom and the digital slider 2,000, and the scenes' format
 * and commands 1,300, and the automation view, with its fourteen dials, and
 * the project's dark keys 20,900, and the song kept in the browser, which reads
 * every command back from its journal, 28,800, a track's own file 2,900,
 * and the engine's table for its drive curves 5,900, and an older copy
 * opened in a damaged song's place, with the checks of a new instrument's
 * notes, 2,300, and the trailer, which a first visit opens, 4,400 more than
 * the starting groove, with its key 400, and a full disk told and tried
 * again, with a second tab's edits kept as a copy, 1,300, and the hand that
 * takes a control over from its curve, with the controls that move with
 * theirs, 7,000, and curves saved by block and param in the control's own
 * unit, with holds and gaps, 8,300, and a drawn curve sent and taken up by
 * itself, not with the whole song, 3,000, and curves on pedals, groups and
 * the mixer, whose faders and pans move with them, 3,200, and a song's
 * sections with curves and patterns of their own 12,900, and takes that keep
 * every control, the Automation page's freehand line and its tools for any
 * curve, and pictures that move with theirs, 17,700, and the pads a flick
 * flies over, with panels that grow on a phone and shut for the decks, 700,
 * and a group's tracks on the pads, 1,000, and keys that take a finger
 * beside them or make way for one, a finer tempo and an honest player, 2,000,
 * and the sounds a song plays, sent to the engine as it needs them, 900, a
 * sampler of 64 pieces and eight notes, 3,400, and the bank of sounds a song
 * keeps, with tracks that are kits, 9,700, and a file loaded on a sampler,
 * 4,300, and a kit played, stepped and drawn sound by sound, 4,800, and a
 * take on a sampler track, with a limit for each device, 2,300, and a
 * recording drawn, 6,300, and cut into pads, 10,200, and its pieces laid on
 * the steps and read clean, hard or crunchy, 4,400, tapped into pads while
 * they play, and the bars that have just played caught, 6,200, and the
 * microphone recorded, on the bar too, 2,400, the 16 drums of a kit,
 * 60,000: in the engine, and in the interface, which draws them, and the
 * sampler's loop with the keys that tune, level and find it, 5,000,
 * and give back what was there, with a lost recording found again, 2,100.
 * Nearly half of the interface is egui and its text shaping.
 * PL-1's and MX-1's faces are fetched at idle, outside this. The limit sits
 * just above today's figure, so the next growth shows: raise it knowingly,
 * with what grew. */
const FIRST_LOAD_BYTES = 2_553_000;
/** A Mac packs the same page about this much smaller than CI does, so a run
 * there adds it, and fails before a push instead of after. */
const MAC_PACKS_SMALLER = process.platform === 'darwin' ? 20_000 : 0;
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
  const files = ['index.html', 'host.js', 'life.js', 'midi.js', 'output.js', 'worklet.js', 'ui.js', 'songs.js', 'mirror.js', 'stopwatch.js', 'words.js', 'confu_web.wasm', 'confu_app.wasm', 'trailer.json'];
  const bytes = files.reduce((n, f) => n + gzipSync(read(f)).length, MAC_PACKS_SMALLER);
  t.diagnostic(`first load: ${bytes} bytes gzipped (budget ${FIRST_LOAD_BYTES})`);
  assert.ok(bytes <= FIRST_LOAD_BYTES, `${bytes} bytes`);
});

test('pattern.F4: the interface paints its first frame soon after its bytes arrive', async (t) => {
  const bytes = read('confu_app.wasm');
  const song = read('trailer.json').toString('utf8');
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

test('audio-host.whole-callback-timing: the status times the whole callback beside the render, through a stress run of loads', async (t) => {
  const { context, audio } = await start(t, { realClock: true });
  const processor = context.nodes.at(-1).processor;
  const budget = context.renderQuantumSize / context.sampleRate;
  const exports = processor.x;
  let renders = 0;
  let callbacks = 0;
  let reports = 0;
  processor.x = {
    ...exports,
    confu_timed(...args) {
      renders++;
      return exports.confu_timed(...args);
    },
    confu_callback(...args) {
      callbacks++;
      return exports.confu_callback(...args);
    },
    confu_status(...args) {
      assert.equal(renders, callbacks, 'the report describes completed callbacks');
      reports++;
      return exports.confu_status(...args);
    },
  };
  // Staging alone, timed as the worklet runs it.
  const apply = processor.apply.bind(processor);
  let staging = 0;
  processor.apply = (offset) => {
    const began = performance.now();
    apply(offset);
    staging = Math.max(staging, (performance.now() - began) / 1000 / budget);
  };
  await until(context, audio.load(patch));
  await play(context, audio, 1);
  // The heaviest demo's modules inserted, removed, and the removal undone,
  // each a whole load while the song plays.
  const staged = {};
  for (const [step, song] of [['insert', stress], ['remove', patch], ['undo', stress]]) {
    staging = 0;
    await until(context, audio.load(song));
    await play(context, audio, 0.5);
    staged[step] = staging;
  }
  const s = audio.status;
  assert.ok(reports > 0, 'the worklet published its timing');
  const pc = (share) => `${(share * 100).toFixed(0)}%`;
  t.diagnostic(
    `render: worst ${pc(s.worst)}, meter ${pc(s.load)}; whole callback: worst ${pc(s.callbackWorst)}, meter ${pc(s.callbackLoad)}, ` +
      `${s.callbackOver} over budget; staging: ${Object.entries(staged).map(([k, v]) => `${k} ${pc(v)}`).join(', ')} (budget ${pc(STAGING_SHARE)})`,
  );
  assert.ok(s.worst > 0 && s.load > 0, 'the render was not timed');
  // The callback holds the render: never shorter, and counted over budget
  // exactly when its worst reached it.
  assert.ok(s.callbackWorst >= s.worst, `callback ${s.callbackWorst} under render ${s.worst}`);
  assert.ok(s.callbackLoad > 0, 'the callback was not timed');
  assert.equal(s.callbackOver > 0, s.callbackWorst >= 1);
  assert.ok(staged.undo <= STAGING_SHARE, `staging took ${pc(staged.undo)} of a block`);
});
