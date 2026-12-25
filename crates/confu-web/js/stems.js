// The stems of a song, one 32-bit float WAV for each place it is heard at,
// in one ZIP. Loaded by render.js when an export wants them.

import { load } from './files.js';
import { WORDS } from './words.js';
import { Zip, crc } from './zip.js';

/** Bytes that wait before they become a blob, which the browser may keep on
 * disk. */
const PART = 384 * 1024;

/** The stems `App::export_job` lists: slot, channel, and a name's length and
 * bytes each. */
export function listed(bytes) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const stems = [];
  for (let at = 0; at < bytes.length;) {
    const end = at + 12 + v.getUint32(at + 8, true);
    stems.push({ slot: v.getInt32(at, true), channel: v.getInt32(at + 4, true), name: new TextDecoder().decode(bytes.slice(at + 12, end)) });
    at = end;
  }
  return stems;
}

export class Stems {
  /** Listens in the engine `web` of the module `x`, whose song is loaded,
   * for a file of `frames`; `put` hands the engine bytes, and a call of it
   * plays up to `block` frames. */
  static async begin(x, web, put, { bytes, frames, rate, block }) {
    const w = await load('confu_take.wasm', WORDS.NO_EXPORT);
    const length = w.wav_float(rate, frames);
    if (!length) throw new Error(WORDS.NO_EXPORT);
    const header = new Uint8Array(w.memory.buffer, w.wav_bytes(), length).slice();
    const stems = listed(bytes);
    x.confu_tap(web, put(new Uint8Array(Int32Array.from(stems.flatMap((s) => [s.slot, s.channel])).buffer)), block);
    return new Stems(x, web, stems, header, frames);
  }

  constructor(x, web, stems, header, frames) {
    Object.assign(this, { x, web, frames, ran: 0 });
    this.stems = stems.map(({ name }) => ({ name, sounds: false, crc: crc(header), size: header.length, parts: [], part: [header], waiting: 0 }));
  }

  /** Takes in the `n` frames the engine just played. A place before the
   * master is heard sooner than the mix: each file starts at its own first
   * frame of the song, so all start together. */
  hear(n) {
    this.stems.forEach((stem, i) => {
      const late = this.x.confu_tap_late(this.web, i) - this.ran;
      const [from, to] = [Math.max(late, 0), Math.min(n, this.frames + late)];
      if (to <= from) return;
      const [l, r] = [0, 1].map((side) => new Float32Array(this.x.memory.buffer, this.x.confu_tapped(this.web, i, side), n));
      const both = new Float32Array(2 * (to - from));
      for (let f = from; f < to; f++) {
        both[2 * (f - from)] = l[f];
        both[2 * (f - from) + 1] = r[f];
      }
      stem.sounds ||= both.some((x) => x !== 0);
      const bytes = new Uint8Array(both.buffer);
      stem.crc = crc(bytes, stem.crc);
      stem.size += bytes.length;
      stem.part.push(bytes);
      stem.waiting += bytes.length;
      if (stem.waiting < PART) return;
      stem.parts.push(new Blob(stem.part));
      stem.part = [];
      stem.waiting = 0;
    });
    this.ran += n;
    this.x.confu_untapped(this.web);
  }

  /** The ZIP, without what never sounded. */
  finish() {
    const zip = new Zip();
    for (const stem of this.stems) {
      if (stem.sounds) zip.add(`${stem.name}.wav`, [...stem.parts, ...stem.part], stem);
    }
    return zip.finish();
  }
}
