// MIDI in on the real engine (`cargo xtask web test`): devices a test plugs
// in and pulls out, over the stand-in for Web Audio. Tests that check a
// ledger row are named by its id.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { Audio } from '../host.js';
import { Midi, PORTS, WHY } from '../midi.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle } from './fake-audio.js';

const site = process.env.CONFU_SITE;
assert.ok(site, 'run through `cargo xtask web test`');
const wasm = new Uint8Array(readFileSync(join(site, 'confu_web.wasm'))).buffer;
const module = new WebAssembly.Module(wasm);
const patch = readFileSync(join(site, 'patch.json'), 'utf8');
const worklet = join(site, 'worklet.js');
globalThis.AudioWorkletNode = FakeAudioWorkletNode;

/** The song's first synth track: it holds a note as long as a key is
 * down. */
const synth = (() => {
  const song = JSON.parse(patch);
  const slot = song.modules.find((m) => m.type === 'confu.synth').slot;
  return song.midi.find((r) => r.slot === slot).track;
})();

/** A `Select` record (crates/confu-engine/src/protocol.rs), which the
 * interface sends. */
function select(track) {
  const b = new Uint8Array(12);
  const v = new DataView(b.buffer);
  v.setUint16(0, 14, true);
  v.setUint16(2, 8, true);
  v.setUint16(4, 1, true);
  v.setUint32(8, track, true);
  return b.buffer;
}

/** A MIDI input as the browser gives it. */
class Input {
  constructor(name, id = name) {
    this.name = name;
    this.id = id;
    this.state = 'connected';
    this.onmidimessage = null;
  }

  /** Sends a message made now; it reaches the engine before the next
   * render. */
  play(...bytes) {
    return this.played(0, ...bytes);
  }

  /** Sends a message made `ago` milliseconds before, on the clock of its
   * access. */
  played(ago, ...bytes) {
    this.onmidimessage?.({ data: Uint8Array.from(bytes), timeStamp: this.now() - ago });
    return settle();
  }
}

/** The page's MIDI access: inputs a test plugs in and pulls out. A
 * device pulled out stays listed, disconnected, and is the same object
 * when it returns. */
class Access {
  /** `now()`: the event clock, in milliseconds. */
  constructor(now = () => 0) {
    this.now = now;
    this.inputs = new Map();
    this.onstatechange = null;
  }

  plug(input) {
    input.now = this.now;
    input.state = 'connected';
    this.inputs.set(input.id, input);
    this.onstatechange?.({ port: input });
  }

  pull(input) {
    input.state = 'disconnected';
    this.onstatechange?.({ port: input });
  }
}

/** Kept setups, as the page's storage keeps them. */
function storage() {
  let text;
  return { get: () => text, set: (t) => (text = t) };
}

async function start(t) {
  const context = new FakeAudioContext();
  await context.audioWorklet.addModule(worklet);
  const audio = new Audio(context, wasm, module, () => patch, context.devices);
  await audio.boot();
  t.after(() => audio.close());
  const loaded = audio.load(patch);
  while (!(await Promise.race([loaded.then(() => true), settle().then(() => false)]))) context.render(1);
  audio.edit(select(synth));
  await run(context, 0.1);
  return { context, audio };
}

/** Renders `seconds`, letting the messages between the threads through
 * every status report. */
async function run(context, seconds) {
  const step = Math.ceil(context.sampleRate / 30 / context.renderQuantumSize);
  const quanta = Math.round((seconds * context.sampleRate) / context.renderQuantumSize);
  for (let done = 0; done < quanta; done += step) {
    context.render(Math.min(step, quanta - done));
    await settle();
  }
}

/** The page's MIDI over `audio`, with every record it sends. */
function midi(audio, access, store = storage()) {
  const sent = [];
  const m = new Midi(access, {
    send: (bytes) => (sent.push(new Uint8Array(bytes).slice()), audio.edit(bytes)),
    frameAt: (timeStamp) => audio.frameAt(timeStamp),
    store,
  });
  return { m, sent };
}

/** Below it, the song's tails; a key plays well above it. */
const QUIET = 0.01;

/** How loud `audio` played in its last report. */
const level = (audio) => Math.max(...audio.status.peak.map(Math.abs));

/** Whether a key on `input` sounds: a press, then its release. */
async function sounds(context, audio, input) {
  await run(context, 0.5);
  await input.play(0x90, 60, 100);
  await run(context, 0.2);
  const peak = level(audio);
  await input.play(0x80, 60, 0);
  return peak > QUIET;
}

{
  const id = 'audio-host.device-setup';
  test(`${id}: a keyboard plays the selected track the moment it is plugged in, on time`, async (t) => {
    const { context, audio } = await start(t);
    context.clock = 1000;
    const access = new Access(() => context.clock);
    const { sent } = midi(audio, access);
    const keys = new Input('Keys');
    access.plug(keys);
    await settle();
    assert.equal(sent.length, 1, 'its port hears its setup');

    // A message plays a block after it was made; one the page held up
    // longer than that plays as soon as it can.
    const frame = () => Number(new DataView(sent.at(-1).buffer).getBigUint64(8, true));
    await keys.play(0xb0, 3, 0);
    const fresh = frame();
    await keys.played(1, 0xb0, 3, 0);
    assert.equal(fresh - frame(), context.sampleRate / 1000, 'a millisecond earlier');
    await keys.played(50, 0xb0, 3, 0);
    assert.equal(fresh - frame(), context.renderQuantumSize, 'the first frame not rendered');
    assert.ok(await sounds(context, audio, keys), 'it plays');
    assert.equal(audio.status.lateEvents, 0, 'every key on its frame');

    // Clock and other system messages are not sent on: clock is off.
    const before = sent.length;
    await keys.play(0xf8);
    await keys.play(0xfa);
    assert.equal(sent.length, before);
  });

  test(`${id}: a device's setup is kept, and comes back with it and after a reload`, async (t) => {
    const { context, audio } = await start(t);
    const access = new Access();
    const store = storage();
    const { m } = midi(audio, access, store);
    const keys = new Input('Keys');
    access.plug(keys);
    const [{ key, port }] = m.list();
    assert.deepEqual(m.setup(key), { notes: true, auto: null }, 'a new device plays every channel');
    m.set(key, { notes: false, auto: null });
    assert.equal(await sounds(context, audio, keys), false, 'set to play no notes');

    access.pull(keys);
    assert.deepEqual(m.list(), []);
    access.plug(keys);
    assert.deepEqual(m.list(), [{ key, name: 'Keys', port }]);
    assert.equal(await sounds(context, audio, keys), false, 'its setup came back with it');

    // A reload: the page starts again from the kept setups.
    access.onstatechange = null;
    const again = midi(audio, access, store).m;
    assert.deepEqual(again.setup(key), { notes: false, auto: null });
    again.set(key, { notes: true, auto: 0 });
    assert.equal(await sounds(context, audio, keys), true, 'channel 1 is its auto channel');
    await run(context, 0.5);
    await keys.play(0x91, 60, 100);
    await run(context, 0.2);
    assert.ok(level(audio) < QUIET, 'channel 2 is not');
    // A settings file brings every setup at once.
    again.restore({ [key]: { notes: false, auto: null } });
    assert.equal(await sounds(context, audio, keys), false, 'the loaded setup plays no notes');
    assert.deepEqual(JSON.parse(store.get()), { [key]: { notes: false, auto: null } });
  });
}

{
  const id = 'audio-host.device-loss-and-permission';
  test(`${id}: a device that goes ends the notes it holds`, async (t) => {
    const { context, audio } = await start(t);
    const access = new Access();
    midi(audio, access);
    const keys = new Input('Keys');
    access.plug(keys);
    await keys.play(0x90, 60, 100);
    await run(context, 0.3);
    assert.ok(level(audio) > QUIET, 'the held key sounds');
    access.pull(keys);
    await run(context, 1);
    assert.ok(level(audio) < QUIET, 'no note hangs');
  });

  test(`${id}: two devices with one label stay apart, each with its own port and setup`, async (t) => {
    const { context, audio } = await start(t);
    const access = new Access();
    const { m } = midi(audio, access);
    const [left, right] = [new Input('Keys', 'a'), new Input('Keys', 'b')];
    access.plug(left);
    access.plug(right);
    const list = m.list();
    assert.deepEqual(list.map((d) => d.port), [0, 1]);
    assert.notEqual(list[0].key, list[1].key);
    m.set(list[1].key, { notes: false, auto: null });
    assert.equal(await sounds(context, audio, left), true);
    assert.equal(await sounds(context, audio, right), false);

    // The first one goes: the second keeps its name, port and setup.
    access.pull(left);
    assert.deepEqual(m.list(), [list[1]]);
    assert.equal(await sounds(context, audio, right), false);
  });

  test(`${id}: past the engine's ports a device waits for one to free`, async (t) => {
    const { audio } = await start(t);
    const access = new Access();
    const { m } = midi(audio, access);
    const inputs = Array.from({ length: PORTS + 1 }, (_, i) => new Input(`Pad ${i}`));
    for (const input of inputs) access.plug(input);
    assert.equal(m.list().length, PORTS);
    access.pull(inputs[3]);
    assert.ok(m.list().some((d) => d.name === `Pad ${PORTS}` && d.port === 3), 'the freed port');
  });

  test(`${id}: missing or refused MIDI says why and what plays instead`, async () => {
    assert.deepEqual(await Midi.open({}, {}), { why: WHY.missing });
    const refuse = (name) => ({ requestMIDIAccess: async () => { throw new DOMException('no', name); } });
    assert.deepEqual(await Midi.open(refuse('SecurityError'), {}), { why: WHY.denied });
    assert.deepEqual(await Midi.open(refuse('NotSupportedError'), {}), { why: WHY.missing });
    for (const why of Object.values(WHY)) assert.match(why, /pads and keys play/);
    const granted = await Midi.open({ requestMIDIAccess: async () => new Access() }, { send() {}, frameAt: () => 0 });
    assert.ok(granted.midi instanceof Midi);
  });
}
