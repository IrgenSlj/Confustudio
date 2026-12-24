// The song, or a track of it, as a `.confu` file: packs and saves it, and
// opens one, or a song or track file of any earlier version. Loaded on demand.

import { ask, hand, load } from './files.js';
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

/** The file in the interface's record (`wire::output::SAVE_SONG`), and how
 * many of the song's recordings `sounds` did not have: `{ file, lacks }`. A
 * recording at a time is in memory. */
export async function pack(record, sounds, w) {
  const v = new DataView(record.buffer, record.byteOffset, record.byteLength);
  const song = 8 + v.getUint32(4, true);
  const name = new TextDecoder().decode(record.subarray(8, song));
  const json = record.subarray(song);
  w ??= await module();
  const parts = [run(w, 'file_pack', json, v.getUint32(0, true))];
  let lacks = 0;
  const { recordings = [] } = JSON.parse(new TextDecoder().decode(json));
  for (const hash of new Set(recordings.map((r) => r.hash))) {
    const packed = await sounds.packed(hash, (pcm) => run(w, 'file_packed', pcm));
    if (packed) parts.push(new Blob([run(w, 'file_add', packed)]));
    else lacks += 1;
  }
  parts.push(run(w, 'file_end', new Uint8Array()));
  // No type of ours: a phone would not know what to do with it.
  return { file: new File(parts, name, { type: 'application/octet-stream' }), lacks };
}

/** What a file holds, as the module numbers it. */
export const WHAT = { SONG: 0, NEWER: 1, TRACK: 2 };

const start = () => new Worker(new URL('./packer.js', import.meta.url), { type: 'module' });

/** Saves the song in the record: `{ name, lacks }`, or nothing when the
 * phone's sheet was closed without a choice. Packed in a worker of its own,
 * so that long recordings hold no frame. */
export async function save(record, worker = start()) {
  const { file, lacks } = await ask(record, worker);
  return (await hand(file)) ? { name: file.name, lacks } : undefined;
}

/** What `file`, one the player chose, holds: `{ what, song }`, the song
 * as JSON bytes in the current format. Each recording it carries goes to
 * `keep` first, as its key and canonical bytes. */
export async function open(file, keep, w) {
  w ??= await module();
  const out = run(w, 'file_open', new Uint8Array(await file.arrayBuffer()));
  const next = () => run(w, 'file_sound', new Uint8Array());
  for (let sound = next(); sound.length; sound = next()) await keep(sound);
  return { what: out[0], song: out.subarray(1) };
}

/** What `file` holds, as [`open`] says it: `{ what, song, sounds }`. Read in
 * a worker of its own, which keeps the recordings: `sounds` are their
 * digests. */
export const read = (file, worker = start()) => ask(file, worker);

/** `segments` of a journal that an older build kept, oldest first, as this
 * one keeps them. */
export async function upgrade(segments, w) {
  return unframed(run(w ?? (await module()), 'file_upgrade', framed(segments)));
}
