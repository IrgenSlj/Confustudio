// The song, or a track of it, as a `.confu` file: packs and saves it, and
// opens one, or a song or track file of any earlier version. Loaded on demand.

import { hand, load } from './files.js';
import { framed, unframed } from './songs.js';
import { WORDS } from './words.js';

/** What `call` makes of `bytes` in the song file module `w`; throws the
 * module's own reason. */
function run(w, call, bytes, ...rest) {
  const at = w.file_input(bytes.length);
  if (!at) throw new Error(WORDS.LONG_SONG);
  new Uint8Array(w.memory.buffer, at, bytes.length).set(bytes);
  const n = w[call](...rest);
  const out = new Uint8Array(w.memory.buffer, w.file_output(), Math.abs(n)).slice();
  if (n < 0) throw new Error(new TextDecoder().decode(out));
  return out;
}

const module = () => load('confu_file.wasm', WORDS.NO_SONG_FILES);

/** The file in the interface's record (`wire::output::SAVE_SONG`). */
export async function pack(record, w) {
  const v = new DataView(record.buffer, record.byteOffset, record.byteLength);
  const song = 8 + v.getUint32(4, true);
  const name = new TextDecoder().decode(record.subarray(8, song));
  const bytes = run(w ?? (await module()), 'file_pack', record.subarray(song), v.getUint32(0, true));
  // No type of ours: a phone would not know what to do with it.
  return new File([bytes], name, { type: 'application/octet-stream' });
}

/** What a file holds, as the module numbers it. */
export const WHAT = { SONG: 0, NEWER: 1, TRACK: 2 };

/** Saves the song in the record; its file's name, or nothing when the
 * phone's sheet was closed without a choice. */
export async function save(record) {
  const file = await pack(record);
  return (await hand(file)) ? file.name : undefined;
}

/** What `file`, one the player chose, holds: `{ what, song }`, the song
 * as JSON bytes in the current format. */
export async function open(file, w) {
  const out = run(w ?? (await module()), 'file_open', new Uint8Array(await file.arrayBuffer()));
  return { what: out[0], song: out.subarray(1) };
}

/** `segments` of a journal that an older build kept, oldest first, as this
 * one keeps them. */
export async function upgrade(segments, w) {
  return unframed(run(w ?? (await module()), 'file_upgrade', framed(segments)));
}
