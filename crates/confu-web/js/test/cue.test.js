// The headphones on a pair of their own (docs/PLATFORM.md, "DJ cue"), on the
// real engine: the song with one of its tracks in the headphones.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { records } from '../host.js';
import { FakeDevices, settle } from './fake-audio.js';
import { module, patch, rebuilt, run, start, trap, until } from './running.js';

const BLOCK = 128;
const QUANTA = 400;
const song = JSON.parse(patch);
/** The song, with its drums alone in the headphones. */
const drums = song.modules.find((m) => m.type === 'confu.drums').slot;
const cued = JSON.stringify({ ...song, cue: [drums, 'out', 'out'] });

/** The engine with no page around it, `json` loaded in its second block as
 * the page does, and played after `idle`: its four channels from there. */
function engine(json, apart, idle) {
  const x = new WebAssembly.Instance(module, {}).exports;
  const web = x.confu_create(48_000, BLOCK);
  const put = (bytes) => {
    const at = x.confu_input(web, bytes.length);
    new Uint8Array(x.memory.buffer).set(bytes, at);
    return bytes.length;
  };
  x.confu_apart(web, Number(apart));
  for (let i = 0; i < idle; i++) {
    x.confu_stage(web);
    if (i === 1) assert.equal(x.confu_load(web, put(new TextEncoder().encode(json))), 0);
    x.confu_process(web, BLOCK);
  }
  x.confu_apply(web, put(new Uint8Array(records.play())));
  const out = Array.from({ length: 4 }, () => new Float32Array(BLOCK * QUANTA));
  for (let i = 0; i < QUANTA; i++) {
    x.confu_process(web, BLOCK);
    out.forEach((side, c) => side.set(new Float32Array(x.memory.buffer, x.confu_output(web, c), BLOCK), i * BLOCK));
  }
  x.confu_destroy(web);
  return out;
}

/** The same through the page and the worklet, on a device of `channels`. */
async function page(t, json, channels) {
  const devices = new FakeDevices();
  devices.channels.set('', channels);
  const { context, audio } = await start(t, { devices });
  await until(context, audio.load(json));
  audio.edit(records.play());
  await settle();
  const idle = context.frame / BLOCK;
  return { context, audio, idle, out: context.render(QUANTA) };
}

const loud = (side) => side.some((x) => Math.abs(x) > 0.01);

test('capture.cue: on four outputs the song plays on 1-2 and the headphones on 3-4, to the bit', async (t) => {
  const { audio, idle, out } = await page(t, cued, 4);
  assert.equal(audio.output.apart, true);
  assert.deepEqual(out, engine(cued, true, idle));
  assert.deepEqual(out.slice(0, 2), engine(patch, false, idle).slice(0, 2), 'the song is what it is without headphones');
  assert.ok(loud(out[0]) && loud(out[2]));
  assert.notDeepEqual(out[2], out[0]);
});

test('capture.cue: on two outputs the headphones are heard in place of the song, as ever', async (t) => {
  const plain = await page(t, patch, 2);
  assert.equal(plain.audio.output.apart, false);
  assert.deepEqual(plain.out, engine(patch, false, plain.idle).slice(0, 2));
  const { idle, out } = await page(t, cued, 2);
  assert.deepEqual(out, engine(cued, true, idle).slice(2));
});

test('capture.cue: a song with nothing in the headphones leaves 3-4 silent', async (t) => {
  const { out } = await page(t, patch, 8);
  assert.equal(out.length, 4, 'of eight it takes four');
  assert.ok(loud(out[0]));
  assert.ok(!out[2].some(Boolean) && !out[3].some(Boolean));
});

test('capture.cue: a processor that fails fades all four, without a step', async (t) => {
  const { context, audio } = await page(t, cued, 4);
  const before = context.lastBlock.map((side) => side.at(-1));
  assert.ok(Math.abs(before[2]) > 0);
  trap(audio);
  const out = context.render(1);
  out.forEach((side, c) => {
    assert.ok(Math.abs(side[0] - before[c]) <= Math.abs(before[c]) / 60, `channel ${c} goes on from its last`);
    assert.equal(side.at(-1), 0);
  });
});

test('capture.cue: what is shared is the song, with the headphones in use or not', async (t) => {
  const shared = async (json, channels) => {
    const { context, audio } = await page(t, json, channels);
    const heard = [];
    const over = new Promise((done) => {
      audio.oncaptured = (m) => {
        if (m.samples) heard.push(...m.samples.slice(0, 2 * m.frames));
        if (m.over) done();
      };
    });
    audio.capture(1);
    await until(context, over);
    return heard;
  };
  const alone = await shared(patch, 2);
  assert.ok(alone.length > 2 * 48_000 && loud(alone));
  assert.deepEqual(await shared(cued, 4), alone);
  assert.deepEqual(await shared(cued, 2), alone);
});

test('capture.cue: a device that comes or goes moves the headphones, in the same engine', async (t) => {
  const devices = new FakeDevices(['usb']);
  devices.channels.set('usb', 4);
  const { context, audio } = await start(t, { devices });
  await until(context, audio.load(cued));
  audio.edit(records.play());
  await settle();
  const { node } = audio;
  const moved = async (apart) => {
    await audio.output.queue;
    await run(context, 0.3);
    assert.equal(audio.output.apart, apart);
    const out = context.render(QUANTA);
    assert.equal(out.length, apart ? 4 : 2);
    assert.ok(out.every(loud));
  };
  await moved(false);
  audio.output.choose('usb');
  await moved(true);
  devices.pull('usb');
  await moved(false);
  devices.plug('usb');
  await moved(true);
  assert.equal(audio.node, node);
  assert.deepEqual(context.destination.connected, [node]);
});

test('capture.cue: a processor made as the device goes plays two channels', async (t) => {
  const { context, audio } = await page(t, cued, 4);
  context.devices.channels.set('', 2);
  const done = rebuilt(audio);
  audio.recover('a test');
  await until(context, done);
  assert.deepEqual([audio.output.apart, context.destination.channelCount], [false, 2]);
  assert.deepEqual(context.destination.connected, [audio.node]);
});
