// The page's MIDI (B6): it says which ports there are and relays their
// bytes, and the interface decides what each device does. Each input and
// each output keeps one of the engine's port numbers while it is there. A
// device that goes ends the notes it holds. Without MIDI, or with it
// refused, the page says why and what plays instead. Of the system messages
// that come in only the clock's are sent on, from the port the song
// follows. What the engine plays goes out with the time it is heard, which
// the browser keeps to better than the page could.

import { records } from './host.js';
import { WORDS } from './words.js';

/** The engine's ports each way (`receive::MIDI_INPUTS`). */
export const PORTS = 16;

/** The clock's messages: song position, pulse, start, continue, stop. */
const CLOCK = [0xf2, 0xf8, 0xfa, 0xfb, 0xfc];

/** Why MIDI is off, and what plays instead. */
export const WHY = {
  missing: WORDS.NO_MIDI,
  denied: WORDS.MIDI_BLOCKED,
};

/**
 * The page's MIDI ports.
 *
 * - `send(bytes)`: control records for the engine.
 * - `frameAt(timeStamp)`: the engine frame an event at `timeStamp` plays on.
 * - `beatAt(port, timeStamp)`: the frame that was heard at `timeStamp`, or
 *   undefined when the song does not follow the clock of `port`.
 * - `knob(channel, controller, value, timeStamp)`: a controller moved, its
 *   channel from 1; whether the song has that knob, so that no instrument
 *   gets it.
 * - `onports(ports)`: the ports that are there, `{ input, port, name }`, at
 *   the start and as they change.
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

  constructor(access, { send, frameAt, beatAt, knob, onports }) {
    this.access = access;
    this.send = send;
    this.frameAt = frameAt;
    this.beatAt = beatAt;
    this.knob = knob;
    this.onports = onports;
    /** Each port that is there, with its number. */
    this.inputs = new Map();
    this.outputs = new Map();
    this.pending = [];
    access.onstatechange = () => this.scan();
    this.scan();
  }

  /** Brings the numbers in step with the ports that are there. */
  scan() {
    number(this.inputs, this.access.inputs, {
      came: (input, port) => (input.onmidimessage = (e) => this.message(port, e)),
      // A hidden page draws no frame, so the interface may hear of it late:
      // the port ends its notes now and stays off until it is set up again.
      went: (input, port) => {
        input.onmidimessage = null;
        this.queue(records.midiInput(port, false, null));
      },
    });
    number(this.outputs, this.access.outputs);
    this.onports?.(this.list());
  }

  /** The ports that are there. */
  list() {
    const each = (ports, input) => [...ports].map(([{ name, id }, port]) => ({ input, port, name: name || id }));
    return [...each(this.inputs, true), ...each(this.outputs, false)];
  }

  /** Sends on each message in `e.data` that is a channel's or the clock's,
   * on the frame it belongs to. */
  message(port, e) {
    const data = e.data;
    const frame = this.frameAt(e.timeStamp);
    for (let at = 0; at < data.length; ) {
      const status = data[at];
      const len = status === 0xf0 ? data.length : length(status);
      let due = status >= 0x80 && status < 0xf0 ? frame : undefined;
      if (CLOCK.includes(status)) due = this.beatAt?.(port, e.timeStamp);
      if ((status & 0xf0) === 0xb0 && at + len <= data.length) {
        if (this.knob?.((status & 15) + 1, data[at + 1], data[at + 2], e.timeStamp)) due = undefined;
      }
      if (due !== undefined && at + len <= data.length) {
        this.queue(records.midi(port, due, data.subarray(at, at + len)));
      }
      at += status >= 0x80 ? len : 1;
    }
  }

  /** Sends out the engine's `messages` (`confu_midi`), each at the time
   * `timeOf` its frame. One for a device that is gone is dropped. */
  play(messages, timeOf) {
    const outputs = new Map([...this.outputs].map(([output, port]) => [port, output]));
    for (let at = 0; at < messages.byteLength; at += 8) {
      const status = messages.getUint8(at + 5);
      const bytes = new Uint8Array(messages.buffer, messages.byteOffset + at + 5, length(status));
      outputs.get(messages.getUint8(at + 4))?.send(bytes, timeOf(messages.getInt32(at, true)));
    }
  }

  /** Records sent together at the end of the task that made them. */
  queue(bytes) {
    if (!this.pending.length) queueMicrotask(() => this.send(records.join(...this.pending.splice(0))));
    this.pending.push(bytes);
  }
}

/** How many bytes a message has that begins with `status`. */
function length(status) {
  if (status >= 0xf0) return status === 0xf2 ? 3 : 1;
  return (status & 0xe0) === 0xc0 ? 2 : 3;
}

/** Lets go of the `held` ports that left `all` and gives each new one the
 * first free number. Past the last, a port waits for one to free. */
function number(held, all, { came, went } = {}) {
  const there = [...all.values()].filter((p) => p.state !== 'disconnected');
  for (const [port, n] of held) {
    if (there.includes(port)) continue;
    held.delete(port);
    went?.(port, n);
  }
  for (const port of there) {
    if (held.has(port)) continue;
    const taken = new Set(held.values());
    const n = [...Array(PORTS).keys()].find((n) => !taken.has(n));
    if (n === undefined) return;
    held.set(port, n);
    came?.(port, n);
  }
}
