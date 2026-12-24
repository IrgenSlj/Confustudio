// The microphone as a recording for a sampler: opened on a tap, closed as
// soon as it ends. Loaded on demand.

import { CAPTURE_FRAMES, ROOM } from './host.js';
import { Wav } from './wav.js';
import { WORDS } from './words.js';

/** How far a recording is, as the interface numbers it (`wire::input::MIC`). */
export const STATE = { OFF: 0, ASKED: 1, ON: 2 };
/** As it sounds: what a call cleans off a voice, music needs. */
const PLAIN = { echoCancellation: false, noiseSuppression: false, autoGainControl: false, channelCount: { ideal: 2 } };

/** One recording, for as long as this device takes. `onstate` hears
 * `(state, tenths of a second, level in thousandths)`, and `keep` takes the
 * file. */
export class Mic {
  constructor(context, { onstate, onerror, keep, seconds = ROOM.seconds }) {
    Object.assign(this, { context, onstate, onerror, keep });
    this.most = seconds * context.sampleRate;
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
    this.ear = new AudioWorkletNode(context, 'confu-ear', { numberOfInputs: 1, numberOfOutputs: 1 });
    this.ear.port.onmessage = ({ data }) => this.hear(data);
    // One pulled out keeps what it gave.
    for (const track of this.stream.getTracks()) track.onended = () => this.end();
    // Its output is silence; connected, it runs in every browser.
    this.source.connect(this.ear).connect(context.destination);
    this.onstate(STATE.ON, 0, 0);
  }

  /** Ends it; what it has is the recording. */
  end() {
    if (this.ended) return;
    this.ended = true;
    // The browser may still be asking the person.
    if (!this.ear) return this.onstate(STATE.OFF, 0, 0);
    // A context that stands still sends no last buffer.
    if (this.context.state === 'running') this.ear.port.postMessage({});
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

  hear({ buffer, frames, peak, over }) {
    if (this.done) return;
    try {
      const { wav, context } = this;
      const take = Math.min(frames, this.most - wav.frames);
      if (take) {
        wav.room(take).set(new Float32Array(buffer, 0, 2 * take));
        wav.push(take);
      }
      if (!over && wav.frames < this.most) {
        this.ear.port.postMessage({ buffer }, [buffer]);
        this.onstate(STATE.ON, Math.floor((10 * wav.frames) / context.sampleRate), Math.round(1000 * peak));
        return;
      }
      this.finish();
    } catch (error) {
      this.done = true;
      this.fail(error);
    }
  }

  finish() {
    if (this.done) return;
    this.ended = this.done = true;
    const file = this.wav.frames && new File([this.wav.finish()], WORDS.MIC_NAME, { type: 'audio/wav' });
    this.close();
    if (file) this.keep(file);
  }
}
