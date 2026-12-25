// SHARE's take: writes what the worklet hears into a WAV, a mark at each
// bar, and sends the file on. Loaded on demand.

import { CAPTURE_FRAMES } from './host.js';
import { download } from './files.js';
import { Wav } from './wav.js';
import { WORDS } from './words.js';

/** How far a take is and where it goes, as the interface numbers them
 * (`wire::input::SHARE`, `perform::To`). */
export const STATE = { IDLE: 0, WAITING: 1, BAR: 2, READY: 3 };
export const TO = { FILE: 0, PLAYER: 1, APPS: 2, NOWHERE: 3, TRACK: 4 };

/** One take of `bars` bars of what `audio` plays, or below 0 of the last
 * that played. `onstate` hears
 * `(state, n)`; `play` takes the file to PL-1 and `keep` to a sampler
 * track, and each says whether it went. */
export class Take {
  constructor(bars, audio, { onstate, onerror, play, keep }) {
    Object.assign(this, { bars, audio, onstate, onerror, play, keep });
    this.bar = 0;
    onstate(STATE.WAITING, 0);
    this.begun = this.begin(bars).catch((error) => this.fail(error.message));
  }

  async begin(bars) {
    this.wav = await Wav.begin(this.audio.context.sampleRate, CAPTURE_FRAMES);
    // Ended before it could begin.
    if (this.ended) return this.onstate(STATE.IDLE, 0);
    this.audio.oncaptured = (m) => this.hear(m);
    this.audio.capture(bars);
    this.asked = true;
  }

  /** Ends it early; what it has stays. */
  end() {
    this.ended = true;
    if (this.asked) this.audio.capture(0);
  }

  fail(why) {
    this.audio.oncaptured = undefined;
    this.onstate(STATE.IDLE, 0);
    this.onerror(why);
  }

  hear({ samples, frames, bars, over, whole, short }) {
    try {
      for (const [at, ticks] of bars) {
        this.wav.bar(this.wav.frames + at, ticks);
        this.onstate(STATE.BAR, ++this.bar);
      }
      if (frames) {
        this.wav.room(frames).set(samples.subarray(0, 2 * frames));
        this.wav.push(frames);
      }
      if (!over) return;
      this.audio.oncaptured = undefined;
      if (short) this.onerror(WORDS.TAKE_SHORT);
      else if (!this.wav.frames && this.bars < 0) this.onerror(WORDS.TAKE_NONE);
      if (!this.wav.frames) return this.onstate(STATE.IDLE, 0);
      if (whole) this.wav.bar(this.wav.frames, 0);
      this.file = new File([this.wav.finish()], WORDS.TAKE_NAME, { type: 'audio/wav' });
      this.wav = undefined;
      this.onstate(STATE.READY, Number(!!navigator.canShare?.({ files: [this.file] })));
    } catch (error) {
      this.audio.capture(0);
      this.fail(error.message);
    }
  }

  /** Sends the file `to` one of the places. It stays when it did not get
   * there. */
  async send(to) {
    if (!this.file) return;
    if (to === TO.FILE) download(this.file);
    if (to === TO.PLAYER && !(await this.play(this.file))) return;
    if (to === TO.TRACK && !(await this.keep(this.file))) return;
    if (to === TO.APPS) {
      try {
        await navigator.share({ files: [this.file] });
      } catch (error) {
        if (error.name !== 'AbortError') this.onerror(error.message);
        return;
      }
    }
    this.file = undefined;
    this.onstate(STATE.IDLE, 0);
  }
}
