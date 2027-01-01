// The page side of the browser host: makes the audio worklet that runs the
// engine, checks its hello (F5), sends loads and edits in order, reports
// its status, and rebuilds it when it fails (D8).

import { Output } from './output.js';
import { WORDS, fill } from './words.js';

/** Records this host sends: `protocol::VERSION` of the engine it ships with. */
export const PROTOCOL = 31;
/** Bytes as lowercase hexadecimal. */
export const hex = (bytes) => Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
/** The digest that leads what the importer decodes. */
export const KEY_BYTES = 32;
export const keyOf = (bytes) => hex(bytes.subarray(0, KEY_BYTES));
/** What `bytes`, a key and canonical PCM, take of the engine's room: one whose
 * header says that it comes in pages takes that of 32 in each channel. */
const roomOf = (bytes) => (inPages(bytes) ? bytes[KEY_BYTES + 8] * 4_227_072 : bytes.length);
const inPages = (bytes) => bytes[KEY_BYTES + 3] === 80;

/** Frames a buffer of a take holds. */
export const CAPTURE_FRAMES = 4096;
/** What this device takes of recorded sound: seconds of one, and bytes of a
 * song's at once. A phone's browser closes a page that wants much more. */
export const ROOM = globalThis.matchMedia?.('(pointer: coarse)').matches
  ? { seconds: 60, bytes: 64 * 1024 * 1024 }
  : { seconds: 240, bytes: 256 * 1024 * 1024 };
/** The longest a status waits for its sound, in milliseconds: a slow
 * wireless speaker's delay. */
const HEARD_MS = 500;
/** Edits in flight before the host stops sending and asks for a resync. */
export const WINDOW = 64;
/** Loads in flight before the host stops sending and asks for a resync. */
export const LOADS = 4;
/** Status reports may stop this long before the processor counts as stalled. */
export const STALL_MS = 1000;

const HELLO_LEN = 28;
/** The status's length in this version: the page reads its counters and
 * timing, the interface the playheads and the levels. */
const STATUS_LEN = 2592;

/** The hello's fields (crates/confu-engine/src/hello.rs). */
export function decodeHello(buffer) {
  const v = new DataView(buffer);
  const len = buffer.byteLength >= HELLO_LEN ? v.getUint16(0, true) : 0;
  if (len < HELLO_LEN || len > buffer.byteLength) return undefined;
  return {
    protocol: v.getUint16(2, true),
    engine: [v.getUint16(4, true), v.getUint16(6, true), v.getUint16(8, true)],
    flags: v.getUint16(10, true),
    sampleRate: v.getFloat32(12, true),
    maxBlock: v.getUint32(16, true),
    memoryPages: v.getUint32(20, true),
    outputs: v.getUint16(24, true),
    inputs: v.getUint16(26, true),
  };
}

/** The status's fields (crates/confu-web/src/status.rs). */
export function decodeStatus(buffer) {
  const v = new DataView(buffer);
  const len = buffer.byteLength >= STATUS_LEN ? v.getUint16(0, true) : 0;
  if (len < STATUS_LEN || len > buffer.byteLength) return undefined;
  const u64 = (at) => Number(v.getBigUint64(at, true));
  const flags = v.getUint16(2, true);
  return {
    playing: (flags & 1) !== 0,
    countingIn: (flags & 2) !== 0,
    step: (flags >> 2) & 3,
    eased: (flags & 16) !== 0,
    resting: (flags & 32) !== 0,
    trips: v.getUint32(4, true),
    frames: u64(8),
    ticks: v.getFloat64(16, true),
    lateEvents: u64(24),
    droppedEvents: u64(32),
    droppedMidi: u64(40),
    lostMidi: u64(48),
    peak: [v.getFloat32(56, true), v.getFloat32(60, true)],
    load: v.getFloat32(64, true),
    worst: v.getFloat32(68, true),
    xruns: u64(72),
    droppedFrames: u64(80),
    timerErrors: u64(88),
    callbackLoad: v.getFloat32(484, true),
    callbackWorst: v.getFloat32(488, true),
    callbackOver: u64(492),
    steady: v.getFloat32(500, true),
    follows: v.getUint8(2586) - 1,
  };
}

/** The transport records a rebuilt engine needs
 * (crates/confu-engine/src/protocol.rs); the page's Rust encodes the rest. */
export const records = {
  play: () => header(3, 0).buffer,
  stop: () => header(4, 0).buffer,
  seek(tick) {
    const b = header(5, 8);
    new DataView(b.buffer).setFloat64(4, tick, true);
    return b.buffer;
  },
  /** A MIDI 1.0 channel message, two or three bytes, from input `port`,
   * due at engine `frame`. */
  midi(port, frame, message) {
    const b = header(13, 12);
    b[4] = port;
    b.set(message, 5);
    new DataView(b.buffer).setBigUint64(8, BigInt(frame), true);
    return b.buffer;
  },
  /** Whether input `port` plays notes, and its auto channel: 0–15, or
   * null for every channel. */
  midiInput(port, notes, auto) {
    const b = header(15, 4);
    b.set([port, notes ? 1 : 0, auto === null ? 0 : auto + 1], 4);
    return b.buffer;
  },
  /** Several records as one transaction. */
  join(...parts) {
    const out = new Uint8Array(parts.reduce((n, p) => n + p.byteLength, 0));
    let at = 0;
    for (const p of parts) {
      out.set(new Uint8Array(p), at);
      at += p.byteLength;
    }
    return out.buffer;
  },
};

function header(type, len) {
  const b = new Uint8Array(4 + len);
  const v = new DataView(b.buffer);
  v.setUint16(0, type, true);
  v.setUint16(2, len, true);
  return b;
}

/** Light's sample rate: the engine then costs a fifth less. */
const LIGHT_RATE = 32000;

/** Seconds of sound a browser keeps ready in Light, so that a slow device
 * rides over an interruption: a key answers about 25 ms later for it. */
const LIGHT_BUFFER = 0.03;

/** A context for the engine. In Light it runs at a lower rate and keeps
 * more sound ready, which a browser fixes when a context is made: so a
 * change of mode is a new one (`Audio.move`). `light` says what was asked. */
export function listen(light) {
  const latencyHint = light ? LIGHT_BUFFER : 'interactive';
  let context;
  if (light) {
    try {
      context = new AudioContext({ latencyHint, sampleRate: LIGHT_RATE });
    } catch { /* No such rate here: the buffer and the engine's lighter ways are left. */ }
  }
  context ??= new AudioContext({ latencyHint });
  context.light = light;
  return context;
}

/** Why the host refused an engine. */
export class Mismatch extends Error {}

/** The engine refused a patch; the text is its reason. */
export class Refused extends Error {}

/**
 * The engine in an audio worklet on `context`.
 *
 * `state()` returns the page's whole song as patch JSON, current params
 * included: the host loads it into a processor that replaces a failed one.
 *
 * Events, each a property the page sets:
 * - `onstatus(status, at, bytes)`: about 30 a second; `at` is the context
 *   frame, and `bytes` the status as it came, for this call only.
 * - `onheard(bytes)`: the same status as its sound leaves the device, for
 *   what the page draws: a wireless speaker plays it well after `onstatus`.
 * - `onresync()`: edits or loads outran the engine, or came while a new
 *   processor started, and were dropped. The page sends its state again,
 *   as a live load and records, and releases what it holds.
 * - `onrebuild(reason)`: a new processor took over a failed one, with the
 *   page's state and the transport restored.
 * - `oninterrupted(on)`: the device took the audio away, or gave it back.
 * - `onfailure(error)`: no new processor would start; the audio is off
 *   until the page reloads.
 * - `onwarning(text)`.
 * - `onpress(times)`: a measured edit sounds, with the times that tell how
 *   long after its event (`sounded`).
 *
 * `output` is where the audio plays (B6).
 */
export class Audio {
  /** Fetches the engine and the worklet script and starts the engine on
   * `context`. */
  static async start(context, { wasm, worklet, state, devices = globalThis.navigator?.mediaDevices }) {
    // Asked of the server every time: an engine older than this page is a
    // stale copy, which the hello would refuse (F5).
    const response = await fetch(wasm, { cache: 'no-cache' });
    if (!response.ok) throw new Error(`${wasm}: ${response.status} ${response.statusText}`);
    const bytes = await response.arrayBuffer();
    await context.audioWorklet.addModule(worklet);
    const audio = new Audio(context, bytes, await WebAssembly.compile(bytes), state, devices);
    await audio.boot();
    return audio;
  }

  constructor(context, bytes, module, state, devices) {
    this.bytes = bytes;
    this.module = module;
    this.state = state;
    this.node = undefined;
    this.hello = undefined;
    this.status = undefined;
    this.ticket = 0;
    this.drained = 0;
    this.behind = false;
    this.loads = new Map();
    this.nextLoad = 1;
    this.reports = 0;
    this.watch = undefined;
    this.rebuilding = undefined;
    this.interrupted = false;
    this.suspending = false;
    this.cloneModules = true;
    this.presses = [];
    /** The sounds the last patch plays, those the engine has with their
     * bytes, and those it goes without, for want of `room` or for good, each
     * by its digest. */
    this.played = [];
    this.resident = [];
    this.absent = new Set();
    this.crowded = [];
    this.takes = [];
    this.room = ROOM.bytes;
    this.mode = 0;
    /** Finds a sound's digest and canonical PCM (`Sounds.find`), and a page
     * of one by its digest and number. */
    this.sounds = this.pages = undefined;
    /** Has someone else make the pages asked for on a port (`Sounds.serve`),
     * so that this page may be busy. */
    this.pager = undefined;
    /** Statuses whose sound has not left the device yet. */
    this.unheard = [];
    /** The context frame less the engine's, from the last status. */
    this.offset = undefined;
    this.onstatus = this.onheard = this.onresync = this.onrebuild = this.oninterrupted = this.onfailure = this.onwarning = this.onpress = this.onmissing = undefined;
    this.devices = devices;
    this.house(context);
  }

  /** Makes `context` the one it plays in. */
  house(context) {
    const wanted = this.output?.wanted;
    this.output?.close();
    this.context = context;
    this.underruns = context.playbackStats?.underrunEvents ?? 0;
    this.output = new Output(context, this.devices);
    this.output.onsettle = () => this.stateChanged();
    // One it left says nothing of the audio as it closes.
    context.addEventListener?.('statechange', () => context === this.context && this.stateChanged());
    if (wanted) this.output.choose(wanted);
  }

  /** Goes on in another `context`, at its sample rate, stopped where it is.
   * What the page sends from now on is dropped until the engine is there;
   * then `onresync` asks for all of it, a play among them. */
  async move(context, worklet) {
    if (this.rebuilding) await this.rebuilding;
    const { ticks = 0 } = this.status ?? {};
    await this.rebuild(undefined, { ticks }, async () => {
      this.house(context);
      await context.audioWorklet.addModule(worklet);
    });
    this.node.port.postMessage({ type: 'settle' });
    this.behind = true;
    this.caughtUp();
  }

  /** Makes a processor, waits for its hello and checks it. */
  async boot() {
    const block = this.context.renderQuantumSize ?? 128;
    let node;
    if (this.cloneModules) {
      try {
        node = this.makeNode({ module: this.module, block });
      } catch (error) {
        // Not every engine sends a compiled module to a worklet; then the
        // worklet compiles the bytes itself.
        if (error?.name !== 'DataCloneError') throw error;
        this.cloneModules = false;
      }
    }
    node ??= this.makeNode({ bytes: this.bytes, block });
    const hello = await new Promise((resolve, reject) => {
      node.port.onmessage = (e) => e.data.type === 'hello' && resolve(decodeHello(e.data.bytes));
      node.onprocessorerror = () => reject(new Error(WORDS.AUDIO_UNSTARTED));
    });
    try {
      check(hello, this.context.sampleRate);
    } catch (error) {
      retire(node);
      throw error;
    }
    this.hello = hello;
    this.ticket = this.drained = 0;
    this.presses = [];
    this.offset = undefined;
    node.port.onmessage = (e) => this.receive(node, e.data);
    node.onprocessorerror = () => node === this.node && this.recover(WORDS.AUDIO_FAILED);
    this.output.connect(node);
    this.input?.connect(node);
    this.node = node;
    this.setMode(this.mode);
    this.watchStatus();
  }

  /** How much of the device the engine may use: 0 auto, 1 full, 2 light. It
   * also ends a break the engine takes (`resting` in the status). */
  setMode(mode) {
    this.mode = mode;
    this.node?.port.postMessage({ type: 'mode', mode });
  }

  makeNode(processorOptions) {
    return new AudioWorkletNode(this.context, 'confu', {
      numberOfInputs: 1,
      numberOfOutputs: 2,
      outputChannelCount: [2, 4],
      processorOptions,
    });
  }

  /** Brings `input` (input.js) to the engine, in place of the one it heard,
   * or none. The song loaded says where it goes. */
  hearInput(input) {
    if (this.input !== input) this.input?.close();
    this.input = input;
    if (this.node) input?.connect(this.node);
  }

  receive(node, m) {
    if (node !== this.node) return;
    if (m.type === 'status') {
      this.reports++;
      this.status = decodeStatus(m.buffer);
      if (this.status) this.offset = m.at - this.status.frames;
      try {
        this.onstatus?.(this.status, m.at, new Uint8Array(m.buffer));
        if (this.onheard) this.hear(new Uint8Array(m.buffer.slice(0)), m.at);
      } finally {
        node.port.postMessage({ type: 'recycle', buffer: m.buffer }, [m.buffer]);
      }
    } else if (m.type === 'drained') {
      this.drained = m.ticket;
      this.sounded(m.ticket, m.at);
      this.caughtUp();
    } else if (m.type === 'loaded' || m.type === 'rejected') {
      const load = this.loads.get(m.id);
      this.loads.delete(m.id);
      if (m.type === 'loaded' && load) this.keep(load.sounds);
      if (m.type === 'loaded') load?.resolve();
      else load?.reject(new Refused(text(m.bytes)));
      this.caughtUp();
    } else if (m.type === 'take-ready' && m.id === this.uploading?.id) {
      const { hash, size, resolve, reject } = this.uploading;
      this.uploading = undefined;
      if (m.bytes) return reject(new Refused(text(m.bytes)));
      this.resident.push({ hash, size });
      resolve();
    } else if (m.type === 'want') {
      this.fetch(node, m.name);
    } else if (m.type === 'captured') {
      this.capturing = !m.over;
      this.oncaptured?.({ ...m, samples: m.buffer && new Float32Array(m.buffer) });
      if (m.buffer) node.port.postMessage({ type: 'captured', buffer: m.buffer }, [m.buffer]);
    } else if (m.type === 'midi') {
      this.onmidi?.(new DataView(m.buffer), (frame) => this.timeOf(m.at + frame));
    } else if (m.type === 'overflow') {
      this.behind = true;
    } else if (m.type === 'warning') {
      this.onwarning?.(WORDS.CUT_SHORT);
    }
  }

  /** Once nothing it sent is in flight, a host that dropped something
   * asks the page for its state. */
  caughtUp() {
    if (this.behind && this.drained === this.ticket && !this.loads.size) {
      this.behind = false;
      this.onresync?.();
    }
  }

  /** Sends one transaction of control records. A `key` marks a preview
   * (a knob being dragged): of a run of previews with one key, the worklet
   * applies the newest, and may drop previews under load, so a gesture
   * ends with an edit without a key. Returns false when the engine is
   * behind: the edit was dropped, and `onresync` follows once the engine
   * catches up. */
  edit(bytes, key) {
    if (!this.node || this.behind || this.ticket - this.drained >= WINDOW) {
      this.behind = true;
      return false;
    }
    this.ticket++;
    this.node.port.postMessage({ type: 'edit', bytes, key, ticket: this.ticket }, [bytes]);
    return true;
  }

  /** Times the edit just sent from `timeStamp`, the time of the event
   * that made it: `onpress` gets its times once the block that plays
   * it is rendered (input.press-to-sound). Not for previews, which
   * the worklet may drop, nor while the audio waits, which is no latency. */
  measure(timeStamp) {
    const running = this.context.state === 'running';
    if (running && this.ticket && this.presses.length < WINDOW) this.presses.push({ ticket: this.ticket, timeStamp });
  }

  /** Hands on what the browser says of each press whose edit `frame`
   * plays, asked as it plays, when the answer is most accurate; what does
   * not exist here is NaN. The interface works out the time. */
  sounded(ticket, frame) {
    const { sampleRate, outputLatency = NaN } = this.context;
    const { contextTime = NaN, performanceTime = NaN } = this.context.getOutputTimestamp?.() ?? {};
    while (this.presses[0]?.ticket <= ticket) {
      this.onpress?.([this.presses.shift().timeStamp, frame, sampleRate, contextTime, performanceTime, outputLatency]);
    }
  }

  /** The engine frame an event at `timeStamp` (event time, the clock of
   * `performanceTime`) plays on: a block past where the context rendered at that
   * moment, so a key sounds a steady time after its press. One the page
   * held up longer plays on the first frame not yet rendered. 0, which
   * plays at once, until a status names the engine's frame. */
  frameAt(timeStamp) {
    if (this.offset === undefined) return 0;
    const { sampleRate: rate, currentTime } = this.context;
    const block = this.context.renderQuantumSize ?? 128;
    const soonest = Math.round(currentTime * rate);
    const t = this.context.getOutputTimestamp?.();
    if (!t?.performanceTime) return soonest + block - this.offset;
    const latency = (this.context.baseLatency ?? 0) + (this.context.outputLatency ?? 0);
    const at = t.contextTime + (timeStamp - t.performanceTime) / 1000 + latency;
    return Math.max(soonest, Math.round(at * rate) + block) - this.offset;
  }

  /** The engine frame that left the device at `timeStamp`, which another
   * device's beat is counted by; undefined while nothing plays or the
   * engine's frame is not known. */
  heardAt(timeStamp) {
    if (this.offset === undefined || this.context.state !== 'running') return undefined;
    const { contextTime, performanceTime } = this.context.getOutputTimestamp?.() ?? {};
    const latency = (this.context.baseLatency ?? 0) + (this.context.outputLatency ?? 0);
    const at = performanceTime ? contextTime + (timeStamp - performanceTime) / 1000 : this.context.currentTime - latency;
    return Math.max(0, Math.round(at * this.context.sampleRate) - this.offset);
  }

  /** When context frame `frame` leaves the device, on the clock of events;
   * 0, which is at once, where the browser cannot say. */
  timeOf(frame) {
    const { contextTime, performanceTime } = this.context.getOutputTimestamp?.() ?? {};
    return performanceTime ? performanceTime + (frame / this.context.sampleRate - contextTime) * 1000 : 0;
  }

  /** Hands `bytes` on as `frame` leaves the device, in the order they came;
   * at once where the browser cannot say, and never later than HEARD_MS: a
   * device clock that stands still must not freeze the screen. */
  hear(bytes, frame) {
    const playing = this.context.getOutputTimestamp?.().contextTime;
    const late = (frame / this.context.sampleRate - playing) * 1000;
    if (!(late > 0) && !this.unheard.length) return this.onheard(bytes);
    this.unheard.push(bytes);
    // Each wait hands on the oldest, so none overtakes another.
    setTimeout(() => this.onheard?.(this.unheard.shift()), Math.min(late || 0, HEARD_MS));
  }

  /** Loads patch JSON: a fresh load stops the transport at its start; a
   * patch that carries modules keeps them and the transport running. It
   * is sent at once, so it applies in order with the edits around it.
   *
   * A patch is made for the processor running when it is given, and never
   * goes to another: a new one starts from the page's whole state, taken
   * after it. Past the window, or while behind, a load is dropped, and
   * `onresync` follows once the engine catches up. A patch the engine
   * refuses was compiled by the page, so the processor is suspect: a new
   * one, on the same context, loads the page's state stopped at its start,
   * and fails the load with its reason if it refuses that too. */
  async load(patch) {
    const node = this.node;
    if (this.rebuilding) await this.rebuilding;
    if (this.node !== node) return;
    if (this.behind || this.loads.size >= LOADS) {
      this.behind = true;
      return;
    }
    try {
      await this.send(patch);
    } catch (error) {
      if (!(error instanceof Refused)) throw error;
      await this.rebuild(WORDS.LOAD_REFUSED, { playing: false, ticks: 0 });
    }
  }

  send(patch) {
    const id = this.nextLoad++;
    const bytes = new TextEncoder().encode(patch).buffer;
    // The digests of its sounds; most songs have none and cost no reading.
    const sounds = patch.includes('"assets"') ? Object.keys(JSON.parse(patch).assets ?? {}) : [];
    return new Promise((resolve, reject) => {
      this.loads.set(id, { resolve, reject, sounds });
      this.node.port.postMessage({ type: 'load', bytes, id }, [bytes]);
      this.played = sounds;
      this.takes = this.takes.filter((take) => sounds.includes(keyOf(take)));
      this.supply();
    });
  }

  /** A patch that plays `sounds` is in place: the engine let go of every
   * other one it had, also of one sent since for a patch still on its way,
   * which it gets again. */
  keep(sounds) {
    const held = this.resident.length;
    this.resident = this.resident.filter(({ hash }) => sounds.includes(hash));
    // One that went made room for those that had none.
    if (this.resident.length < held) for (const hash of this.crowded.splice(0)) this.absent.delete(hash);
    this.supply();
  }

  has(hash) {
    return this.resident.some((r) => r.hash === hash);
  }

  /** Sends the engine, one after another, each sound that the last patch
   * plays and that it does not have. */
  async supply() {
    if (this.supplying) return;
    this.supplying = true;
    try {
      for (let hash; (hash = this.played.find((h) => !this.has(h) && !this.absent.has(h))); ) {
        try {
          const bytes = this.takes.find((take) => keyOf(take) === hash) ?? await this.sounds?.(hash);
          // Another patch came while the store was read.
          if (!this.played.includes(hash)) continue;
          const held = this.resident.reduce((n, r) => n + r.size, 0);
          if (!bytes) this.lacks(hash);
          else if (held + roomOf(bytes) <= this.room) await this.sendTake(bytes);
          // A patch on its way may make room; once it is in, this runs again.
          else if (this.loads.size) return;
          else {
            this.crowded.push(hash);
            this.lacks(hash, true);
          }
        } catch (error) {
          // A processor replaced meanwhile has the page's patch sent again.
          if (this.node && this.played.includes(hash)) this.lacks(hash);
        }
      }
    } finally {
      this.supplying = false;
    }
  }

  /** Gives `node` a line to the pager; without one it asks here. */
  line(node) {
    if (!this.pager) return;
    const { port1, port2 } = new MessageChannel();
    const lost = () => node.port.postMessage({ type: 'pager' });
    Promise.resolve(this.pager(port2, lost)).catch(() => {
      port2.close();
      lost();
    });
    node.port.postMessage({ type: 'pager', port: port1 }, [port1]);
  }

  /** Hands `node` the page `name` of a take, a digest and a number, or word
   * that there is none to be had: it asks again while a deck needs it. */
  async fetch(node, name) {
    const [hash, number] = [keyOf(new Uint8Array(name)), new DataView(name).getUint32(KEY_BYTES, true)];
    let sound;
    try {
      sound = await this.pages?.(hash, number);
    } catch {
      // The engine asks for it again.
    }
    node.port.postMessage({ type: 'page', name, sound }, sound ? [sound] : []);
  }

  /** The engine goes without the sound `hash`, for want of room when
   * `crowded`: told once. */
  lacks(hash, crowded = false) {
    this.absent.add(hash);
    this.onmissing?.(hash, crowded);
  }

  /** The page has the sound `hash` now: a song that lacked it plays it. */
  found(hash) {
    if (this.absent.delete(hash)) this.supply();
  }

  /** Takes the next `bars` bars of what plays, from a bar line on, or
   * with 0 ends that early; below 0 it takes the last ones that played:
   * `oncaptured` gets `{samples, frames, bars, over,
   * short}` as they come, the samples only until it returns. A processor
   * that is replaced ends the take, `short`. */
  capture(bars) {
    if (bars) this.capturing = true;
    this.node?.port.postMessage({ type: 'capture', bars });
  }

  /** Keeps a selected take for recovery, as long as a deck plays it. The
   * caller can switch its patch only once these pages are resident in the
   * current processor. */
  async prepareTake(bytes, select) {
    if (this.rebuilding) await this.rebuilding;
    const node = this.node;
    const others = () => this.takes.filter((take) => keyOf(take) !== keyOf(bytes));
    if (others().reduce((n, take) => n + roomOf(take), roomOf(bytes)) > this.room) throw new Error(WORDS.TAKE_CROWDED);
    await this.sendTake(bytes);
    if (this.node !== node) throw new Error(WORDS.TAKE_AGAIN);
    select();
    this.takes = [...others(), bytes];
  }

  /** Sends a sound, its digest and canonical PCM, unless the engine has it. */
  async sendTake(bytes) {
    while (this.uploading) await this.uploading.over;
    if (!this.node) throw new Error(WORDS.TAKE_BUSY);
    const hash = keyOf(bytes);
    if (this.has(hash)) return;
    if (inPages(bytes)) this.line(this.node);
    const id = this.nextLoad++;
    const copy = bytes.slice().buffer;
    const sent = new Promise((resolve, reject) => {
      this.node.port.postMessage({ type: 'take', id, bytes: copy }, [copy]);
      this.uploading = { id, hash, size: roomOf(bytes), resolve, reject };
    });
    this.uploading.over = sent.catch(() => {});
    return sent;
  }

  /** Replaces the processor on the same context (D8): loads the page's
   * whole state and puts the transport back. One rebuild runs at a time;
   * a second request joins it. `first` runs once the old one is gone;
   * without a `reason` nobody is told. */
  rebuild(reason, transport, first) {
    this.rebuilding ??= this.replace(reason, transport, first).finally(() => {
      this.rebuilding = undefined;
    });
    return this.rebuilding;
  }

  /** Rebuilds for a failure nobody awaits. */
  recover(reason) {
    this.rebuild(reason).catch((error) => this.onfailure?.(error));
  }

  async replace(reason, transport, first) {
    const { playing = false, ticks = 0 } = transport ?? this.status ?? {};
    this.stopWatching();
    if (this.node) retire(this.node);
    this.node = undefined;
    if (this.capturing) this.oncaptured?.({ frames: 0, bars: [], over: true, short: true });
    this.capturing = false;
    this.uploading?.reject(new Error(WORDS.TAKE_AGAIN));
    this.uploading = undefined;
    [this.played, this.resident] = [[], []];
    // The page's state holds what the loads in flight would have made.
    const superseded = [...this.loads.values()];
    this.loads.clear();
    try {
      await first?.();
      await this.boot();
      for (const take of this.takes) await this.sendTake(take);
      if (this.state) await this.send(this.state());
    } catch (error) {
      for (const load of superseded) load.reject(error);
      throw error;
    }
    for (const load of superseded) load.resolve();
    if (ticks || playing) this.edit(records.join(records.seek(ticks), ...(playing ? [records.play()] : [])));
    if (reason) this.onrebuild?.(reason);
  }

  /** Watches a running context: a clock that stands still is a device
   * gone without an event (B6), a processor that stops reporting while
   * the clock runs is rebuilt (D8). Passes on the device's underruns. */
  watchStatus() {
    const context = this.context;
    let seen = this.reports;
    let time = context.currentTime;
    let quiet = 0;
    let still = 0;
    let tried = false;
    const every = STALL_MS / 2;
    this.watch = setInterval(() => {
      const underruns = context.playbackStats?.underrunEvents ?? this.underruns;
      // One stumble is told as dozens: all since the last look are one.
      if (underruns > this.underruns) this.node?.port.postMessage({ type: 'underrun' });
      this.underruns = underruns;
      if (context.state !== 'running') {
        seen = this.reports;
        time = context.currentTime;
        quiet = still = 0;
        return;
      }
      if (context.currentTime !== time) {
        time = context.currentTime;
        still = 0;
        tried = false;
      } else if (++still * every >= STALL_MS) {
        quiet = still = 0;
        this.output.stalled(tried);
        tried = true;
        return;
      }
      if (this.reports !== seen) {
        seen = this.reports;
        quiet = 0;
      } else if (++quiet * every >= STALL_MS) {
        this.recover(WORDS.AUDIO_STALLED);
      }
    }, every);
  }

  stopWatching() {
    clearInterval(this.watch);
  }

  stateChanged() {
    const state = this.context.state;
    const interrupted = state !== 'running' && state !== 'closed' && !this.suspending && !this.output.busy;
    if (interrupted !== this.interrupted) {
      this.interrupted = interrupted;
      this.oninterrupted?.(interrupted);
    }
  }

  /** Gives the audio back after an interruption; call it from a gesture.
   * The engine kept its state, so playback goes on where it was. Fails
   * while the device still holds the audio. */
  async resume() {
    await this.context.resume();
    this.stateChanged();
  }

  /** Stops the audio on purpose, which is not an interruption. */
  async suspend() {
    this.suspending = true;
    try {
      await this.context.suspend();
    } finally {
      this.suspending = false;
    }
  }

  close() {
    this.stopWatching();
    this.output.close();
    this.hearInput(undefined);
    this.uploading?.reject(new Error(WORDS.TAKE_CLOSED));
    this.uploading = undefined;
    if (this.node) retire(this.node);
    this.node = undefined;
  }
}

/** Stops a processor: one renders, and holds its engine, until it says it
 * is done, connected or not. A failed one is gone already. */
function retire(node) {
  node.disconnect();
  node.onprocessorerror = null;
  node.port.onmessage = null;
  node.port.postMessage({ type: 'close' });
}

function check(hello, sampleRate) {
  if (!hello) throw new Mismatch(WORDS.NO_HELLO);
  if (hello.protocol < PROTOCOL) {
    throw new Mismatch(fill(WORDS.OLD_ENGINE, hello.protocol, PROTOCOL));
  }
  if (hello.sampleRate !== Math.fround(sampleRate)) {
    throw new Mismatch(fill(WORDS.WRONG_RATE, hello.sampleRate, sampleRate));
  }
}

function text(buffer) {
  return new TextDecoder().decode(buffer);
}
