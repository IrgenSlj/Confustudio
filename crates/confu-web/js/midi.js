// MIDI in (B6): a keyboard plays the moment it is plugged in. Each input
// holds one of the engine's MIDI ports while it is there. Its setup, which
// says whether it plays notes and its auto channel, is kept per device,
// by its name and its place among the inputs of that name, so two of one
// model stay apart. A device's setup comes back with it. A device that goes
// ends the notes it holds. Without MIDI, or with it refused, the page says
// why and what plays instead. Clock in stays off: system messages are not
// sent on.

import { records } from './host.js';

/** The engine's MIDI input ports (`receive::MIDI_INPUTS`). */
export const PORTS = 16;

/** A device seen for the first time plays notes, on every channel. */
const FRESH = Object.freeze({ notes: true, auto: null });

/** Why MIDI is off, and what plays instead. */
export const WHY = {
  missing: 'This browser has no MIDI: the pads and keys play, and a desktop browser plays a keyboard.',
  denied: 'MIDI is blocked for this page: allow it in the site settings to play a keyboard. The pads and keys play.',
};

/**
 * The page's MIDI inputs.
 *
 * - `send(bytes)`: control records for the engine.
 * - `frameAt(timeStamp)`: the engine frame an event at `timeStamp` plays on.
 * - `store`: `{ get(), set(text) }`, where the setups are kept.
 * - `onchange(names)`: the inputs that play, by name, after each change.
 */
export class Midi {
  /** Asks for MIDI: `{ midi }`, or `{ why }` it is off. */
  static async open(nav, options) {
    if (typeof nav?.requestMIDIAccess !== 'function') return { why: WHY.missing };
    try {
      return { midi: new Midi(await nav.requestMIDIAccess({ sysex: false }), options) };
    } catch (error) {
      return { why: error?.name === 'NotSupportedError' ? WHY.missing : WHY.denied };
    }
  }

  constructor(access, { send, frameAt, store, onchange }) {
    this.access = access;
    this.send = send;
    this.frameAt = frameAt;
    this.store = store;
    this.onchange = onchange;
    this.setups = kept(store?.get());
    /** Each input that plays: `{ port, key }`. */
    this.inputs = new Map();
    this.pending = [];
    access.onstatechange = () => this.scan();
    this.scan();
  }

  /** Brings the ports in step with the inputs that are there. */
  scan() {
    const there = [...this.access.inputs.values()].filter((i) => i.state !== 'disconnected');
    for (const input of this.inputs.keys()) if (!there.includes(input)) this.detach(input);
    for (const input of there) if (!this.inputs.has(input)) this.attach(input);
    this.onchange?.([...this.inputs.keys()].map((i) => i.name));
  }

  attach(input) {
    const taken = new Set([...this.inputs.values()].map((i) => i.port));
    const port = [...Array(PORTS).keys()].find((p) => !taken.has(p));
    // Past the engine's ports an input waits for one to free.
    if (port === undefined) return;
    const keys = new Set([...this.inputs.values()].map((i) => i.key));
    let n = 0;
    while (keys.has(key(input, n))) n++;
    this.inputs.set(input, { port, key: key(input, n) });
    this.tell(input);
    input.onmidimessage = (e) => this.message(port, e);
  }

  /** The device went: the port ends its notes and stays off until it is
   * given again. */
  detach(input) {
    const { port } = this.inputs.get(input);
    this.inputs.delete(input);
    input.onmidimessage = null;
    this.queue(records.midiInput(port, false, null));
  }

  /** Tells the engine an input's setup. */
  tell(input) {
    const { port, key } = this.inputs.get(input);
    const { notes, auto } = this.setups[key] ?? FRESH;
    this.queue(records.midiInput(port, notes, auto));
  }

  /** The setup of the device at `key`: whether it plays notes, and its
   * auto channel (0–15; null plays every channel). */
  setup(key) {
    return { ...(this.setups[key] ?? FRESH) };
  }

  /** Changes a device's setup and keeps it; one that is there hears it at
   * once. */
  set(key, { notes, auto }) {
    this.setups[key] = { notes, auto };
    this.store?.set(JSON.stringify(this.setups));
    for (const [input, held] of this.inputs) if (held.key === key) this.tell(input);
  }

  /** Takes the setups of every device at once and keeps them. */
  restore(setups) {
    this.setups = { ...setups };
    this.store?.set(JSON.stringify(this.setups));
    for (const input of this.inputs.keys()) this.tell(input);
  }

  /** The inputs that play: `{ key, name, port }`. */
  list() {
    return [...this.inputs].map(([input, { key, port }]) => ({ key, name: input.name, port }));
  }

  /** The engine lost what it was told, or a new one started: every port
   * ends what it holds and hears its setup again. */
  restate() {
    for (const [input, { port }] of this.inputs) {
      this.queue(records.midiInput(port, false, null));
      this.tell(input);
    }
  }

  /** Sends on each channel message in `e.data`, on the frame it belongs
   * to. */
  message(port, e) {
    const data = e.data;
    const frame = this.frameAt(e.timeStamp);
    for (let at = 0; at < data.length; ) {
      const status = data[at];
      const len = status >= 0xf0 ? data.length : (status & 0xe0) === 0xc0 ? 2 : 3;
      if (status >= 0x80 && status < 0xf0 && at + len <= data.length) {
        this.queue(records.midi(port, frame, data.subarray(at, at + len)));
      }
      at += status >= 0x80 ? len : 1;
    }
  }

  /** Records sent together at the end of the task that made them. */
  queue(bytes) {
    if (!this.pending.length) queueMicrotask(() => this.send(records.join(...this.pending.splice(0))));
    this.pending.push(bytes);
  }
}

/** A device's name: its label and its place among inputs with that
 * label. */
function key(input, n) {
  return `${input.name || input.id} #${n + 1}`;
}

function kept(text) {
  try {
    const setups = JSON.parse(text ?? '{}');
    return setups && typeof setups === 'object' && !Array.isArray(setups) ? setups : {};
  } catch {
    return {};
  }
}
