// The microphone as a recording for a sampler: opened on a tap, closed as
// soon as it ends. Loaded on demand.

import { CAPTURE_FRAMES, ROOM } from './host.js';
import { Wav } from './wav.js';
import { WORDS } from './words.js';

/** How far a recording is, as the interface numbers it (`wire::input::MIC`). */
export const STATE = { OFF: 0, ASKED: 1, ON: 2, WAITS: 3, ENDS: 4 };
/** Seconds after a bar line in which a tap to end it means that line. */
const GRACE = 0.25;
/** As it sounds: what a call cleans off a voice, music needs. */
const PLAIN = { echoCancellation: false, noiseSuppression: false, autoGainControl: false, channelCount: { ideal: 2 } };

/** One recording, for as long as this device takes. While the song plays it
 * waits for a bar line, and ends with a bar. `onstate` hears
 * `(state, tenths of a second, level in thousandths)`, and `keep` takes the
 * file. */
export class Mic {
  constructor(context, { onstate, onerror, keep, seconds = ROOM.seconds }) {
    Object.assign(this, { context, onstate, onerror, keep });
    this.most = seconds * context.sampleRate;
    // What came in, and of it what the file does not have yet: a tap just
    // after a bar line takes the last back.
    this.heard = 0;
    this.held = [];
    onstate(STATE.ASKED, 0, 0);
    this.begun = this.begin().catch((error) => this.fail(error));
  }

  async begin() {
    const { mediaDevices } = navigator;
    if (!mediaDevices?.getUserMedia) throw new Error(WORDS.NO_MIC);
    const { context } = this;
    this.stream = await mediaDevices.getUserMedia({ audio: PLAIN });
    if (context.state !== 'running') await context.resume();
    [this.wav] = await Promise.all([
      Wav.begin(context.sampleRate, CAPTURE_FRAMES),
      context.audioWorklet.addModule(new URL('./ear.js', import.meta.url)),
    ]);
    // Ended before it could begin.
    if (this.ended) return this.close();
    this.source = context.createMediaStreamSource(this.stream);
    this.ear = new AudioWorkletNode(context, 'confu-ear', { numberOfInputs: 1, numberOfOutputs: 1, processorOptions: { late: this.late(), grace: GRACE * context.sampleRate } });
    this.ear.port.onmessage = ({ data }) => this.hear(data);
    // One pulled out keeps what it gave.
    for (const track of this.stream.getTracks()) track.onended = () => this.end(true);
    // Its output is silence; connected, it runs in every browser.
    this.source.connect(this.ear).connect(context.destination);
  }

  /** Frames from where the context renders a sound to where it comes back in
   * through the microphone, as far as the browser says. */
  late() {
    const { baseLatency = 0, outputLatency, sampleRate } = this.context;
    const { latency = baseLatency } = this.stream.getTracks()[0]?.getSettings?.() ?? {};
    return Math.round((baseLatency + (outputLatency || 0) + latency) * sampleRate);
  }

  /** Ends it with the bar, or `now`, as a second time does; what it has is
   * the recording. */
  end(now = false) {
    if (this.done || (this.ended && !this.ear)) return;
    this.ended = true;
    // The browser may still be asking the person.
    if (!this.ear) return this.onstate(STATE.OFF, 0, 0);
    // A context that stands still sends no last buffer.
    if (this.context.state === 'running') this.ear.port.postMessage({ now });
    else this.finish();
  }

  close() {
    this.source?.disconnect();
    this.ear?.disconnect();
    for (const track of this.stream?.getTracks() ?? []) track.stop();
    if (this.ear || !this.ended) this.onstate(STATE.OFF, 0, 0);
  }

  fail(error) {
    this.close();
    // Ended while the browser asked: nobody waits for it.
    if (!this.ear && this.ended) return;
    this.onerror(error.name === 'NotAllowedError' ? WORDS.MIC_REFUSED : error.message);
  }

  /** Puts what came in before `frame` in the file, whole buffers unless it is
   * the `last`. */
  write(frame, last) {
    const { wav, held } = this;
    while (held.length) {
      const { buffer, frames } = held[0];
      const n = Math.max(0, Math.min(frames, frame - wav.frames));
      if (n < frames && !last) return;
      held.shift();
      if (n > 0) {
        wav.room(n).set(new Float32Array(buffer, 0, 2 * n));
        wav.push(n);
      }
      if (!last) this.ear.port.postMessage({ buffer }, [buffer]);
    }
  }

  hear({ buffer, frames, peak, waits, ends, over, cut }) {
    if (this.done) return;
    try {
      const { sampleRate } = this.context;
      frames = Math.min(frames, this.most - this.heard);
      this.held.push({ buffer, frames });
      this.heard += frames;
      if (over || this.heard >= this.most) return this.finish(cut);
      this.write(this.heard - 2 * GRACE * sampleRate);
      const state = waits ? STATE.WAITS : ends ? STATE.ENDS : STATE.ON;
      this.onstate(state, Math.floor((10 * this.heard) / sampleRate), Math.round(1000 * peak));
    } catch (error) {
      this.done = true;
      this.fail(error);
    }
  }

  finish(cut = 0) {
    if (this.done) return;
    this.ended = this.done = true;
    this.write(this.heard - cut, true);
    const file = this.wav.frames && new File([this.wav.finish()], WORDS.MIC_NAME, { type: 'audio/wav' });
    this.close();
    if (file) this.keep(file);
  }
}
