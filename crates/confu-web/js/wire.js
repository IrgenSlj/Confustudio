// The records between the page and the interface's module: their numbers,
// and how they are written and read. Their layouts live in
// crates/confu-app/src/wire.rs.

import { WORDS, fill } from './words.js';

export const IN = { RESIZE: 1, POINTER: 2, WHEEL: 3, KEY: 4, TEXT: 5, FOCUS: 6, CLOCK: 7, PASTE: 8, TRANSPORT: 9, STATUS: 10, WORK: 11, MOTION: 12, ACT: 13, READER: 14, NOTE: 15, PRESS: 16, COARSE: 17, PORTS: 18, EXPORT: 19, SHARE: 20, ELSEWHERE: 21, STUDIED: 22, MIC: 23, OUTPUTS: 24, CAP: 25, LIBRARY: 26, CLOSING: 27, INPUT: 28 };
/** The status card's slots (crates/confu-app/src/wire.rs, `note`). */
export const NOTE = { STATE: 0, TOLD: 1, PRESS: 2, MIDI: 3, ENGINE: 4, HOST: 5 };
export const OUT = {
  TEXTURE_SET: 1, TEXTURE_FREE: 2, VERTICES: 3, INDICES: 4, DRAWS: 5,
  CURSOR: 6, COPY: 7, ENGINE_LOAD: 8, ENGINE_RECORDS: 9, FRAME: 10, THEME: 11, SETTINGS: 12,
  MIRROR_NODE: 13, MIRROR_GONE: 14, MIRROR_FOCUS: 15, FULL_SCREEN: 16, CHOOSE_TAKE: 17,
  SAVE_SETTINGS: 18, LOAD_SETTINGS: 19, EXPORT: 20, STOP_EXPORT: 21, SAVE_EXPORT: 22, SHARE: 23, SEND_TAKE: 24,
  SEGMENT: 25, JOURNAL: 26, REOPEN: 27, SAVE_SONG: 28, OPEN_SONG: 29, KEPT: 30, OURS: 31, CHOOSE_SOUND: 32,
  STUDY: 33, MIC: 34, SAMPLE_KIT: 35, OUTPUTS: 36, CAPS: 37, LIBRARY: 38, PICK: 39, STUDIO: 40, FORGET: 41,
  PRINT: 42, SAVE_PRESETS: 43, LOAD_PRESETS: 44, LOAD_SCALE: 45, INPUT: 46,
};

/** Input records for the next frame. */
export class Records {
  constructor() {
    this.bytes = new Uint8Array(1024);
    this.len = 0;
  }

  /** Appends a record whose body `write(view, at)` fills `size` bytes. */
  push(kind, size, write) {
    const need = this.len + 8 + Math.ceil(size / 4) * 4;
    if (need > this.bytes.length) {
      const grown = new Uint8Array(Math.max(need, this.bytes.length * 2));
      grown.set(this.bytes.subarray(0, this.len));
      this.bytes = grown;
    }
    const v = new DataView(this.bytes.buffer);
    v.setUint16(this.len, kind, true);
    v.setUint16(this.len + 2, 0, true);
    v.setUint32(this.len + 4, size, true);
    this.bytes.fill(0, this.len + 8, need);
    write(v, this.len + 8);
    this.len = need;
  }

  text(kind, text) {
    this.raw(kind, new TextEncoder().encode(text));
  }

  /** Appends a record whose body is `bytes`. */
  raw(kind, bytes) {
    this.push(kind, bytes.length, (_, at) => this.bytes.set(bytes, at));
  }

  /** Appends a record of numbers, 32 bits each, texts and bytes, a length
   * before each of the last two. */
  mixed(kind, parts) {
    const bytes = parts.map((part) => (typeof part === 'string' ? new TextEncoder().encode(part) : part));
    const size = bytes.reduce((sum, part) => sum + 4 + (part.length ?? 0), 0);
    this.push(kind, size, (v, at) => {
      for (const part of bytes) {
        v.setUint32(at, part.length ?? part, true);
        at += 4;
        if (!part.length) continue;
        this.bytes.set(part, at);
        at += part.length;
      }
    });
  }

  clear() {
    this.len = 0;
  }
}

/** Reads a frame's output records: `each(kind, view, at, len)`. */
export function readRecords(bytes, each) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  for (let at = 0; at + 8 <= bytes.length;) {
    const kind = v.getUint16(at, true);
    const len = v.getUint32(at + 4, true);
    if (at + 8 + len > bytes.length) throw new Error(fill(WORDS.BAD_FRAME, at));
    each(kind, v, at + 8, len);
    at += 8 + Math.ceil(len / 4) * 4;
  }
}
