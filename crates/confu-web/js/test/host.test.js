// The browser host on the real engine (`cargo xtask web test`): the page
// side and the worklet over a stand-in for Web Audio. Tests that check a
// ledger row are named by its id.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { Audio, LOADS, Mismatch, PROTOCOL, Refused, STALL_MS, WINDOW, decodeHello, decodeStatus, keyOf, records } from '../host.js';
import { FakeAudioContext, FakeAudioWorkletNode, FakeDevices, readWav, settle } from './fake-audio.js';
import { input, served, worklet } from './site.js';

const repo = new URL('../../../../', import.meta.url);
const wasm = new Uint8Array(served('confu_web.wasm')).buffer;
const module = new WebAssembly.Module(wasm);
const patch = input('patch.json').toString('utf8');
globalThis.AudioWorkletNode = FakeAudioWorkletNode;

const fixture = (name) => {
  const hex = readFileSync(new URL(`tests/protocol/${name}`, repo), 'utf8').trim();
  return Uint8Array.from(hex.match(/../g), (b) => parseInt(b, 16));
};

/** The song as a live edit that rebuilds the modules in `slots` and keeps
 * every other one running. */
function live(slots) {
  const song = JSON.parse(patch);
  const carry = song.modules.filter((m) => !slots.includes(m.slot)).map((m) => [m.slot, m.slot]);
  return JSON.stringify({ ...song, carry });
}

/** The song without the modules in `slots` and their cables: what the
 * page holds after removing a track. */
function without(slots) {
  const song = JSON.parse(patch);
  const kept = (slot) => !slots.includes(slot);
  return {
    ...song,
    modules: song.modules.filter((m) => kept(m.slot)),
    cables: song.cables.filter((c) => kept(c.from[0]) && kept(c.to[0])),
    midi: song.midi.filter((r) => kept(r.slot)),
  };
}

/** A note record (crates/confu-engine/src/protocol.rs). */
function note(slot, on) {
  const bytes = new Uint8Array(16);
  const v = new DataView(bytes.buffer);
  v.setUint16(0, 2, true);
  v.setUint16(2, 12, true);
  v.setUint16(4, slot, true);
  bytes[6] = on ? 1 : 0;
  v.setFloat32(12, 1, true);
  return bytes.buffer;
}

/** Slots of the song's pedals. */
const pedals = JSON.parse(patch)
  .modules.filter((m) => /delay|reverb|drive|chorus|punch/.test(m.type))
  .map((m) => m.slot);

async function start(t, options = {}) {
  const context = new FakeAudioContext(options);
  await context.audioWorklet.addModule(worklet);
  const audio = new Audio(context, wasm, module, () => patch, context.devices);
  await audio.boot();
  t.after(() => audio.close());
  return { context, audio };
}

/** Renders `seconds` in steps of about one status report, letting the
 * messages between the threads through after each. */
async function run(context, seconds) {
  const step = Math.ceil(context.sampleRate / 30 / context.renderQuantumSize);
  const quanta = Math.round((seconds * context.sampleRate) / context.renderQuantumSize);
  for (let done = 0; done < quanta; done += step) {
    context.render(Math.min(step, quanta - done));
    await settle();
  }
}

/** Renders a quantum at a time until `promise` settles, as the device
 * would. */
async function until(context, promise) {
  let settled = false;
  const result = promise.finally(() => (settled = true));
  // Handled here, so a rejection is the caller's to see, not an unhandled one.
  result.catch(() => {});
  for (let i = 0; i < 4000 && !settled; i++) {
    context.render(1);
    await settle();
  }
  return result;
}

/** Loads the song and plays it in the block it is in place. */
async function play(context, audio) {
  const loaded = audio.load(patch);
  audio.edit(records.play());
  await until(context, loaded);
}

/** Makes the processor's next block trap, as a fault in the engine would. */
function trap(audio) {
  const processor = audio.node.processor;
  processor.x = {
    ...processor.x,
    confu_process() {
      throw new Error('a trap');
    },
  };
}

const rebuilt = (audio) => new Promise((resolve) => (audio.onrebuild = resolve));

test('pattern.F5: the page reads the hello and the status as the engine writes them', () => {
  assert.deepEqual(decodeHello(fixture('hello.hex').buffer), {
    protocol: 15,
    engine: [1, 2, 3],
    flags: 1,
    sampleRate: 48000,
    maxBlock: 128,
    memoryPages: 300,
    outputs: 2,
    inputs: 0,
  });
  assert.deepEqual(decodeStatus(fixture('status.hex').buffer), {
    playing: true,
    countingIn: false,
    step: 2,
    eased: false,
    resting: false,
    trips: 6,
    frames: Number(0x0102030405060708n),
    ticks: 1920.5,
    lateEvents: 2,
    droppedEvents: 3,
    droppedMidi: 4,
    lostMidi: 5,
    peak: [0.5, -0],
    load: 0.75,
    worst: 1.25,
    xruns: 7,
    droppedFrames: 8,
    timerErrors: 9,
    callbackLoad: 0.5,
    callbackWorst: 1.5,
    callbackOver: 10,
    steady: 0.25,
  });
  // Too short, or a length past the bytes: refused.
  assert.equal(decodeHello(fixture('hello.hex').slice(0, 24).buffer), undefined);
  const longer = fixture('status.hex');
  longer[0] += 8;
  assert.equal(decodeStatus(longer.buffer), undefined);
});

test('pattern.F5: the page and the worklet carry a whole status', () => {
  const { length } = fixture('status.hex');
  for (const file of ['host.js', 'worklet.js']) {
    const text = readFileSync(new URL(`../${file}`, import.meta.url), 'utf8');
    assert.equal(Number(text.match(/^const STATUS_LEN = (\d+);$/m)?.[1]), length, file);
  }
});

test('pattern.F5: the transport and MIDI records match the engine encoder byte for byte', () => {
  // The shared fixture holds SetParam (12 bytes) and Note (16) first.
  const bytes = fixture('fixture.hex').subarray(28, 48);
  const ours = new Uint8Array(records.join(records.play(), records.stop(), records.seek(1920)));
  assert.deepEqual(ours, bytes);
  // It ends with Midi (16 bytes), Select (12) and MidiInput (8).
  const tail = fixture('fixture.hex').slice(-36);
  assert.deepEqual(new Uint8Array(records.midi(1, 48_000, Uint8Array.of(0x90, 60, 100))), tail.subarray(0, 16));
  assert.deepEqual(new Uint8Array(records.midiInput(2, true, 9)), tail.subarray(28));
});

test('pattern.F5: the engine answers with its protocol, rate, block and channels', async (t) => {
  const { audio } = await start(t, { renderQuantumSize: 256 });
  const { protocol, sampleRate, maxBlock, outputs, inputs, flags } = audio.hello;
  assert.deepEqual(
    { protocol, sampleRate, maxBlock, outputs, inputs },
    { protocol: PROTOCOL, sampleRate: 48000, maxBlock: 256, outputs: 2, inputs: 0 },
  );
  assert.equal(flags & 1, 1, 'built with SIMD128');
});

test('pattern.F5: the page refuses an engine older than its protocol, and one at another rate', async (t) => {
  for (const [field, at, value, message] of [
    ['protocol', 2, PROTOCOL - 1, /reload/],
    ['sample rate', 12, 44100, /44100 Hz/],
  ]) {
    const context = new FakeAudioContext();
    await context.audioWorklet.addModule(worklet);
    // The worklet's hello, rewritten as the page receives it.
    const Node = globalThis.AudioWorkletNode;
    globalThis.AudioWorkletNode = class extends Node {
      constructor(...args) {
        super(...args);
        let handler;
        Object.defineProperty(this.port, 'onmessage', {
          get: () => handler,
          set: (f) => {
            handler = f && ((e) => {
              if (e.data.type === 'hello') {
                const v = new DataView(e.data.bytes);
                if (field === 'protocol') v.setUint16(at, value, true);
                else v.setFloat32(at, value, true);
              }
              f(e);
            });
          },
        });
      }
    };
    const audio = new Audio(context, wasm, module, () => patch);
    try {
      await assert.rejects(audio.boot(), (error) => error instanceof Mismatch && message.test(error.message));
    } finally {
      globalThis.AudioWorkletNode = Node;
    }
    await settle();
    context.render(1);
    assert.equal(context.nodes[0].done, true, `the refused ${field}'s processor stopped`);
    assert.equal(audio.node, undefined);
  }
});

test('audio-host.starts-audio-from-engine-bytes-when: the worklet compiles the bytes itself', async (t) => {
  const { context, audio } = await start(t, { cloneModules: false });
  assert.equal(audio.cloneModules, false);
  await play(context, audio);
  await run(context, 0.5);
  assert.equal(audio.status.playing, true);
  assert.ok(Math.max(...audio.status.peak) > 0, 'it sounds');
});

for (const quantum of [128, 256]) {
  test(`pattern.B13: the song plays the native render's samples bit for bit in blocks of ${quantum}`, async (t) => {
    const native = readWav(input('native.wav'));
    const { context, audio } = await start(t, { renderQuantumSize: quantum });
    await play(context, audio);
    // `until` stopped after the block the song started in.
    const frames = native[0].length;
    const heard = [new Float32Array(frames), new Float32Array(frames)];
    heard[0].set(context.lastBlock[0]);
    heard[1].set(context.lastBlock[1]);
    for (let at = quantum; at < frames; at += quantum) {
      const block = context.render(1);
      const n = Math.min(quantum, frames - at);
      heard[0].set(block[0].subarray(0, n), at);
      heard[1].set(block[1].subarray(0, n), at);
    }
    for (let c = 0; c < 2; c++) {
      const a = new Uint32Array(heard[c].buffer);
      const b = new Uint32Array(native[c].buffer);
      const first = a.findIndex((bits, i) => bits !== b[i]);
      assert.equal(first, -1, `channel ${c} differs from frame ${first}: ${heard[c][first]} ≠ ${native[c][first]}`);
    }
    assert.ok(native[0].some((x) => x !== 0), 'the reference is not silence');
  });
}

test('audio-host.worklet-drives-real-playhead-output-meter: status 30 times a second', async (t) => {
  const { context, audio } = await start(t);
  const reports = [];
  audio.onstatus = (status, at, bytes) => reports.push({ ...status, at, bytes: bytes.slice() });
  await play(context, audio);
  reports.length = 0;
  await run(context, 1);
  assert.ok(Math.abs(reports.length - 30) <= 1, `${reports.length} reports`);
  const last = reports.at(-1);
  // Whole, as long as it says, with the demo's sequencers' playheads.
  const v = new DataView(last.bytes.buffer);
  assert.equal(last.bytes.length, v.getUint16(0, true));
  assert.ok(v.getUint16(96, true) > 0, 'the sequencers say where they are');
  assert.equal(last.playing, true);
  assert.ok(last.ticks > 0, 'the playhead moves');
  assert.ok(Math.max(...last.peak) > 0 && Math.max(...last.peak) <= 4, `peak ${last.peak}`);
  assert.ok(reports.every((r, i) => i === 0 || (r.frames > reports[i - 1].frames && r.at > reports[i - 1].at)));
  assert.ok(reports.every((r, i) => i === 0 || r.ticks > reports[i - 1].ticks));
  // Reports the page has not handed back hold the worklet to four.
  reports.length = 0;
  context.render(Math.round(context.sampleRate / context.renderQuantumSize));
  await settle();
  assert.equal(reports.length, 4);
});

test('audio-host.shows-output-clock: a status is drawn as its sound leaves the device, in order', async (t) => {
  const { context, audio } = await start(t);
  const [made, heard] = [[], []];
  audio.onstatus = (s) => made.push(s.frames);
  audio.onheard = (bytes) => heard.push(decodeStatus(bytes.buffer).frames);
  const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
  // A speaker eighty milliseconds behind the engine.
  let behind = 0.08;
  context.getOutputTimestamp = () => ({ contextTime: context.currentTime - behind, performanceTime: 1 });
  await run(context, 0.1);
  assert.ok(made.length >= 2, `${made.length} made`);
  assert.deepEqual(heard, [], 'nothing before its sound');
  await wait(150);
  assert.deepEqual(heard, made, 'then all of them, in order');
  // One that stands still, minutes behind, holds nothing back for long.
  behind = 60;
  await run(context, 0.1);
  await wait(320);
  assert.deepEqual(heard, made);
  // Where the browser cannot say, at once.
  context.getOutputTimestamp = undefined;
  await run(context, 0.1);
  assert.deepEqual(heard, made);
});

test('edits and loads apply in the order sent', async (t) => {
  const { context, audio } = await start(t);
  await play(context, audio);
  await run(context, 0.1);
  // A fresh load stops the transport at its start, after the seek before it.
  audio.edit(records.seek(3840));
  await until(context, audio.load(patch));
  await run(context, 0.1);
  assert.equal(audio.status.playing, false);
  assert.equal(audio.status.ticks, 0);
  // A seek sent after it lands after it.
  const loaded = audio.load(patch);
  audio.edit(records.seek(1920));
  await until(context, loaded);
  await run(context, 0.1);
  assert.equal(audio.status.ticks, 1920);
});

test('previews with one key collapse to the newest', async (t) => {
  const { context, audio } = await start(t);
  await until(context, audio.load(patch));
  for (let i = 1; i <= 40; i++) audio.edit(records.seek(i * 10), 'position');
  audio.edit(records.seek(1000));
  for (let i = 1; i <= 3; i++) audio.edit(records.seek(2000 + i), 'position');
  await run(context, 0.1);
  assert.equal(audio.status.ticks, 2003);
  assert.equal(audio.drained, audio.ticket);
});

test('edits past the window ask the page for its whole state', async (t) => {
  const { context, audio } = await start(t);
  await until(context, audio.load(patch));
  let resyncs = 0;
  audio.onresync = () => resyncs++;
  for (let i = 0; i < WINDOW; i++) assert.equal(audio.edit(records.seek(i)), true);
  assert.equal(audio.edit(records.seek(1)), false, 'the one past the window waits');
  assert.equal(audio.edit(records.seek(2)), false, 'and so does what follows');
  await run(context, 0.1);
  assert.equal(resyncs, 1, 'once caught up, the page sends its state');
  assert.equal(audio.edit(records.seek(7)), true, 'then edits flow again');
});

test('a malformed edit is cut short with a warning', async (t) => {
  const { context, audio } = await start(t);
  const warnings = [];
  audio.onwarning = (text) => warnings.push(text);
  audio.edit(new Uint8Array([5, 0, 8, 0, 1, 2]).buffer);
  await run(context, 0.05);
  assert.equal(warnings.length, 1);
});

test('audio-host.live-pedal-edit-builds-while-playing: the song plays on, unchanged, until the edit is in place', async (t) => {
  assert.ok(pedals.length >= 2, `the song has pedals: ${pedals}`);
  const a = await start(t);
  const b = await start(t);
  await play(a.context, a.audio);
  await play(b.context, b.audio);
  await run(a.context, 0.3);
  await run(b.context, 0.3);
  const before = b.audio.status.ticks;
  const loaded = b.audio.load(live([pedals[0]]));
  const blocks = [];
  let settled = false;
  loaded.finally(() => (settled = true));
  while (!settled && blocks.length < 100) {
    blocks.push([a.context.render(1), b.context.render(1)]);
    await settle();
  }
  await loaded;
  // The edit arrives after the first block, is parsed in the second, its
  // pedal built in the third, and in place for the fourth: until then the
  // song plays as if untouched.
  assert.equal(blocks.length, 4);
  for (const [x, y] of blocks.slice(0, -1)) assert.deepEqual(y, x);
  await run(b.context, 0.1);
  assert.equal(b.audio.status.playing, true);
  assert.ok(b.audio.status.ticks > before);
});

test('audio-host.live-pedal-edits-faster-than-they-build: each lands, in order, and the song plays on', async (t) => {
  const { context, audio } = await start(t);
  await play(context, audio);
  await run(context, 0.2);
  const order = [];
  const first = audio.load(live(pedals)).then(() => order.push(1));
  const second = audio.load(live([pedals[0]])).then(() => order.push(2));
  const third = audio.load(live([pedals[1]])).then(() => order.push(3));
  await until(context, Promise.all([first, second, third]));
  assert.deepEqual(order, [1, 2, 3]);
  await run(context, 0.1);
  assert.equal(audio.status.playing, true);
});

test('a song the engine refuses on a new processor too fails with its reason', async (t) => {
  const { context, audio } = await start(t);
  const broken = '{"not": "a patch"';
  audio.state = () => broken;
  await assert.rejects(until(context, audio.load(broken)), Refused);
  assert.equal(context.nodes.length, 2, 'it was tried on a new processor');
});

/** The patches each processor made after this call is sent, parsed. */
function loadsSent(audio) {
  const sent = [];
  const make = audio.makeNode.bind(audio);
  audio.makeNode = (options) => {
    const node = make(options);
    const loads = [];
    sent.push(loads);
    const post = node.port.postMessage.bind(node.port);
    node.port.postMessage = (m, transfer) => {
      if (m.type === 'load') loads.push(JSON.parse(new TextDecoder().decode(m.bytes)));
      post(m, transfer);
    };
    return node;
  };
  return sent;
}

/** Makes the processor refuse its next load, as a broken one would. */
function mangle(audio) {
  const port = audio.node.port;
  const post = port.postMessage.bind(port);
  port.postMessage = (m, transfer) =>
    post(m.type === 'load' ? { ...m, bytes: new Uint8Array([0x7b]).buffer } : m, transfer);
}

{
  const id = 'audio-host.new-processor-gets-whole-patch';
  test(`${id}: a replacement during a pedal edit loads the whole song, the removed track gone, no note held`, async (t) => {
    const { context, audio } = await start(t);
    await until(context, audio.load(patch));
    const song = JSON.parse(patch);
    const synth = song.modules.findLast((m) => m.type === 'confu.synth').slot;
    const track = song.cables.find((c) => c.to[0] === synth).from[0];
    audio.edit(note(synth, true));
    await run(context, 0.2);
    assert.ok(Math.max(...audio.status.peak) > 0, 'the held note sounds');
    const sent = loadsSent(audio);
    let resyncs = 0;
    audio.onresync = () => resyncs++;
    const replaced = rebuilt(audio);

    // The pedal edit is in flight when the processor fails.
    const edit = audio.load(live([pedals[0]]));
    trap(audio);
    context.render(2);
    await settle(1);
    assert.ok(audio.rebuilding && !audio.node, 'a new processor starts');
    // While it starts, the page removes the track and lets the note go:
    // a live delta against the old processor, and a release it never held.
    const removed = without([track, synth]);
    audio.state = () => JSON.stringify(removed);
    const carry = removed.modules.map((m) => [m.slot, m.slot]);
    const stale = audio.load(JSON.stringify({ ...removed, carry }));
    assert.equal(audio.edit(note(synth, false)), false, 'the release waits for the new processor');

    await until(context, replaced);
    await until(context, Promise.all([edit, stale]));
    assert.deepEqual(sent, [[removed]], 'one load, the whole song, before any delta');
    await run(context, 0.5);
    assert.equal(resyncs, 1, 'the dropped release comes back with the resync');
    assert.equal(Math.max(...audio.status.peak), 0, 'no note hangs');
  });

  test(`${id}: a refused live load is retried as the whole song`, async (t) => {
    const { context, audio } = await start(t);
    await play(context, audio);
    await run(context, 0.2);
    const sent = loadsSent(audio);
    mangle(audio);
    await until(context, audio.load(live([pedals[0]])));
    assert.deepEqual(sent, [[JSON.parse(patch)]]);
    await run(context, 0.1);
    assert.equal(audio.status.playing, false, 'stopped at the start');
    assert.equal(audio.status.ticks, 0);
  });

  test(`${id}: loads past the window wait for a resync`, async (t) => {
    const { context, audio } = await start(t);
    await play(context, audio);
    await run(context, 0.1);
    let resyncs = 0;
    audio.onresync = () => resyncs++;
    const loads = [];
    for (let i = 0; i < LOADS + 2; i++) loads.push(audio.load(live([pedals[i % pedals.length]])));
    assert.equal(audio.loads.size, LOADS, 'the rest were dropped');
    await until(context, Promise.all(loads));
    await run(context, 0.1);
    assert.equal(resyncs, 1, 'once caught up, the page sends its state');
    await until(context, audio.load(live(pedals)));
    assert.equal(audio.loads.size, 0, 'then loads flow again');
    assert.equal(audio.status.playing, true);
  });
}

test('audio-host.rejected-song-load-recovers-new-song: on the same context, stopped', async (t) => {
  const { context, audio } = await start(t);
  await play(context, audio);
  await run(context, 0.2);
  mangle(audio);
  let reason;
  audio.onrebuild = (r) => (reason = r);
  await until(context, audio.load(patch));
  assert.equal(reason, 'the engine refused a load');
  assert.equal(context.nodes.length, 2);
  assert.deepEqual(context.destination.connected, [context.nodes[1]]);
  assert.equal(context.nodes[0].done, true, 'the first processor stopped');
  await run(context, 0.1);
  assert.equal(audio.status.playing, false, 'the new song waits, stopped');
  assert.equal(audio.status.ticks, 0);
});

for (const playing of [false, true]) {
  const id = `audio-host.rebuilds-crashed-audio-processor-while-${playing ? 'playing' : 'paused'}`;
  test(`${id}: fades out, then restores the state and the position`, async (t) => {
    const { context, audio } = await start(t);
    await play(context, audio);
    await run(context, 0.5);
    if (!playing) {
      audio.edit(records.stop());
      await run(context, 0.1);
    }
    const before = audio.status;
    assert.equal(before.playing, playing);
    let states = 0;
    audio.state = () => (states++, patch);
    trap(audio);
    // The fault's block ramps from the last sample to silence in 64 frames.
    const last = context.lastBlock[0].at(-1);
    const [left] = context.render(1);
    assert.equal(left[0], Math.fround(last * (63 / 64)));
    assert.ok(left.subarray(63).every((x) => x === 0));
    // The next raises it, and the page rebuilds.
    assert.equal(await until(context, rebuilt(audio)), 'the audio processor failed');
    assert.equal(context.nodes.length, 2);
    assert.equal(states, 1, "the page's state was loaded");
    await run(context, 0.2);
    assert.equal(audio.status.playing, playing);
    if (playing) assert.ok(audio.status.ticks > before.ticks);
    else assert.equal(audio.status.ticks, before.ticks);
  });
}

test('Light: the engine moves to a context of a lower rate, stopped where it was, and a play sent meanwhile counts', async (t) => {
  const { context, audio } = await start(t);
  await play(context, audio);
  await run(context, 0.5);
  audio.edit(records.stop());
  await run(context, 0.1);
  const { ticks } = audio.status;
  const [old] = context.nodes;
  const light = new FakeAudioContext({ sampleRate: 32_000, devices: context.devices });
  audio.onrebuild = () => assert.fail('nothing failed');
  // The page's answer when the player pressed Play in the same moment.
  let asked = 0;
  audio.onresync = () => (asked++, audio.edit(records.play()));
  const moved = audio.move(light, worklet);
  assert.equal(audio.edit(records.play()), false, 'dropped, until the engine is there');
  await until(light, moved);
  context.render(1);
  assert.equal(old.done, true, 'the old processor stopped');
  assert.equal(audio.context, light);
  assert.equal(audio.hello.sampleRate, 32_000);
  assert.equal(asked, 1);
  await run(light, 0.5);
  assert.equal(audio.status.playing, true);
  const beats = (audio.status.ticks - ticks) / 960;
  const second = JSON.parse(patch).tempo / 60;
  assert.ok(Math.abs(beats - 0.5 * second) < 0.1 * second, `on from its place, in time: ${beats} beats`);
});

test('Light: a move with nothing sent meanwhile stays stopped, on the chosen device', async (t) => {
  const { context, audio } = await start(t);
  context.devices.ids.add('desk');
  await audio.output.choose('desk');
  const light = new FakeAudioContext({ sampleRate: 32_000, devices: context.devices });
  await until(light, audio.move(light, worklet));
  await run(light, 0.2);
  assert.equal(audio.status.playing, false);
  assert.equal(light.sinkId, 'desk');
  // The old one closes: that is no interruption, wherever the new one is.
  audio.oninterrupted = () => assert.fail('the old context spoke');
  light.state = 'suspended';
  context.setState('closed');
});

test('studio.blend-controls: a processor replacement restores the selected take before loading the deck', async (t) => {
  const { context, audio } = await start(t);
  const frames = 16_384;
  const bytes = new Uint8Array(48 + 4 * frames);
  const view = new DataView(bytes.buffer);
  bytes.fill(0x55, 0, 32);
  bytes.set(new TextEncoder().encode('CFP1'), 32);
  [48_000, 1, frames].forEach((value, i) => view.setUint32(36 + 4 * i, value, true));
  for (let i = 0; i < frames; i++) view.setFloat32(48 + 4 * i, 0.25, true);
  const deck = {
    tempo: 120,
    modules: [{ slot: 0, type: 'confu.deck', params: { play: 1 }, data: [[0, ...Array(16).fill(0x5555)]] }],
    cables: [],
    output: [0, 'l', 'r'],
    assets: { ['55'.repeat(32)]: bytes.length - 32 },
  };
  const broken = bytes.slice(0, 48);
  await assert.rejects(until(context, audio.prepareTake(broken, () => assert.fail('an incomplete take was selected'))),
    /Incomplete sample/);
  await until(context, audio.prepareTake(bytes, () => { audio.state = () => JSON.stringify(deck); }));
  await until(context, audio.load(audio.state()));
  await run(context, 0.03);
  assert.equal(context.lastBlock[0].at(-1), 0.25);
  trap(audio);
  assert.equal(await until(context, rebuilt(audio)), 'the audio processor failed');
  await run(context, 0.03);
  assert.equal(context.lastBlock[0].at(-1), 0.25);
});

/** A steady sound of `frames` at `value` under the digest `byte` repeated, as
 * the importer makes it, and the patch of a deck that plays it. */
function steady(byte, value, frames = 96_000) {
  const bytes = new Uint8Array(48 + 4 * frames);
  const view = new DataView(bytes.buffer);
  bytes.fill(byte, 0, 32);
  bytes.set(new TextEncoder().encode('CFP1'), 32);
  [48_000, 1, frames].forEach((n, i) => view.setUint32(36 + 4 * i, n, true));
  for (let i = 0; i < frames; i++) view.setFloat32(48 + 4 * i, value, true);
  const hash = byte.toString(16).padStart(2, '0').repeat(32);
  const patch = JSON.stringify({
    tempo: 120,
    modules: [{ slot: 0, type: 'confu.deck', params: { play: 1 }, data: [[0, ...Array(16).fill(byte * 257)]] }],
    cables: [],
    output: [0, 'l', 'r'],
    assets: { [hash]: bytes.length - 32 },
  });
  return { hash, bytes, patch };
}

test('pattern.E2: the engine gets each sound a patch plays from the store, again after the patch drops it and after a rebuild', async (t) => {
  const { context, audio } = await start(t);
  const [a, b] = [steady(0x55, 0.25), steady(0x66, 0.5)];
  const asked = [];
  const absent = [];
  const kept = [a, b];
  audio.sounds = async (hash) => {
    asked.push(hash);
    return kept.find((sound) => sound.hash === hash)?.bytes;
  };
  audio.onmissing = (hash) => absent.push(hash);
  const plays = async (patch, level) => {
    audio.state = () => patch;
    await until(context, audio.load(patch));
    await run(context, 0.2);
    assert.equal(context.lastBlock[0].at(-1), level);
  };
  await plays(a.patch, 0.25);
  await plays(a.patch, 0.25);
  assert.deepEqual(asked, [a.hash], 'a sound the engine has is not sent again');
  await plays(b.patch, 0.5);
  await plays(a.patch, 0.25);
  assert.deepEqual(asked, [a.hash, b.hash, a.hash], 'a sound the engine let go comes back');
  trap(audio);
  await until(context, rebuilt(audio));
  await run(context, 0.2);
  assert.equal(context.lastBlock[0].at(-1), 0.25);

  const gone = steady(0x77, 1);
  await plays(gone.patch, 0);
  await plays(gone.patch, 0);
  assert.deepEqual(absent, [gone.hash], 'a sound nobody has is told once, and stays silent');
  kept.push(gone);
  audio.found(gone.hash);
  await run(context, 0.2);
  assert.equal(context.lastBlock[0].at(-1), 1, 'until its file is loaded again');
  await plays(b.patch, 0.5);
});

test('studio.blend-controls: a prepared take goes to the engine once, and takes its room', async (t) => {
  const { context, audio } = await start(t);
  const [a, b] = [steady(0x55, 0.25), steady(0x66, 0.5)];
  const sent = [];
  audio.sendTake = (bytes) => {
    sent.push(keyOf(bytes));
    return Audio.prototype.sendTake.call(audio, bytes);
  };
  audio.room = a.bytes.length + 1000;
  audio.sounds = async (hash) => [a, b].find((sound) => sound.hash === hash)?.bytes;
  await until(context, audio.prepareTake(a.bytes, () => {}));
  const both = { ...JSON.parse(a.patch), assets: { ...JSON.parse(a.patch).assets, ...JSON.parse(b.patch).assets } };
  await until(context, audio.load(JSON.stringify(both)));
  await run(context, 0.2);
  assert.equal(context.lastBlock[0].at(-1), 0.25);
  assert.deepEqual(sent, [a.hash]);
});

test('studio.set: every take on a deck comes back after a processor is replaced, and one no deck plays is let go', async (t) => {
  const { context, audio } = await start(t);
  const [a, b] = [steady(0x55, 0.25), steady(0x66, 0.5)];
  // Two decks into one output.
  const [one, two] = [a, b].map(({ patch }) => JSON.parse(patch));
  const both = JSON.stringify({
    ...one,
    modules: [one.modules[0], { ...two.modules[0], slot: 1 }, { slot: 2, type: 'confu.clubmixer', params: {} }],
    cables: [0, 1].flatMap((deck) => ['l', 'r'].map((side) => ({ from: [deck, side], to: [2, `ch${deck + 1}_${side}`] }))),
    output: [2, 'l', 'r'],
    assets: { ...one.assets, ...two.assets },
  });
  const plays = async (patch) => {
    audio.state = () => patch;
    await until(context, audio.load(patch));
    await run(context, 0.2);
    return context.lastBlock[0].at(-1);
  };
  await until(context, audio.prepareTake(a.bytes, () => {}));
  await plays(a.patch);
  await until(context, audio.prepareTake(b.bytes, () => {}));
  const level = await plays(both);
  assert.ok(level > 0.6, `both are heard: ${level}`);
  trap(audio);
  await until(context, rebuilt(audio));
  await run(context, 0.2);
  assert.equal(context.lastBlock[0].at(-1), level);
  // A third does not fit beside them, and does once one has left.
  audio.room = 2.5 * a.bytes.length;
  const c = steady(0x77, 0.125);
  await assert.rejects(until(context, audio.prepareTake(c.bytes, () => assert.fail('selected'))), /no room for another take/);
  await plays(b.patch);
  assert.deepEqual(audio.takes.map(keyOf), [b.hash]);
  await until(context, audio.prepareTake(c.bytes, () => {}));
});

test('pattern.E2: a sound this device has no room for is silent and told, and plays once another left', async (t) => {
  const { context, audio } = await start(t);
  const [a, b] = [steady(0x55, 0.25), steady(0x66, 0.5)];
  const told = [];
  audio.room = a.bytes.length + 1000;
  audio.sounds = async (hash) => [a, b].find((sound) => sound.hash === hash)?.bytes;
  audio.onmissing = (hash, crowded) => told.push([hash, crowded]);
  const plays = async (patch, level) => {
    await until(context, audio.load(patch));
    await run(context, 0.2);
    assert.equal(context.lastBlock[0].at(-1), level);
  };
  // The song has both; the deck of `a` plays, then that of `b`.
  const { assets } = JSON.parse(b.patch);
  const both = (patch) => JSON.stringify({ ...JSON.parse(patch), assets: { ...JSON.parse(a.patch).assets, ...assets } });
  await plays(both(a.patch), 0.25);
  await plays(both(b.patch), 0);
  assert.deepEqual(told, [[b.hash, true]], 'told once');
  await plays(b.patch, 0.5);
  await plays(a.patch, 0.25);
  assert.equal(told.length, 1, 'one that waits for the other to leave is not told');
});

test('pattern.E2: a sound that came in before an older patch did plays all the same', async (t) => {
  const { context, audio } = await start(t);
  const sound = steady(0x55, 0.25, 16_384);
  audio.sounds = async () => sound.bytes;
  // The song has no sound and takes the engine a block a module: it is in
  // after the sound, which then leaves with the patch before.
  audio.load(patch);
  await until(context, audio.load(sound.patch));
  await run(context, 0.1);
  assert.equal(context.lastBlock[0].at(-1), 0.25);
});

test('pattern.D8: an injected failure recovers within one second', async (t) => {
  const { context, audio } = await start(t);
  await play(context, audio);
  await run(context, 0.3);
  const from = context.frame;
  trap(audio);
  await until(context, rebuilt(audio));
  // The transport edit the rebuild sent applies in the next block.
  context.render(1);
  await settle();
  const seconds = (context.frame - from) / context.sampleRate;
  assert.ok(seconds < 1, `${seconds} s`);
  await run(context, 0.1);
  assert.equal(audio.status.playing, true);
});

test('pattern.D8: a processor that stops reporting while the audio runs is rebuilt', async (t) => {
  t.mock.timers.enable({ apis: ['setInterval'] });
  const { context, audio } = await start(t);
  await until(context, audio.load(patch));
  await run(context, 0.1);
  // Not while the context is suspended: nothing renders then.
  await audio.suspend();
  t.mock.timers.tick(STALL_MS * 3);
  assert.equal(context.nodes.length, 1);
  await audio.resume();
  audio.node.port.other.held = true;
  const reason = rebuilt(audio);
  // The clock runs on: the device is there, the processor is not.
  context.render(1);
  t.mock.timers.tick(STALL_MS / 2);
  assert.equal(context.nodes.length, 1, 'one quiet check is not a stall');
  context.render(1);
  t.mock.timers.tick(STALL_MS / 2);
  assert.equal(await until(context, reason), 'the audio processor stalled');
  assert.equal(context.nodes.length, 2);
  assert.equal(context.nodes[0].done, true, 'the stalled processor was stopped');
});

test('pattern.B6: the chosen output plays the audio; where a page cannot choose, the system\'s device does', async (t) => {
  const { context, audio } = await start(t, { devices: new FakeDevices(['usb']) });
  const moves = [];
  audio.output.onchange = (output) => moves.push(output.using);
  assert.equal(audio.output.chooses, true);
  assert.deepEqual(await audio.output.list(), [{ id: 'usb', label: 'usb' }], 'the system\'s device is not listed');
  await audio.output.choose('usb');
  assert.equal(context.sinkId, 'usb');
  await audio.output.choose('');
  assert.equal(context.sinkId, '');
  assert.deepEqual(moves, ['usb', '']);

  const other = await start(t, { chooses: false, devices: new FakeDevices(['usb']) });
  assert.equal(other.audio.output.chooses, false);
  await other.audio.output.choose('usb');
  assert.equal(other.audio.output.using, '');
});

test('pattern.B6: an output that goes hands the audio to the system\'s device, and takes it back when it returns', async (t) => {
  const devices = new FakeDevices(['usb']);
  const { context, audio } = await start(t, { devices });
  await audio.output.choose('usb');
  await play(context, audio);
  await run(context, 0.2);
  const events = [];
  audio.oninterrupted = (on) => events.push(['interrupted', on]);
  audio.output.onchange = (output) => events.push(['using', output.using]);
  const ticks = audio.status.ticks;
  devices.pull('usb');
  await audio.output.queue;
  assert.equal(context.state, 'running');
  assert.equal(context.sinkId, '');
  await run(context, 0.1);
  assert.ok(audio.status.ticks > ticks, 'playback went on from where it was');
  devices.plug('usb');
  await audio.output.queue;
  assert.equal(context.sinkId, 'usb');
  assert.deepEqual(events, [['using', ''], ['using', 'usb']], 'no interruption on the way');
  assert.equal(audio.status.playing, true);
});

test('pattern.B6: an output that goes while the list cannot name devices still hands the audio over', async (t) => {
  const devices = new FakeDevices(['usb'], { named: false });
  const { context, audio } = await start(t, { devices });
  await audio.output.choose('usb');
  await play(context, audio);
  devices.pull('usb');
  await audio.output.queue;
  assert.equal(context.state, 'running');
  assert.equal(context.sinkId, '');
});

test('pattern.B6: a chosen output that is not there yet plays on the system\'s device until it comes', async (t) => {
  const devices = new FakeDevices();
  const { context, audio } = await start(t, { devices });
  await audio.output.choose('usb');
  assert.equal(context.sinkId, '');
  assert.equal(audio.output.wanted, 'usb');
  devices.plug('usb');
  await audio.output.queue;
  assert.equal(context.sinkId, 'usb');
});

test('pattern.B6: audio that lost its only device waits for a new one or a gesture', async (t) => {
  const devices = new FakeDevices();
  const { context, audio } = await start(t, { devices });
  await play(context, audio);
  const events = [];
  audio.oninterrupted = (on) => events.push(on);
  devices.pull('');
  await audio.output.queue;
  assert.equal(context.state, 'suspended');
  assert.deepEqual(events, [true], 'nothing to play on: the page asks for a gesture');
  devices.plug('');
  await audio.output.queue;
  assert.equal(context.state, 'running');
  assert.deepEqual(events, [true, false]);
  assert.equal(context.nodes.length, 1, 'the processor was not the fault');
});

test('pattern.B6: a clock that stands still while the audio runs asks for the device again, then waits for a gesture', async (t) => {
  t.mock.timers.enable({ apis: ['setInterval'] });
  const { context, audio } = await start(t);
  await play(context, audio);
  const events = [];
  audio.oninterrupted = (on) => events.push(on);
  const suspend = t.mock.method(context, 'suspend');
  // Nothing renders from here: the clock stands.
  t.mock.timers.tick(STALL_MS / 2);
  t.mock.timers.tick(STALL_MS);
  await audio.output.queue;
  assert.equal(suspend.mock.callCount(), 1, 'it let the device go');
  assert.equal(context.state, 'running', 'and asked for it again');
  assert.deepEqual(events, []);
  t.mock.timers.tick(STALL_MS);
  await audio.output.queue;
  assert.equal(context.state, 'suspended');
  assert.deepEqual(events, [true]);
  assert.equal(context.nodes.length, 1, 'the processor was not the fault');
  await audio.resume();
  assert.deepEqual(events, [true, false]);
});

test('input.press-to-sound: from the event to when the block that plays its edit leaves the device', async (t) => {
  const { context, audio } = await start(t);
  await until(context, audio.load(patch));
  const presses = [];
  audio.onpress = (times) => presses.push(times);
  audio.measure(0);
  assert.deepEqual(audio.presses, [], 'no edit sent yet: nothing to time');
  await context.suspend();
  audio.edit(records.stop());
  audio.measure(0);
  assert.deepEqual(audio.presses, [], 'the audio waits: no latency to time');
  await context.resume();
  context.clock = 1000;
  context.outputLatency = 0.012;
  audio.edit(records.play());
  audio.measure(990);
  await settle();
  context.render(1);
  await settle();
  // The block that applied the edit ends at the context's time, whose
  // frame leaves the device at the clock plus the output latency; the
  // interface works that out (`stats::Timing`).
  const leaves = ([, frame, rate, contextTime, performanceTime]) => performanceTime + (frame / rate - contextTime) * 1000;
  const block = (context.renderQuantumSize / context.sampleRate) * 1000;
  assert.equal(presses.length, 1);
  assert.equal(presses[0].length, 6);
  assert.equal(presses[0][0], 990);
  assert.ok(Math.abs(leaves(presses[0]) - (1000 + 12 - block)) < 1e-9, `${leaves(presses[0])} ms`);
  assert.equal(presses[0][5], 0.012);
  await run(context, 0.1);
  assert.equal(audio.status.playing, true);
  assert.equal(presses.length, 1);
  // A browser that hides its output latency, or has no output clock, says so.
  context.outputLatency = undefined;
  context.getOutputTimestamp = undefined;
  audio.edit(records.stop());
  audio.measure(context.clock - 10);
  await settle();
  context.render(1);
  await settle();
  assert.equal(presses.length, 2);
  assert.deepEqual(presses[1].slice(3), [NaN, NaN, NaN]);
});

test('a closed host leaves no processor running', async (t) => {
  const { context, audio } = await start(t);
  await play(context, audio);
  audio.close();
  await settle();
  context.render(1);
  assert.equal(context.nodes[0].done, true);
});

test('audio-host.shows-interrupted-audio-resumes-next-gesture: without restarting playback', async (t) => {
  const { context, audio } = await start(t);
  await play(context, audio);
  await run(context, 0.2);
  const events = [];
  audio.oninterrupted = (on) => events.push(on);
  await audio.suspend();
  await audio.resume();
  assert.deepEqual(events, [], 'a suspend of our own is no interruption');
  const ticks = audio.status.ticks;
  context.setState('interrupted');
  assert.deepEqual(events, [true]);
  await assert.rejects(audio.resume(), { name: 'InvalidStateError' });
  context.setState('suspended');
  assert.deepEqual(events, [true], 'still interrupted until it runs again');
  await audio.resume();
  assert.deepEqual(events, [true, false]);
  await run(context, 0.1);
  assert.equal(audio.status.playing, true);
  assert.ok(audio.status.ticks > ticks, 'playback went on from where it was');
  assert.equal(context.nodes.length, 1);
});

test('pattern.G3: device underruns count as xruns, and three close together call for a break', async (t) => {
  t.mock.timers.enable({ apis: ['setInterval'] });
  const { context, audio } = await start(t);
  await play(context, audio);
  await run(context, 0.1);
  assert.equal(audio.status.step, 0);
  context.playbackStats.underrunEvents = 1;
  t.mock.timers.tick(STALL_MS / 2);
  await run(context, 0.1);
  assert.equal(audio.status.resting, false, 'one click never stops a performance');
  assert.equal(audio.status.playing, true);
  context.playbackStats.underrunEvents = 3;
  t.mock.timers.tick(STALL_MS / 2);
  await run(context, 0.2);
  assert.equal(audio.status.xruns, 3);
  assert.equal(audio.status.droppedFrames, 0, 'how long is unknown');
  // A dropout reads as a full load, which decays from there (τ 5 s).
  assert.ok(audio.status.load > 0.9, `load ${audio.status.load}`);
  assert.equal(audio.status.step, 0, 'the sound is never lowered by itself');
  assert.equal(audio.status.resting, true);
  assert.equal(audio.status.playing, false, 'stopped, not left to stutter');
  const { ticks } = audio.status;
  audio.setMode(2);
  audio.edit(records.play());
  await run(context, 0.2);
  assert.equal(audio.status.resting, false);
  assert.equal(audio.status.step, 2, 'light, as the player picked');
  assert.ok(audio.status.ticks > ticks, 'and it goes on from there');
});

test('pattern.B10: a rebuilt engine keeps the mode the player picked', async (t) => {
  const { context, audio } = await start(t);
  audio.setMode(2);
  await run(context, 0.1);
  assert.equal(audio.status.eased, true);
  await until(context, audio.rebuild('test'));
  await run(context, 0.1);
  assert.equal(audio.status.eased, true);
});
