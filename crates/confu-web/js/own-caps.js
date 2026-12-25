// A person's own caps for the knobs: a square PNG, or the file another
// player shared, checked, kept by this browser and drawn like ours. Loaded
// on demand (caps.js, and the keys under Settings, Swap knobs).

import { raster, told } from './caps.js';
import { hand } from './files.js';
import { WORDS, fill } from './words.js';

const FORMAT = 'confu.cap-art/1';
const PNG = 'data:image/png;base64,';
const MAX_IMAGE = 180_000;
const MAX_FILE = 250_000;
const MAX_SIDE = 512;
/** The most kept. */
const MOST = 12;
/** The body's share of the picture's side: docs/INSTRUMENTS.md asks for the
 * middle 66%. */
const RADIUS = 0.33;

const refuse = () => {
  throw new Error(WORDS.NOT_CAP);
};
const short = (text, most) => (typeof text === 'string' ? text.trim().slice(0, most) : '');

/** Refuses `art` unless it says it is a square PNG of a size we take. */
function check(art) {
  const v = new DataView(art.buffer, art.byteOffset, art.length);
  if (art.length < 24 || art.length > MAX_IMAGE) refuse();
  if (v.getUint32(0) !== 0x89504e47 || v.getUint32(4) !== 0x0d0a1a0a || v.getUint32(12) !== 0x49484452) refuse();
  const side = v.getUint32(16);
  if (side < 1 || side > MAX_SIDE || side !== v.getUint32(20)) refuse();
  return art;
}

/** The cap in `file`, a PNG or a shared one: `{ name, author, art }`. */
export async function read(file) {
  if (file.size > MAX_FILE) refuse();
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (bytes[0] === 0x89) {
    const name = short(file.name.replace(/\.png$/i, ''), 40);
    return { name: name || refuse(), author: '', art: check(bytes) };
  }
  let shared;
  let art;
  try {
    shared = JSON.parse(new TextDecoder().decode(bytes));
    if (shared.format !== FORMAT || !shared.artwork.startsWith(PNG)) refuse();
    art = Uint8Array.from(atob(shared.artwork.slice(PNG.length)), (c) => c.charCodeAt(0));
  } catch {
    refuse();
  }
  return { name: short(shared.name, 40) || refuse(), author: short(shared.author, 60), art: check(art) };
}

const picture = ({ art }) => PNG + btoa(Array.from(art, (byte) => String.fromCharCode(byte)).join(''));

/** The file that shares `cap`, as `read` takes it. */
export function pack(cap) {
  const { name, author } = cap;
  const text = JSON.stringify({ format: FORMAT, name, author: author || undefined, artwork: picture(cap) });
  const plain = name.replace(/[^\w-]+/g, '-').replace(/^-+|-+$/g, '') || 'knob';
  return new File([text], `${plain}.confu-cap.json`, { type: 'application/json' });
}

/** Runs `ask` on the store of the caps, by their numbers. */
function store(mode, ask, idb = globalThis.indexedDB) {
  return new Promise((resolve, reject) => {
    const asked = idb.open('confu.caps', 1);
    asked.onupgradeneeded = () => asked.result.createObjectStore('caps');
    asked.onerror = () => reject(asked.error);
    asked.onsuccess = () => {
      const db = asked.result;
      const tx = db.transaction('caps', mode);
      const got = ask(tx.objectStore('caps'));
      const end = (settle, value) => {
        db.close();
        settle(value);
      };
      tx.onabort = () => end(reject, tx.error);
      if (mode === 'readonly') got.onsuccess = () => end(resolve, got.result);
      else {
        tx.oncomplete = () => end(resolve);
        tx.commit();
      }
    };
  });
}

/** Every cap kept. */
export const all = (idb) => store('readonly', (caps) => caps.getAll(), idb);

/** Keeps `cap` under a number of its own, which it returns with it: drawn by
 * chance, so that settings from another browser put no other cap on. */
export async function keep(cap, idb) {
  if ((await all(idb)).length >= MOST) throw new Error(WORDS.CAPS_FULL);
  const kept = { ...cap, own: crypto.getRandomValues(new Uint32Array(1))[0] || 1 };
  await store('readwrite', (caps) => caps.put(kept, kept.own), idb);
  return kept;
}

export const forget = (own, idb) => store('readwrite', (caps) => caps.delete(own), idb);

const idOf = (own) => `own-${own}`;
const draw = async (cap) =>
  raster({ id: idOf(cap.own), name: cap.name, own: cap.own, radius: RADIUS * 200 }, [picture(cap)]);

/** Hands `tell` the kept caps among `ids`, or all of them, each once. */
export async function owned(ids, tell) {
  // A browser that keeps nothing has none.
  for (const cap of await all().catch(() => [])) {
    const id = idOf(cap.own);
    if (told.has(id) || !(ids?.includes(id) ?? true)) continue;
    tell(await draw(cap));
    told.add(id);
  }
}

/** Takes the person's `file`, and hands `tell` its cap; what to say of it. */
export async function add(file, tell) {
  const cap = await read(file);
  // One that will not draw is not kept.
  await draw({ ...cap, own: 1 }).catch(refuse);
  const kept = await keep(cap);
  told.add(idOf(kept.own));
  tell({ ...(await draw(kept)), fresh: true });
  return fill(WORDS.CAP_ADDED, cap.name);
}

/** Hands on the cap of number `own`; what to say of it, if it went. */
export async function share(own) {
  const cap = (await all()).find((kept) => kept.own === own);
  return cap && (await hand(pack(cap))) ? fill(WORDS.SONG_SAVED, cap.name) : '';
}
