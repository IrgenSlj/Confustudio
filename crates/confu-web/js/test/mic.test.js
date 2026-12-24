// The microphone's recording over its real worklet and WAV writer, the
// browser's part played by hand.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { Mic, STATE } from '../mic.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle } from './fake-audio.js';

const site = process.env.CONFU_SITE;
assert.ok(site, 'run through `cargo xtask web test`');
globalThis.AudioWorkletNode = FakeAudioWorkletNode;

/** A recording from a microphone of `channels`, which `media` hands out. */
async function open(t, { channels = 1, seconds, media, asks } = {}) {
  t.mock.method(globalThis, 'fetch', async (file) => new Response(readFileSync(join(site, file))));
  const track = { stopped: false, stop: () => (track.stopped = true) };
  const wants = [];
  const getUserMedia = async (want) => {
    wants.push(want);
    await asks;
    if (media) throw media;
    return { getTracks: () => [track] };
  };
  t.mock.getter(globalThis, 'navigator', () => ({ mediaDevices: { getUserMedia } }));
  const context = new FakeAudioContext();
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
  assert.deepEqual(m.states, [[STATE.ASKED, 0, 0], [STATE.ON, 0, 0]]);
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

test('sampler.microphone: refused, it says so and leaves nothing', async (t) => {
  const m = await open(t, { media: new DOMException('no', 'NotAllowedError') });
  assert.deepEqual(m.errors, ['the browser does not let this page use the microphone.']);
  assert.deepEqual([m.states.at(-1), m.files], [[STATE.OFF, 0, 0], []]);
});
