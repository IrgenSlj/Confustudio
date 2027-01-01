// The device's input on a channel of the mixer (docs/PLATFORM.md), on the
// real engine: a count comes in, and the same count goes out.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { records } from '../host.js';
import { Input, feed } from '../input.js';
import { WORDS, fill } from '../words.js';
import { FakeStream, settle } from './fake-audio.js';
import { patch, rebuilt, start, until } from './running.js';

const BLOCK = 128;
/** The input on a channel at rest, alone. */
const live = JSON.stringify({ modules: [{ slot: 0, type: 'confu.clubstrip' }], output: [0, 'l', 'r'], input: [0, 'l', 'r'] });
/** Each frame its own number, the right side's below zero. */
const count = (frame, side) => ((side ? -1 : 1) * (frame % 30_000)) / 65_536;

/** A browser that gives `stream`, or says no with `refusal`. */
function browser(t, { stream, refusal, audioSession }) {
  const wants = [];
  const getUserMedia = async (want) => {
    wants.push(want);
    if (refusal) throw refusal;
    return stream;
  };
  t.mock.getter(globalThis, 'navigator', () => ({ mediaDevices: { getUserMedia }, audioSession }));
  return wants;
}

/** The page with `json` loaded and the input open. */
async function armed(t, json, stream = new FakeStream(count), more = {}) {
  const wants = browser(t, { stream, ...more });
  const { context, audio } = await start(t);
  await until(context, audio.load(json));
  const input = await Input.open(context);
  audio.hearInput(input);
  return { context, audio, input, stream, wants };
}

const counted = (side, from, c) => side.every((x, i) => x === Math.fround(count(from + i, c)));

test('pattern.B6.inputs: what comes in goes out sample for sample, as it sounds', async (t) => {
  const { context, wants } = await armed(t, live);
  assert.deepEqual(wants, [{ audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false, channelCount: { ideal: 2 } } }]);
  const from = context.frame;
  const out = context.render(200);
  assert.ok(counted(out[0], from, 0) && counted(out[1], from, 1), 'the engine adds no frame of its own');
});

test('pattern.B6.inputs: one side is heard on both, and a device of many by its first two', async (t) => {
  for (const channels of [1, 4]) {
    const { context } = await armed(t, live, new FakeStream(count, { channels }));
    const from = context.frame;
    const out = context.render(50);
    assert.ok(counted(out[0], from, 0) && counted(out[1], from, channels > 1 ? 1 : 0), `${channels}`);
    t.mock.restoreAll();
  }
});

test('pattern.B6.inputs: with nothing connected it is silence, and a song without it does not hear it', async (t) => {
  const { context, audio } = await start(t);
  await until(context, audio.load(live));
  assert.ok(!context.render(50).flatMap((side) => [...side]).some(Boolean));
  const song = await armed(t, patch);
  assert.ok(!song.context.render(50).flatMap((side) => [...side]).some(Boolean));
});

test('pattern.B6.inputs: opening and closing it rebuild nothing, and it ends without a step', async (t) => {
  const { context, audio, stream } = await armed(t, live, new FakeStream(() => 0.5));
  const { node } = audio;
  context.render(20);
  audio.hearInput(undefined);
  assert.ok(stream.track.stopped);
  const [side] = context.render(20);
  assert.equal(audio.node, node);
  assert.ok(side.every((x, i) => Math.abs(x - (side[i - 1] ?? 0.5)) < 0.01));
  assert.equal(side.at(-1), 0);
});

test('pattern.B6.inputs: an engine made again hears it too', async (t) => {
  const { context, audio } = await armed(t, live);
  const { node } = audio;
  const done = rebuilt(audio);
  audio.recover('a test');
  await until(context, done);
  await until(context, audio.load(live));
  assert.notEqual(audio.node, node);
  const from = context.frame;
  assert.ok(counted(context.render(50)[0], from, 0));
});

test('pattern.B6.inputs: the page plays and records while one is open, and no longer', async (t) => {
  const audioSession = { type: 'playback' };
  const { context, audio } = await armed(t, live, undefined, { audioSession });
  const second = await Input.open(context);
  audio.hearInput(undefined);
  assert.equal(audioSession.type, 'play-and-record', 'the other is still open');
  second.close();
  second.close();
  assert.equal(audioSession.type, 'playback');
  const third = await Input.open(context);
  audio.hearInput(third);
  audio.close();
  assert.ok(third.closed, 'the audio takes its input with it');
  assert.equal(audioSession.type, 'playback');
});

test('pattern.B6.inputs: refused, or pulled out, the page has a sentence and the song plays on', async (t) => {
  const audioSession = { type: 'auto' };
  browser(t, { refusal: new DOMException('no', 'NotAllowedError'), audioSession });
  const { context } = await start(t);
  await assert.rejects(Input.open(context), { message: WORDS.MIC_REFUSED });
  assert.equal(audioSession.type, 'auto');
  t.mock.restoreAll();
  t.mock.getter(globalThis, 'navigator', () => ({}));
  await assert.rejects(Input.open(context), { message: WORDS.NO_MIC });
  t.mock.restoreAll();

  const { context: device, audio, input, stream } = await armed(t, patch, new FakeStream(count, { latency: 0.01 }));
  audio.edit(records.play());
  await settle();
  let gone = 0;
  input.ongone = () => gone++;
  stream.track.onended();
  await settle();
  assert.equal(gone, 1);
  assert.equal(input.late(), 480, 'as late as the browser says');
  audio.hearInput(undefined);
  assert.ok(device.render(400)[0].some((x) => Math.abs(x) > 0.01));
});

test('pattern.B6.inputs: the mixer is told how late its input is, and why it has none', async (t) => {
  const stream = new FakeStream(count);
  browser(t, { stream });
  const { audio } = await start(t);
  const said = [];
  const page = { onfed: (late) => said.push(late), tell: (why) => said.push(why) };
  await feed(true, undefined, page);
  assert.deepEqual(said.splice(0), [undefined, fill(WORDS.INPUT_SHUT, WORDS.TAKE_EARLY)]);
  await feed(true, audio, page);
  assert.equal(audio.input.stream, stream);
  assert.deepEqual(said.splice(0), [(1000 * audio.input.late()) / audio.context.sampleRate]);
  stream.track.onended();
  assert.equal(audio.input, undefined);
  assert.deepEqual(said.splice(0), [undefined, WORDS.INPUT_GONE]);
  t.mock.restoreAll();
  browser(t, { refusal: Object.assign(new Error('no'), { name: 'NotAllowedError' }) });
  await feed(true, audio, page);
  assert.deepEqual(said, [undefined, fill(WORDS.INPUT_SHUT, WORDS.MIC_REFUSED)]);
});

test('pattern.B6.inputs: an answer that comes after the input was let go opens nothing', async (t) => {
  const stream = new FakeStream(count);
  browser(t, { stream });
  const { audio } = await start(t);
  const said = [];
  const page = { onfed: (late) => said.push(late), tell: (why) => said.push(why) };
  const slow = feed(true, audio, page);
  await feed(false, audio, page);
  await slow;
  assert.deepEqual([audio.input, stream.track.stopped, said], [undefined, true, []]);
});
