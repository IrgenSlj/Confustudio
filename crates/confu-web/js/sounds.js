// The recordings that songs play, as this browser keeps them (E2): each once,
// under the digest of its sound, whatever files it came in. A song names its
// sounds by that digest and holds none of them. Loaded on demand.

import { KEY_BYTES, hex, keyOf } from './host.js';

const NAME = 'confu.sounds';
/** Digest of the sound → its canonical bytes; with `PACKED` after it → its
 * key and the bytes a song's file holds it as. */
const PCM = 'pcm';
const PACKED = '.packed';
/** Digest of a file → the digest of its sound and what the file was. */
const FILES = 'files';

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
   * them; none when this browser does not have it. */
  async find(hash) {
    const pcm = await this.get(PCM, (store) => store.get(hash));
    if (!pcm) return undefined;
    const bytes = new Uint8Array(KEY_BYTES + pcm.length);
    bytes.set(hash.match(/../g).map((b) => parseInt(b, 16)));
    bytes.set(pcm, KEY_BYTES);
    return bytes;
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

  /** Keeps the sound of `file`, on the disk before it resolves: its digest,
   * name and size. `decode` makes the importer's bytes, and is not asked for
   * a file this browser has met. */
  async import(file, decode) {
    const digest = hex(new Uint8Array(await crypto.subtle.digest('SHA-256', await file.arrayBuffer())));
    const met = await this.get(FILES, (store) => store.get(digest));
    if (met && (await this.get(PCM, (store) => store.count(met.hash)))) return { ...met, name: file.name };
    const bytes = await decode(file);
    const hash = keyOf(bytes);
    const pcm = bytes.slice(KEY_BYTES);
    const sound = { hash, name: file.name, bytes: pcm.length };
    await this.put(pcm, sound, digest);
    return sound;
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
  async put(pcm, sound, digest) {
    try {
      await this.write(pcm, sound, digest);
    } catch (error) {
      if (error?.name !== 'QuotaExceededError' || sound.hash.endsWith(PACKED) || !(await this.shed())) throw error;
      await this.write(pcm, sound, digest);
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

  write(pcm, sound, digest) {
    return this.change([PCM, FILES], (tx) => {
      tx.objectStore(PCM).put(pcm, sound.hash);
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
