// The microphone's recording over its real worklet and WAV writer, the
// browser's part played by hand.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Audio, records } from '../host.js';
import { Mic, STATE } from '../mic.js';
import { Take } from '../share.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle } from './fake-audio.js';
import { input, served, worklet } from './site.js';

globalThis.AudioWorkletNode = FakeAudioWorkletNode;

/** A recording from a microphone of `channels`, which `media` hands out. */
async function open(t, { channels = 1, seconds, media, asks, context = new FakeAudioContext() } = {}) {
  t.mock.method(globalThis, 'fetch', async (file) => new Response(served(file)));
  const track = { stopped: false, getSettings: () => ({ latency: 0 }), stop: () => (track.stopped = true) };
  const wants = [];
  const getUserMedia = async (want) => {
    wants.push(want);
    await asks;
    if (media) throw media;
    return { getTracks: () => [track] };
  };
  t.mock.getter(globalThis, 'navigator', () => ({ mediaDevices: { getUserMedia } }));
  const source = { connect: (node) => node, disconnect: () => (source.gone = true) };
  context.createMediaStreamSource = () => source;
  const [states, errors, files] = [[], [], []];
  const mic = new Mic(context, { seconds, onstate: (...s) => states.push(s), onerror: (why) => errors.push(why), keep: (file) => files.push(file) });
  if (!asks) await mic.begun;
  /** The microphone gives `quanta` blocks at `level`, the other way round
   * on the right side when it has one. */
  const give = async (quanta, level) => {
    const node = context.nodes.at(-1);
    node.inputs = [[1, -1].slice(0, channels).map((s) => new Float32Array(128).fill(s * level))];
    for (let i = 0; i < quanta; i += 8) {
      context.render(Math.min(8, quanta - i));
      await settle();
    }
  };
  return { context, mic, states, errors, files, track, wants, give, source };
}

/** The frames of a 24-bit stereo WAV: each a pair, 1 at full scale. */
async function frames(file) {
  const bytes = Buffer.from(await file.arrayBuffer());
  const data = bytes.indexOf('data');
  const n = bytes.readUInt32LE(data + 4) / 6;
  return Array.from({ length: n }, (_, i) => [0, 3].map((side) => bytes.readIntLE(data + 8 + 6 * i + side, 3) / 2 ** 23));
}

const near = ([l, r], [a, b]) => Math.abs(l - a) < 1e-6 && Math.abs(r - b) < 1e-6;

test('sampler.microphone: what came in, from the tap to the tap, and it closes', async (t) => {
  const m = await open(t);
  assert.deepEqual(m.states, [[STATE.ASKED, 0, 0]]);
  const { audio } = m.wants[0];
  assert.ok(!audio.echoCancellation && !audio.noiseSuppression && !audio.autoGainControl, 'as it sounds');
  await m.give(80, 0.25);
  await m.give(20, 0.5);
  assert.deepEqual(m.states.at(-1), [STATE.ON, 2, 500]);
  m.mic.end();
  await settle();
  await m.give(4, 0.9);
  assert.deepEqual([m.states.at(-1), m.track.stopped, m.source.gone, m.errors], [[STATE.OFF, 0, 0], true, true, []]);
  const heard = await frames(m.files[0]);
  assert.equal(m.files[0].name, 'Recording.wav');
  assert.equal(heard.length, 100 * 128);
  assert.ok(heard.slice(0, 80 * 128).every((f) => near(f, [0.25, 0.25])), 'one side on both');
  assert.ok(heard.slice(80 * 128).every((f) => near(f, [0.5, 0.5])));
  assert.equal(m.files.length, 1);
});

test('sampler.microphone: two sides stay two, and it ends when this device is full', async (t) => {
  const m = await open(t, { channels: 2, seconds: 0.25 });
  await m.give(200, 0.5);
  assert.equal(m.files.length, 1);
  const heard = await frames(m.files[0]);
  assert.equal(heard.length, 12_000);
  assert.ok(heard.every((f) => near(f, [0.5, -0.5])));
  assert.ok(m.track.stopped);
});

test('sampler.microphone: one pulled out, or held by a call, keeps what it gave', async (t) => {
  for (const held of [false, true]) {
    const m = await open(t);
    await m.give(64, 0.5);
    if (held) m.context.setState('interrupted');
    m.track.onended();
    await settle();
    if (!held) await m.give(2, 0);
    assert.equal(m.files.length, 1, `held: ${held}`);
    assert.ok((await frames(m.files[0])).length >= 4096);
    t.mock.restoreAll();
  }
});

test('sampler.microphone: ended while the browser asks, it is over at once and closes later', async (t) => {
  let answer;
  const m = await open(t, { asks: new Promise((resolve) => (answer = resolve)) });
  m.mic.end();
  assert.deepEqual(m.states, [[STATE.ASKED, 0, 0], [STATE.OFF, 0, 0]]);
  answer();
  await m.mic.begun;
  assert.ok(m.track.stopped);
  assert.deepEqual([m.states.length, m.errors, m.files], [2, [], []]);
});

/** A song that plays into the microphone, a block after it leaves. */
async function song(t) {
  const wasm = new Uint8Array(served('confu_web.wasm')).buffer;
  const patch = input('patch.json').toString();
  const context = new FakeAudioContext();
  context.baseLatency = context.renderQuantumSize / context.sampleRate;
  await context.audioWorklet.addModule(worklet);
  const audio = new Audio(context, wasm, new WebAssembly.Module(wasm), () => patch, context.devices);
  await audio.boot();
  t.after(() => audio.close());
  let ear;
  const run = async (done) => {
    for (let i = 0; i < 6000 && !done(i); i++) {
      if (ear) ear.inputs = [context.lastBlock];
      context.render();
      await settle(2);
    }
  };
  let loaded = false;
  audio.load(patch).then(() => (loaded = true));
  await run(() => loaded);
  audio.edit(records.play());
  await run((i) => i === 100);
  const m = await open(t, { context });
  ear = context.nodes.at(-1);
  const errors = [];
  /** The next `bars` bars, as SHARE takes them. */
  const share = async (bars) => {
    const take = new Take(bars, audio, { onstate() {}, onerror: (why) => errors.push(why), play: async () => true });
    await take.begun;
    return take;
  };
  return { ...m, audio, run, share, state: () => m.states.at(-1)[0] };
}

test('sampler.microphone: while the song plays it is whole bars, from the bar line as it is heard', async (t) => {
  const m = await song(t);
  const take = await m.share(1);
  await m.run((i) => i === 200);
  assert.equal(m.state(), STATE.WAITS);
  assert.ok(m.states.some(([state, , level]) => state === STATE.WAITS && level > 0), 'how loud it is shows');
  assert.deepEqual(m.mic.held, [], 'the empty buffers are on their way back');
  await m.run(() => m.state() === STATE.ON);
  await m.run((i) => i === 150);
  m.mic.end();
  await m.run((i) => i === 50);
  assert.equal(m.state(), STATE.ENDS, 'the bar goes on');
  await m.run(() => m.files.length && take.file);
  assert.equal(m.state(), STATE.OFF);
  const [heard, played] = [await frames(m.files[0]), await frames(take.file)];
  assert.equal(heard.length, played.length);
  assert.ok(played.some(([l]) => Math.abs(l) > 0.01));
  // Not deepEqual, which would print them all.
  assert.ok(heard.every((f, i) => near(f, played[i])), 'the same bar to the frame');
});

test('sampler.microphone: ended just after a bar line it ends there, and tapped again it ends at once', async (t) => {
  for (const twice of [false, true]) {
    const m = await song(t);
    const take = await m.share(1);
    await m.run(() => take.file);
    const bar = (await frames(take.file)).length;
    await m.run((i) => i === (twice ? 200 : 40));
    m.mic.end();
    await m.run((i) => i === 40);
    if (twice) assert.equal(m.state(), STATE.ENDS);
    if (twice) m.mic.end();
    await m.run((i) => i === 4);
    assert.equal(m.files.length, 1, `twice: ${twice}`);
    const { length } = await frames(m.files[0]);
    if (twice) assert.ok(length > bar + 200 * 128 && length < bar + 260 * 128, `${length}`);
    else assert.equal(length, bar);
    t.mock.restoreAll();
  }
});

test('sampler.microphone: a song that stops no longer holds it back', async (t) => {
  const m = await song(t);
  await m.run((i) => i === 100);
  assert.equal(m.state(), STATE.WAITS);
  m.audio.edit(records.stop());
  await m.run((i) => i === 100);
  assert.equal(m.state(), STATE.ON);
  m.mic.end();
  await m.run((i) => i === 4);
  assert.equal(m.files.length, 1);
});

test('sampler.microphone: refused, it says so and leaves nothing', async (t) => {
  const m = await open(t, { media: new DOMException('no', 'NotAllowedError') });
  assert.deepEqual(m.errors, ['the browser does not let this page use the microphone.']);
  assert.deepEqual([m.states.at(-1), m.files], [[STATE.OFF, 0, 0], []]);
});

test('capture.inputs: ten minutes lose no frame, with a page that stands still now and then', async (t) => {
  const m = await open(t, { seconds: 601 });
  const QUANTA = (600 * 48_000) / 128;
  // Each frame its own number, in steps that 24 bits hold.
  const side = new Float32Array(128);
  let frame = 0;
  const number = (i) => (i % 65_536) / 65_536;
  for (let i = 0; i < QUANTA; i++) {
    for (let k = 0; k < 128; k++) side[k] = number(frame++);
    m.context.nodes.at(-1).inputs = [[side]];
    m.context.render();
    // Of every four seconds the page sleeps through one.
    if (i % 1500 < 1125 ? i % 32 === 0 : i % 1500 === 1499) await settle(1);
  }
  await settle();
  m.mic.end();
  await settle();
  m.context.render();
  await settle();
  const bytes = Buffer.from(await m.files[0].arrayBuffer());
  const data = bytes.indexOf('data') + 8;
  assert.equal(bytes.readUInt32LE(data - 4), 6 * 28_800_000);
  for (let i = 0; i < 28_800_000; i++) {
    const at = data + 6 * i;
    const l = bytes[at] | (bytes[at + 1] << 8) | (bytes[at + 2] << 16);
    const r = bytes[at + 3] | (bytes[at + 4] << 8) | (bytes[at + 5] << 16);
    if (l !== (i % 65_536) * 128 || r !== l) assert.fail(`frame ${i} is ${l}, ${r}`);
  }
});
