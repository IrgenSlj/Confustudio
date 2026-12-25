// A WAV file as it is made: its samples go through the encoder of the take
// importer's module and wait as parts of a blob. Loaded on demand.

import { load } from './files.js';
import { WORDS } from './words.js';

/** Bytes a part of the file has. */
const PART = 384 * 1024;

/** One 24-bit stereo file. */
export class Wav {
  /** Begins one at `rate`, for up to `most` frames a push. */
  static async begin(rate, most) {
    return new Wav(await load('confu_take.wasm', WORDS.NO_EXPORT), rate, most);
  }

  constructor(w, rate, most) {
    this.w = w;
    this.samples = w.wav_begin(rate, most);
    if (!this.samples) throw new Error(WORDS.NO_EXPORT);
    this.frames = 0;
    this.parts = [];
    this.part = [];
    this.waiting = 0;
  }

  /** Where `frames` interleaved go before a push. */
  room(frames) {
    return new Float32Array(this.w.memory.buffer, this.samples, 2 * frames);
  }

  copy(length) {
    return new Uint8Array(this.w.memory.buffer, this.w.wav_bytes(), length).slice();
  }

  push(frames) {
    const bytes = this.copy(this.w.wav_push(frames));
    this.part.push(bytes);
    this.frames += frames;
    this.waiting += bytes.length;
    // The browser may keep a blob on disk, not in memory.
    if (this.waiting >= PART) {
      this.parts.push(new Blob(this.part));
      this.part = [];
      this.waiting = 0;
    }
  }

  /** Marks a bar of `ticks` that begins at `frame` of the file; without
   * ticks, the end of the last one. */
  bar(frame, ticks) {
    this.w.wav_bar(frame, ticks);
  }

  finish() {
    const header = this.w.wav_finish();
    if (!header) throw new Error(WORDS.NO_EXPORT);
    const first = this.copy(header);
    const last = this.copy(this.w.wav_trailer());
    return new Blob([first, ...this.parts, ...this.part, last], { type: 'audio/wav' });
  }
}
