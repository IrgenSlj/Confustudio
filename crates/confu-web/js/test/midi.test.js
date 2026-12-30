// MIDI in on the real engine (`cargo xtask web test`): devices a test plugs
// in and pulls out, over the stand-in for Web Audio. What each device does
// is the interface's (crates/confu-app/tests/app/midi.rs). Tests that check a
// ledger row are named by its id.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Audio, records } from '../host.js';
import { Midi, PORTS, WHY } from '../midi.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle } from './fake-audio.js';
import { open } from './interface.js';
import { input, served, worklet } from './site.js';

const wasm = new Uint8Array(served('confu_web.wasm')).buffer;
const module = new WebAssembly.Module(wasm);
const patch = input('patch.json').toString('utf8');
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
    this.outputs = new Map();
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
function midi(audio, access, knob) {
  const sent = [];
  const told = [];
  const m = new Midi(access, {
    send: (bytes) => (sent.push(new Uint8Array(bytes).slice()), audio.edit(bytes)),
    frameAt: (timeStamp) => audio.frameAt(timeStamp),
    beatAt: (port, timeStamp) => (audio.status?.follows === port ? audio.heardAt(timeStamp) : undefined),
    knob,
    onports: (ports) => told.push(ports),
  });
  return { m, sent, told };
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
    const { sent, told } = midi(audio, access);
    const keys = new Input('Keys');
    access.plug(keys);
    assert.deepEqual(told, [[], [{ input: true, port: 0, name: 'Keys' }]]);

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

  test(`${id}: the page lists its ports both ways, and a device keeps its number`, async (t) => {
    const { audio } = await start(t);
    const access = new Access();
    const { m, told } = midi(audio, access);
    const synth = Object.assign(new Input('Synth'), { now: access.now });
    access.outputs.set('Synth', synth);
    const [keys, pads] = [new Input('Keys'), new Input('', 'pads-id')];
    access.plug(keys);
    access.plug(pads);
    const [k, p] = [{ input: true, port: 0, name: 'Keys' }, { input: true, port: 1, name: 'pads-id' }];
    const out = { input: false, port: 0, name: 'Synth' };
    assert.deepEqual(m.list(), [k, p, out]);
    access.pull(keys);
    assert.deepEqual(m.list(), [p, out]);
    access.plug(keys);
    assert.deepEqual(told.at(-1), [p, k, out]);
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

  test(`${id}: two devices with one label stay apart, each with its own port`, async (t) => {
    const { context, audio } = await start(t);
    const access = new Access();
    const { m } = midi(audio, access);
    const [left, right] = [new Input('Keys', 'a'), new Input('Keys', 'b')];
    access.plug(left);
    access.plug(right);
    assert.deepEqual(m.list().map((d) => d.port), [0, 1]);
    // The first is set to play no notes, as the interface would.
    audio.edit(records.midiInput(0, false, null));
    assert.equal(await sounds(context, audio, left), false);
    assert.equal(await sounds(context, audio, right), true);

    // It goes: the second keeps its port.
    access.pull(left);
    assert.deepEqual(m.list(), [{ input: true, port: 1, name: 'Keys' }]);
    assert.equal(await sounds(context, audio, right), true);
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

/** A `MidiClock` record, which the interface sends. */
const clock = (port, on) => Uint8Array.of(29, 0, 4, 0, port, on ? 1 : 0, 0, 0).buffer;

{
  const id = 'midi.clock-out';
  test(`${id}: a device hears the song's clock, each pulse at the time its frame is heard`, async (t) => {
    const { context, audio } = await start(t);
    const access = new Access();
    const [synth, drums] = [[], []].map((got, i) => ({
      id: `out ${i}`, name: 'Out', state: 'connected', got, send: (bytes, time) => got.push([time, ...bytes]),
    }));
    for (const output of [synth, drums]) access.outputs.set(output.id, output);
    const { m } = midi(audio, access);
    audio.onmidi = (messages, timeOf) => m.play(messages, timeOf);
    // The device is 20 ms behind what is rendered.
    const { sampleRate } = context;
    context.getOutputTimestamp = () => ({ contextTime: context.currentTime - 0.02, performanceTime: 5000 + context.currentTime * 1000 });
    const timeOf = (frame) => 5000 + (frame / sampleRate + 0.02) * 1000;

    audio.edit(clock(1, true));
    await run(context, 0.1);
    assert.deepEqual(drums.got, [], 'silent until the song plays');
    const before = context.currentTime * sampleRate;
    audio.edit(records.join(records.seek(0), records.play()));
    await settle();
    await run(context, 1);
    assert.deepEqual(synth.got, [], 'only the one it is on for');
    const [first, ...pulses] = drums.got;
    assert.deepEqual(first.slice(1), [0xfa], 'one byte, as each such message has');
    assert.ok(pulses.length > 40);
    assert.ok(pulses.every(([, ...bytes]) => bytes.length === 1 && bytes[0] === 0xf8));
    assert.equal(pulses[0][0], first[0]);
    const late = first[0] - timeOf(before);
    const { x, web } = audio.node.processor;
    const program = (x.confu_latency(web) / sampleRate) * 1000;
    assert.ok(program > 1, 'the song is late');
    assert.ok(late >= program && late < program + 6, `${late} ms after the press, ${program} of them the program's`);
    const beat = pulses[24][0] - pulses[0][0];
    const spread = pulses.slice(24).map(([time], i) => Math.abs(time - pulses[i][0] - beat));
    assert.ok(Math.max(...spread) <= 1000 / sampleRate + 1e-6, 'a steady beat, to the frame');

    // Pulled out, it is dropped without a word; the rest goes on.
    drums.state = 'disconnected';
    access.onstatechange();
    const heard = drums.got.length;
    await run(context, 0.2);
    assert.equal(drums.got.length, heard);
  });

  test(`${id}: from the middle a device is told where, and a stop stops it`, async (t) => {
    const { context, audio } = await start(t);
    const access = new Access();
    const got = [];
    access.outputs.set('Out', { id: 'Out', name: 'Out', state: 'connected', send: (bytes) => got.push([...bytes]) });
    const { m } = midi(audio, access);
    audio.onmidi = (messages, timeOf) => m.play(messages, timeOf);
    audio.edit(records.join(clock(0, true), records.seek(960), records.play()));
    await run(context, 0.2);
    audio.edit(records.stop());
    await run(context, 0.1);
    assert.deepEqual(got.slice(0, 3), [[0xf2, 4, 0], [0xfb], [0xf8]]);
    assert.deepEqual(got.at(-1), [0xfc]);
  });
}

/** A `MidiFollow` record: the song follows input `port`. */
const follow = (port) => Uint8Array.of(30, 0, 4, 0, port + 1, 0, 0, 0).buffer;

{
  const id = 'midi.clock-in';
  test(`${id}: the song starts with a device, keeps its beat as heard, and stops with it`, async (t) => {
    const { context, audio } = await start(t);
    // Events and the device share a clock; what is rendered is heard 20 ms on.
    const now = () => 5000 + context.currentTime * 1000;
    context.getOutputTimestamp = () => ({ contextTime: context.currentTime - 0.02, performanceTime: now() });
    const access = new Access(now);
    const { sent } = midi(audio, access);
    const drums = new Input('Drums');
    access.plug(drums);
    await run(context, 0.1);
    const quiet = sent.length;
    await drums.play(0xf8);
    assert.equal(sent.length, quiet, 'nobody follows it yet');
    audio.edit(follow(0));
    await run(context, 0.1);
    assert.equal(audio.status.follows, 0);

    // 96 beats a minute, each pulse told a little after it was made.
    const from = now();
    const each = 60000 / 96 / 24;
    await drums.play(0xfa);
    for (let pulse = 0; pulse < 16 * 24; pulse++) {
      const due = from + pulse * each;
      while (now() < due) await run(context, 0.003);
      await drums.played(now() - due, 0xf8);
    }
    assert.ok(audio.status.playing, 'its start is the song\'s');
    // Where the song is as heard, by the last report, against the device's.
    await run(context, 0.05);
    const { frames, ticks } = audio.status;
    const heard = 5000 + ((frames + audio.offset) / context.sampleRate + 0.02) * 1000;
    const gear = ((heard - from) / each) * 40;
    const off = ((ticks - gear) / 40) * each;
    assert.ok(Math.abs(off) < 2, `${off} ms off the device's beat`);
    await drums.play(0xfc);
    await run(context, 0.1);
    assert.equal(audio.status.playing, false, 'its stop too');
  });
}

{
  const id = 'midi.cc-learn';
  test(`${id}: a knob the song has turns its control, and no instrument gets it`, async (t) => {
    const { context, audio } = await start(t);
    const access = new Access(() => context.currentTime * 1000);
    const song = JSON.parse(input('song.json').toString('utf8'));
    song.minReader = song.version;
    song.knobs = [{ channel: 3, controller: 1, param: 'tempo' }];
    const ui = open(undefined, JSON.stringify(song));
    const records = [];
    ui.onrecords = (bytes) => records.push(...new Uint8Array(bytes));
    ui.frame(0);
    const { sent } = midi(audio, access, (...moved) => ui.knob(...moved));
    const keys = new Input('Keys');
    access.plug(keys);
    await run(context, 0.1);
    const quiet = sent.length;
    records.length = 0;
    for (const value of [0, 40, 127]) await keys.play(0xb2, 1, value);
    ui.frame(100);
    assert.equal(sent.length, quiet, 'the engine is not told');
    assert.ok(records.length > 0, 'but for what the knob turned');
    // The song's name stands before the song.
    const file = ui.module.file();
    const from = 8 + new DataView(file.buffer).getUint32(4, true);
    assert.equal(JSON.parse(new TextDecoder().decode(file.subarray(from))).songs[0].tempo, 240);
    // On another channel it is another knob, and the wheel it always was.
    await keys.play(0xb0, 1, 127);
    assert.equal(sent.length, quiet + 1);
  });
}
