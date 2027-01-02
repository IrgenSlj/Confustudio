// A stand-in for the Web Audio objects host.js and worklet.js use. The
// worklet runs in its own realm with only what an AudioWorkletGlobalScope
// has (no TextEncoder or TextDecoder), on the real engine. Its clock is
// `context.clock`, which stands still unless a test moves it, so the load
// the engine measures, and the step it takes, are the test's to choose.
// Rendering is driven by the test, one render quantum per call.

import { readFileSync } from 'node:fs';
import vm from 'node:vm';

// The page's one interval is the host's watch on the audio. By the wall clock
// a machine too busy to render would look like a device gone, so time passes
// for it only where a test says so (`t.mock.timers`).
globalThis.setInterval = () => undefined;

const PRELUDE = `
class AudioWorkletProcessor {
  constructor() { this.port = globalThis.__port; }
}
const processors = new Map();
function registerProcessor(name, processor) { processors.set(name, processor); }
globalThis.__processors = processors;
`;

/** One side of a message channel; delivery is a later task, as in a browser. */
class Port {
  constructor() {
    this.other = undefined;
    this.onmessage = null;
    this.closed = false;
    this.held = false;
    this.sent = [];
  }

  postMessage(message, transfer = []) {
    if (this.closed) return;
    this.sent.push(message);
    const data = structuredClone(message, { transfer });
    setImmediate(() => {
      if (!this.other.closed && !this.held) this.other.onmessage?.({ data });
    });
  }

  close() {
    this.closed = this.other.closed = true;
  }
}

function channel() {
  const a = new Port();
  const b = new Port();
  a.other = b;
  b.other = a;
  return [a, b];
}

/** The page's media devices: output devices a test plugs in and pulls
 * out. The system's device, sink ID '', is there unless pulled too.
 * Before the permission that names them, the list hides their IDs. */
export class FakeDevices extends EventTarget {
  constructor(ids = [], { named = true } = {}) {
    super();
    this.ids = new Set(['', ...ids]);
    /** How many channels a device plays, where it is not two. */
    this.channels = new Map();
    this.named = named;
    this.contexts = [];
  }

  has(id) {
    return this.ids.has(id);
  }

  async enumerateDevices() {
    const ids = [...this.ids].map((id) => (this.named ? id || 'default' : ''));
    return ids.map((deviceId) => ({ kind: 'audiooutput', deviceId, label: deviceId, groupId: '' }));
  }

  plug(id) {
    this.ids.add(id);
    this.dispatchEvent(new Event('devicechange'));
  }

  /** Pulls a device out: a context running on it fails, as a browser's
   * does (Web Audio 1.1), before the device list changes. */
  pull(id) {
    this.ids.delete(id);
    for (const context of this.contexts) if (context.sinkId === id && context.state === 'running') context.fail();
    this.dispatchEvent(new Event('devicechange'));
  }
}

/** Where a context's sound leaves: two channels, until the page asks for
 * as many as the device has. */
class FakeDestination {
  constructor(context) {
    this.context = context;
    /** `[node, output]` of each connection. */
    this.cables = [];
    this.channels = 2;
  }

  get connected() {
    return this.cables.map(([node]) => node);
  }

  get maxChannelCount() {
    return this.context.devices.channels.get(this.context.sinkId) ?? 2;
  }

  get channelCount() {
    return this.channels;
  }

  set channelCount(count) {
    if (count < 1 || count > this.maxChannelCount) throw new DOMException(`${count} channels`, 'IndexSizeError');
    this.channels = count;
  }

  /** Adds `block`, a node's output, to `out` at `at`, mixed up or down to its
   * channels as the standard's "speakers" do (Web Audio 1.1, 4.5). */
  play(block, out, at) {
    const [from, to] = [block.length, out.length];
    const add = (c, side, gain = 1) => side.forEach((x, f) => (out[c][at + f] += gain * x));
    if (from === 4 && to === 2) {
      block.forEach((side, c) => add(c % 2, side, 0.5));
    } else if (from === 1) {
      for (const c of [0, 1]) add(c, block[0]);
    } else if (from <= to) {
      block.forEach((side, c) => add(c, side));
    } else {
      throw new Error(`no test mixes ${from} channels to ${to}`);
    }
  }
}

export class FakeAudioContext extends EventTarget {
  constructor({ sampleRate = 48000, renderQuantumSize = 128, cloneModules = true, devices = new FakeDevices(), chooses = true } = {}) {
    super();
    this.devices = devices;
    devices.contexts.push(this);
    this.sinkId = '';
    // A browser that lets no page choose the output.
    if (!chooses) this.setSinkId = undefined;
    this.sampleRate = sampleRate;
    this.renderQuantumSize = renderQuantumSize;
    this.cloneModules = cloneModules;
    this.state = 'running';
    this.destination = new FakeDestination(this);
    this.playbackStats = { underrunEvents: 0 };
    this.nodes = [];
    this.scope = undefined;
    this.frame = 0;
    /** The worklet's high-resolution clock, in milliseconds. */
    this.clock = 0;
    this.outputLatency = 0;
    /** The last render quantum, channel by channel. */
    this.lastBlock = [new Float32Array(renderQuantumSize), new Float32Array(renderQuantumSize)];
    this.audioWorklet = {
      addModule: async (url) => {
        // A context has one scope; its modules share what is global in it.
        if (!this.scope) {
          const performance = { now: () => this.clock };
          this.scope = vm.createContext({ sampleRate, currentFrame: 0, currentTime: 0, performance });
          vm.runInContext(PRELUDE, this.scope);
        }
        vm.runInContext(`{${readFileSync(url, 'utf8')}}`, this.scope, { filename: String(url) });
      },
    };
  }

  /** When the frame at `currentTime` leaves the device: `clock` plus
   * `outputLatency`, none where the browser hides it. */
  getOutputTimestamp() {
    return { contextTime: this.currentTime, performanceTime: this.clock + (this.outputLatency ?? 0) * 1000 };
  }

  /** Seconds rendered: the clock stands still between renders. */
  get currentTime() {
    return this.frame / this.sampleRate;
  }

  setState(state) {
    if (state === this.state) return;
    this.state = state;
    this.dispatchEvent(new Event('statechange'));
  }

  async resume() {
    if (this.state === 'interrupted') throw new DOMException('the device holds the audio', 'InvalidStateError');
    if (!this.devices.has(this.sinkId)) throw new DOMException('no output device', 'InvalidAccessError');
    this.setState('running');
  }

  async setSinkId(id) {
    if (!this.devices.has(id)) throw new DOMException(`no output device ${id}`, 'NotFoundError');
    if (id === this.sinkId) return;
    this.sinkId = id;
    this.dispatchEvent(new Event('sinkchange'));
  }

  /** The device failed: the context lets it go and suspends, firing
   * `error` and then `statechange` (Web Audio 1.1). */
  fail() {
    this.dispatchEvent(new Event('error'));
    this.setState('suspended');
  }

  createMediaStreamSource(stream) {
    return new FakeSource(stream);
  }

  async suspend() {
    this.setState('suspended');
  }

  /** Renders `quanta` render quanta and returns the output, channel by
   * channel. Every processor runs until it returns false, connected or
   * not; the output is the sum of the connected nodes'. A processor
   * that throws is dead, and its node gets `processorerror`. */
  render(quanta = 1) {
    const q = this.renderQuantumSize;
    const out = Array.from({ length: this.destination.channelCount }, () => new Float32Array(q * quanta));
    for (let i = 0; i < quanta; i++) {
      this.scope.currentFrame = this.frame;
      this.scope.currentTime = this.frame / this.sampleRate;
      for (const node of this.nodes) {
        if (node.dead || node.done) continue;
        const blocks = node.channels.map((count) => Array.from({ length: count }, () => new Float32Array(q)));
        try {
          node.done = !node.processor.process(node.inputs ?? node.heard(this.frame, q), blocks, {});
        } catch (error) {
          node.dead = true;
          node.error = error;
          setImmediate(() => node.onprocessorerror?.(new Event('processorerror')));
          continue;
        }
        for (const [from, output] of this.destination.cables) if (from === node) this.destination.play(blocks[output], out, i * q);
      }
      this.lastBlock = out.map((side) => side.slice(i * q, (i + 1) * q));
      this.frame += q;
    }
    return out;
  }
}

export class FakeAudioWorkletNode {
  constructor(context, name, options) {
    if (options.processorOptions?.module && !context.cloneModules) {
      throw new DOMException('a WebAssembly.Module could not be cloned', 'DataCloneError');
    }
    const [page, worklet] = channel();
    this.context = context;
    this.port = page;
    this.dead = false;
    /** Its processor returned false: it never runs again. */
    this.done = false;
    this.onprocessorerror = null;
    /** The channels of each of its outputs. */
    this.channels = Array.from({ length: options.numberOfOutputs ?? 1 }, (_, n) => options.outputChannelCount?.[n] ?? 2);
    this.sources = Array.from({ length: options.numberOfInputs ?? 1 }, () => undefined);
    context.nodes.push(this);
    const Processor = context.scope.__processors.get(name);
    context.scope.__port = worklet;
    try {
      this.processor = new Processor({ ...options, processorOptions: options.processorOptions });
    } catch (error) {
      this.dead = true;
      setImmediate(() => this.onprocessorerror?.(new Event('processorerror')));
    }
  }

  connect(destination, output = 0) {
    destination.cables.push([this, output]);
  }

  /** What comes in on each input: no channel where nothing is connected. */
  heard(frame, frames) {
    return this.sources.map((source) => source?.block(frame, frames) ?? []);
  }

  disconnect() {
    const { destination } = this.context;
    destination.cables = destination.cables.filter(([node]) => node !== this);
  }
}

/** A stream from an input device: `sound(frame, side)` on each of `channels`. */
export class FakeStream {
  constructor(sound, { channels = 2, latency = 0 } = {}) {
    Object.assign(this, { sound, channels });
    this.track = { stopped: false, getSettings: () => ({ latency }), stop: () => (this.track.stopped = true) };
  }

  getTracks() {
    return [this.track];
  }
}

/** A stream's way into the graph. */
class FakeSource {
  constructor(stream) {
    this.stream = stream;
    this.nodes = new Set();
  }

  connect(node) {
    if (!node.sources.length) throw new DOMException('no such input', 'IndexSizeError');
    node.sources[0] = this;
    this.nodes.add(node);
    return node;
  }

  disconnect() {
    for (const node of this.nodes) node.sources[0] = undefined;
    this.nodes.clear();
  }

  block(frame, frames) {
    const { sound, channels, track } = this.stream;
    return Array.from({ length: channels }, (_, side) => Float32Array.from({ length: frames }, (_, i) => (track.stopped ? 0 : sound(frame + i, side))));
  }
}

/** Lets every message in flight arrive. */
export async function settle(rounds = 4) {
  for (let i = 0; i < rounds; i++) await new Promise((resolve) => setImmediate(resolve));
}

/** The float samples of a 32-bit float WAV, channel by channel. */
export function readWav(bytes) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (at) => String.fromCharCode(...bytes.subarray(at, at + 4));
  if (tag(0) !== 'RIFF' || tag(8) !== 'WAVE') throw new Error('not a WAV file');
  let channels = 0;
  for (let at = 12; at + 8 <= bytes.length; ) {
    const id = tag(at);
    const len = v.getUint32(at + 4, true);
    const body = at + 8;
    if (id === 'fmt ') {
      const format = v.getUint16(body, true);
      channels = v.getUint16(body + 2, true);
      const bits = v.getUint16(body + 14, true);
      const extensible = format === 0xfffe ? v.getUint16(body + 24, true) : format;
      if (extensible !== 3 || bits !== 32) throw new Error('not 32-bit float');
    } else if (id === 'data') {
      const frames = len / 4 / channels;
      const out = Array.from({ length: channels }, () => new Float32Array(frames));
      for (let i = 0; i < frames; i++) {
        for (let c = 0; c < channels; c++) out[c][i] = v.getFloat32(body + (i * channels + c) * 4, true);
      }
      return out;
    }
    at = body + len + (len & 1);
  }
  throw new Error('no data chunk');
}

/** A steady sound of `frames` at `value` under the digest `byte` repeated, as
 * the importer makes it, and the patch of a deck that plays it. */
export function steady(byte, value, frames = 96_000) {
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
