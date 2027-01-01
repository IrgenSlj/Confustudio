// The device's input, from the person's yes until it closes: for a sampler's
// recording (mic.js) or a channel of the mixer (host.js). Loaded on demand.

import { WORDS, fill } from './words.js';

/** As it sounds: what a call cleans off a voice, music needs. */
const PLAIN = { echoCancellation: false, noiseSuppression: false, autoGainControl: false, channelCount: { ideal: 2 } };

/** How many are open, and what the page's audio session was before. */
let open = 0;
let before;

/** The page both plays and records while an input is open: a phone that
 * thinks it only plays gives no sound in, and one that is left so after keeps
 * its speaker low. */
function session(change) {
  const { audioSession } = navigator;
  const was = open;
  open += change;
  if (!audioSession) return;
  if (!was) before = audioSession.type;
  audioSession.type = open ? 'play-and-record' : before;
}

export class Input {
  /** Asks for the input; the browser may ask the person. Throws what to
   * tell them. */
  static async open(context) {
    const { mediaDevices } = navigator;
    if (!mediaDevices?.getUserMedia) throw new Error(WORDS.NO_MIC);
    session(1);
    try {
      const stream = await mediaDevices.getUserMedia({ audio: PLAIN });
      return new Input(context, stream);
    } catch (error) {
      session(-1);
      throw error.name === 'NotAllowedError' ? new Error(WORDS.MIC_REFUSED) : error;
    }
  }

  constructor(context, stream) {
    this.context = context;
    this.stream = stream;
    /** `ongone()`: its device went. */
    this.ongone = undefined;
    for (const track of stream.getTracks()) track.onended = () => this.ongone?.();
  }

  /** Brings it to `node`, and to no other. */
  connect(node) {
    this.source ??= this.context.createMediaStreamSource(this.stream);
    this.source.disconnect();
    this.source.connect(node);
  }

  /** Frames from where the context renders a sound to where it comes back in
   * through the input, as far as the browser says. */
  late() {
    const { baseLatency = 0, outputLatency, sampleRate } = this.context;
    const { latency = baseLatency } = this.stream.getTracks()[0]?.getSettings?.() ?? {};
    return Math.round((baseLatency + (outputLatency || 0) + latency) * sampleRate);
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    this.source?.disconnect();
    for (const track of this.stream.getTracks()) track.stop();
    session(-1);
  }
}

/** How often `feed` was asked. */
let asked = 0;

/** Opens the input for a channel of `audio`'s mixer, or closes it unless
 * `on`. `onfed(late)` says how many milliseconds late it is heard, or nothing
 * once it is closed though it was wanted; `tell` says why. The last call
 * holds, however long the person takes to answer an earlier one. */
export async function feed(on, audio, { onfed, tell }) {
  const ask = ++asked;
  if (!on) return audio?.hearInput(undefined);
  try {
    if (!audio) throw new Error(WORDS.TAKE_EARLY);
    const input = await Input.open(audio.context);
    if (ask !== asked) return input.close();
    input.ongone = () => {
      if (audio.input !== input) return;
      audio.hearInput(undefined);
      onfed();
      tell(WORDS.INPUT_GONE);
    };
    audio.hearInput(input);
    onfed((1000 * input.late()) / audio.context.sampleRate);
  } catch (error) {
    if (ask !== asked) return;
    onfed();
    tell(fill(WORDS.INPUT_SHUT, error.message));
  }
}
