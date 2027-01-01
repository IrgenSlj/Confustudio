// The recordings that songs play, as this browser keeps them (E2): each once,
// under the digest of its sound, whatever files it came in. A song names its
// sounds by that digest and holds none of them. Loaded on demand.

import { KEY_BYTES, hex, keyOf } from './host.js';

const NAME = 'confu.sounds';
/** Digest of the sound → its canonical bytes; with `PACKED` after it → its
 * key and the bytes a song's file holds it as, and with `WAVE` → what a
 * player's screen draws of it. A long one has its pages apart (long.js). */
export const PCM = 'pcm';
const PACKED = '.packed';
const WAVE = '.wave';
/** The byte of a wave, and of a card, that names the key it is in
 * (crates/confu-assets/src/wave.rs): 0 in one drawn before keys were told. */
const KEY_AT = 15;
/** Digest of a file → the digest of its sound, its name and size, the `card`
 * a list draws of it and its place `n`, from the first kept; `gone` once it
 * was taken from the list while something played it. */
const FILES = 'files';

/** `name`, with a number before its ending where one of `others` has it. */
function free(name, others) {
  const [, stem, end] = name.match(/^(.*?)(\.[^.]*)?$/s);
  let made = name;
  for (let n = 2; others.some((other) => other.name === made); n++) made = `${stem} ${n}${end ?? ''}`;
  return made;
}

/** Bytes of a header, and whether `pcm` is no more than one, whose recording
 * comes in pages. */
const HEADER_BYTES = 16;
const inPages = (pcm) => pcm[3] === 80;

/** What the sound in `bytes`, its key and canonical PCM, takes when it is
 * whole. */
export function sizeOf(bytes) {
  if (!inPages(bytes.subarray(KEY_BYTES))) return bytes.length - KEY_BYTES;
  const view = new DataView(bytes.buffer, bytes.byteOffset + KEY_BYTES);
  return HEADER_BYTES + 4 * view.getUint32(8, true) * view.getUint32(12, true);
}

/** The recordings of one browser, over `idb`. */
export class Sounds {
  constructor(idb = globalThis.indexedDB) {
    this.idb = idb;
  }

  /** The open database, opened again after another version closed it. */
  db() {
    return (this.opened ??= new Promise((resolve, reject) => {
      const forget = () => (this.opened = undefined);
      const asked = this.idb.open(NAME, 1);
      asked.onupgradeneeded = () => [PCM, FILES].forEach((name) => asked.result.createObjectStore(name));
      asked.onsuccess = () => {
        const db = asked.result;
        db.onclose = forget;
        db.onversionchange = () => {
          forget();
          db.close();
        };
        resolve(db);
      };
      asked.onerror = () => {
        forget();
        reject(asked.error);
      };
    }));
  }

  /** What `ask` requests of store `name`. */
  async get(name, ask) {
    const db = await this.db();
    return new Promise((resolve, reject) => {
      const asked = ask(db.transaction(name).objectStore(name));
      asked.onsuccess = () => resolve(asked.result);
      asked.onerror = () => reject(asked.error);
    });
  }

  /** The digest and canonical bytes of the sound `hash`, as the engine takes
   * them; none when this browser does not have it. Of a long one the header
   * alone: `page` has the rest. */
  async find(hash) {
    let pcm = await this.get(PCM, (store) => store.get(hash));
    if (!pcm) return undefined;
    if (inPages(pcm)) pcm = pcm.subarray(0, HEADER_BYTES);
    const bytes = new Uint8Array(KEY_BYTES + pcm.length);
    bytes.set(hash.match(/../g).map((b) => parseInt(b, 16)));
    bytes.set(pcm, KEY_BYTES);
    return bytes;
  }

  /** The pages of the long recordings (long.js). */
  async pages() {
    const { Pages } = await import('./long.js');
    return (this.long ??= new Pages(this));
  }

  /** Page `n` of the long recording `hash`; none when it is not to be had. */
  async page(hash, n) {
    return (await this.pages()).page(hash, n);
  }

  /** Has a worker (pager.js) make the pages the audio thread asks for on
   * `port`; `lost` when there is no worker. */
  async serve(port, lost, worker = () => new Worker(new URL('./pager.js', import.meta.url), { type: 'module' })) {
    const { met } = await this.pages();
    this.pager ??= worker();
    this.pager.onerror = () => {
      this.pager = undefined;
      lost();
    };
    const files = [...met].flatMap(([hash, { file }]) => (file ? [[hash, file]] : []));
    this.pager.postMessage({ port, files }, [port]);
  }

  /** The key of the sound `hash` and the bytes a song's file holds it as,
   * which `pack` makes of its canonical ones, once; none when this browser
   * does not have it. */
  async packed(hash, pack) {
    const name = hash + PACKED;
    const kept = await this.get(PCM, (store) => store.get(name));
    if (kept) return kept;
    const bytes = await this.find(hash);
    if (!bytes) return undefined;
    const file = pack(bytes.subarray(KEY_BYTES));
    const made = new Uint8Array(KEY_BYTES + file.length);
    made.set(bytes.subarray(0, KEY_BYTES));
    made.set(file, KEY_BYTES);
    // A full disk: it is made again the next time.
    await this.put(made, { hash: name }).catch(() => {});
    return made;
  }

  /** The library: every recording that came as a file, once, the newest
   * first. */
  async list() {
    return (await this.files()).filter(({ gone }) => !gone);
  }

  /** The same with those taken from the list. */
  async files() {
    const all = await this.get(FILES, (store) => store.getAll());
    const once = new Map();
    for (const sound of all.sort((a, b) => (a.n ?? 0) - (b.n ?? 0))) if (!once.has(sound.hash)) once.set(sound.hash, sound);
    return [...once.values()].reverse();
  }

  /** What a player loads of the recording `hash`: its name, its canonical
   * bytes and its wave, which `draw` makes where none is kept; none when this
   * browser does not have it. */
  async take(hash, draw) {
    const [bytes, listed] = [await this.find(hash), await this.files()];
    if (!bytes) return undefined;
    let wave = await this.get(PCM, (store) => store.get(hash + WAVE));
    if (!wave) {
      const drawn = await draw(hash);
      wave = drawn.wave;
      // A full disk: it is made again the next time.
      await this.drawn(hash, drawn).catch(() => {});
    } else if (wave[KEY_AT] === 0 && !inPages(bytes.subarray(KEY_BYTES))) {
      // Its key alone: only the file it came in knew its bars for sure.
      const key = (await draw(hash)).wave[KEY_AT];
      const keyed = (drawn) => drawn && Uint8Array.from(drawn, (byte, i) => (i === KEY_AT ? key : byte));
      wave = keyed(wave);
      await this.told(hash, (sound) => ({ ...sound, card: keyed(sound.card) }), (pcm) => pcm.put(wave, hash + WAVE)).catch(() => {});
    }
    return { name: listed.find((sound) => sound.hash === hash)?.name ?? '', bytes, wave };
  }

  /** Keeps what is drawn of the recording `hash`. */
  async drawn(hash, { wave, card }) {
    await this.told(hash, (sound) => ({ ...sound, card }), (pcm) => pcm.put(wave, hash + WAVE));
  }

  /** Has `make` change what is told of the recording `hash`, away with none,
   * and `more` its sounds. */
  async told(hash, make, more) {
    const [keys, all] = [await this.get(FILES, (store) => store.getAllKeys()), await this.get(FILES, (store) => store.getAll())];
    await this.change([PCM, FILES], (tx) => {
      more?.(tx.objectStore(PCM));
      const files = tx.objectStore(FILES);
      all.forEach((sound, i) => {
        if (sound.hash !== hash) return;
        const made = make(sound);
        if (made) files.put(made, keys[i]);
        else files.delete(keys[i]);
      });
    });
  }

  /** Takes the recording `hash` from the list, and off the disk unless it is
   * `used`. The file it came in stays where it is. */
  async forget(hash, used) {
    if (used) return this.told(hash, (sound) => ({ ...sound, gone: true }));
    const keys = await this.get(PCM, (store) => store.getAllKeys());
    const own = keys.filter((key) => key.split('.')[0] === hash);
    await this.told(hash, () => undefined, (pcm) => own.forEach((key) => pcm.delete(key)));
    this.long?.met.delete(hash);
  }

  /** Lists the recording `hash` again, which its file brought back. */
  back(hash) {
    return this.told(hash, ({ gone, ...sound }) => sound);
  }

  /** Keeps the sound of `file`, on the disk before it resolves: its digest,
   * name and size. `decode` makes the importer's bytes and what is drawn of
   * them, and is not asked for a file this browser has met. A name that
   * another recording has gets a number. */
  async import(file, decode) {
    const digest = hex(new Uint8Array(await crypto.subtle.digest('SHA-256', await file.arrayBuffer())));
    const met = await this.get(FILES, (store) => store.get(digest));
    if (met && (await this.get(PCM, (store) => store.count(met.hash)))) {
      if (met.gone) await this.back(met.hash);
      return { hash: met.hash, name: file.name, bytes: met.bytes };
    }
    const { bytes, wave, card } = await decode(file);
    const hash = keyOf(bytes);
    const pcm = bytes.slice(KEY_BYTES);
    const { name, n } = await this.named(file.name, hash);
    const sound = { hash, name, bytes: pcm.length };
    await this.put(pcm, { ...sound, card, n }, digest, wave);
    return sound;
  }

  /** The name the sound `hash` gets for `name`, and its place in the list. */
  async named(name, hash) {
    const all = await this.files();
    return { name: free(name, all.filter((other) => other.hash !== hash)), n: 1 + (all[0]?.n ?? 0) };
  }

  /** Keeps a sound that came in a song's file: its digest and canonical
   * bytes. On the disk before it resolves, to its digest in letters. */
  async keep(bytes) {
    const hash = keyOf(bytes);
    if (!(await this.get(PCM, (store) => store.count(hash)))) await this.put(bytes.slice(KEY_BYTES), { hash });
    return hash;
  }

  /** Both entries or neither; the sound alone without a file's `digest`.
   * A sound that finds the disk full takes the room of the packed ones,
   * which can be made again; no recording ever makes room for another. */
  put(pcm, sound, digest, wave) {
    const write = () => this.write(pcm, sound, digest, wave);
    return sound.hash.endsWith(PACKED) ? write() : this.roomy(write);
  }

  /** Does `write`, and again without the packed sounds when it found the disk
   * full. */
  async roomy(write) {
    try {
      await write();
    } catch (error) {
      if (error?.name !== 'QuotaExceededError' || !(await this.shed())) throw error;
      await write();
    }
  }

  /** Lets the packed sounds go; whether there were any. */
  async shed() {
    const keys = await this.get(PCM, (store) => store.getAllKeys());
    const packed = keys.filter((key) => key.endsWith(PACKED));
    if (!packed.length) return false;
    await this.change([PCM], (tx) => packed.forEach((key) => tx.objectStore(PCM).delete(key)));
    return true;
  }

  write(pcm, sound, digest, wave) {
    return this.change([PCM, FILES], (tx) => {
      tx.objectStore(PCM).put(pcm, sound.hash);
      if (wave) tx.objectStore(PCM).put(wave, sound.hash + WAVE);
      if (digest) tx.objectStore(FILES).put(sound, digest);
    });
  }

  /** What `make` asks of a transaction over the stores `names`, on the disk
   * before it resolves. */
  async change(names, make) {
    const db = await this.db();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(names, 'readwrite', { durability: 'strict' });
      tx.oncomplete = () => resolve();
      tx.onabort = () => reject(tx.error);
      make(tx);
      tx.commit();
    });
  }
}
