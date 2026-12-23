// The song as this browser keeps it (C10, H5): the segments of its journal,
// which the interface gives out, in a database of its own; and the one tab
// that writes them. Nothing stored is ever written over: a tab that takes the
// song starts a segment after the newest, and a tab that lost it finds the
// newest is not its own.

const NAME = 'confu.studio';
const STORE = 'journal';
/** The segments kept: the newest and nine backups. */
const RING = 10;
/** How long the tab that has the song may take to hand it over, and how long
 * after a failed write the next one is tried, in milliseconds. */
const YIELDS = 1_000;
const AGAIN = 5_000;

/** The database: bytes under `[segment, part]`, part 0 a segment's first. */
export class Shelf {
  /** The open database, opened again after another version closed it. */
  db() {
    return (this.opened ??= new Promise((resolve, reject) => {
      const forget = () => (this.opened = undefined);
      const asked = indexedDB.open(NAME, 1);
      asked.onupgradeneeded = () => asked.result.createObjectStore(STORE);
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

  /** Runs `work` on the store in one transaction, all of it or nothing. A
   * write is asked for whole and at once: the page may be on its way out. */
  async run(mode, durability, work) {
    const db = await this.db();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(STORE, mode, { durability });
      let out;
      tx.oncomplete = () => resolve(out);
      tx.onabort = () => reject(tx.error);
      work(tx.objectStore(STORE), (value) => (out = value));
      if (mode === 'readwrite') tx.commit();
    });
  }

  /** The newest segment's number, 0 for none, and the bytes of the newest
   * two, oldest first. */
  read() {
    return this.run('readonly', 'default', (store, done) => {
      done({ newest: 0, segments: [] });
      store.openKeyCursor(null, 'prev').onsuccess = ({ target }) => {
        if (!target.result) return;
        const newest = target.result.key[0];
        const range = IDBKeyRange.bound([newest - 1], [newest, []]);
        const keys = store.getAllKeys(range);
        store.getAll(range).onsuccess = (e) => {
          const parts = new Map();
          e.target.result.forEach((bytes, i) => {
            const [segment] = keys.result[i];
            parts.set(segment, [...(parts.get(segment) ?? []), bytes]);
          });
          done({ newest, segments: [...parts.values()].map(joined) });
        };
      };
    });
  }

  /** The bytes of segment `n`, none when there is none. */
  segment(n) {
    return this.run('readonly', 'default', (store, done) => {
      store.getAll(IDBKeyRange.bound([n], [n, []])).onsuccess = ({ target }) => done(joined(target.result));
    });
  }

  /** Starts segment `n` with `bytes`, on the disk before it resolves, and
   * drops the oldest beyond the ring. Refused when there is one. */
  async start(n, bytes) {
    try {
      await this.run('readwrite', 'strict', (store) => {
        store.add(bytes, [n, 0]);
        store.delete(IDBKeyRange.upperBound([n - RING, []]));
      });
    } catch (error) {
      throw error?.name === 'ConstraintError' ? new Taken() : error;
    }
  }

  /** Drops every segment before `n`. */
  trim(n) {
    return this.run('readwrite', 'strict', (store) => store.delete(IDBKeyRange.upperBound([n])));
  }

  /** Writes part `part` of segment `n`. */
  append(n, part, bytes) {
    return this.run('readwrite', 'relaxed', (store) => store.put(bytes, [n, part]));
  }
}

/** Another tab wrote a segment since. */
export class Taken extends Error {}

/** The song is a newer build's. */
export class Newer extends Error {}

/** `parts` as one array. */
export function joined(parts) {
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const part of parts) {
    all.set(part, at);
    at += part.length;
  }
  return all;
}

/** This tab's hold on the song. `onlost` when another tab takes it, `onfree`
 * when that one is gone, `onfail` with an error, once, when storing fails and
 * `onretry` when it is time to hand over the whole song again. */
export class Songs {
  constructor({ shelf = new Shelf(), locks = navigator.locks, onlost, onfree, onfail, onretry }) {
    Object.assign(this, { shelf, locks, onlost, onfree, onfail, onretry });
    this.segment = 0;
    this.part = 0;
    this.queue = [];
  }

  /** Takes the song from whichever tab has it, then reads what is stored: the
   * segments, oldest first. */
  async open() {
    if (this.locks) await this.claim();
    else this.mine = true;
    const { newest, segments } = await this.shelf.read();
    this.segment = newest;
    return segments;
  }

  /** Opens in `module` the song in `segments`, which `open` gave, or else the
   * newest kept one that opens. `spoilt` is then what was stepped over, for
   * the person to save: it stays in the ring until newer ones push it out.
   * Throws when none opens, and for a newer build's song. */
  async reopen(module, segments) {
    if (!segments.length) return { opened: false };
    let reason;
    const tried = (bytes) => {
      try {
        return module.reopen(bytes);
      } catch (error) {
        if (error instanceof Newer) throw error;
        reason ??= error;
        return false;
      }
    };
    if (tried(segments)) return { opened: true };
    for (let n = this.segment; n > Math.max(0, this.segment - RING); n--) {
      const bytes = await this.shelf.segment(n);
      if (!bytes.length || !tried([bytes])) continue;
      return { opened: true, spoilt: n < this.segment ? segments.at(-1) : undefined };
    }
    if (reason) throw reason;
    return { opened: false };
  }

  async claim() {
    this.channel = new BroadcastChannel(NAME);
    this.mine = await this.hold({ ifAvailable: true });
    if (!this.mine) {
      this.channel.postMessage('yield');
      // A tab the system froze cannot answer.
      this.mine = await this.hold({ signal: AbortSignal.timeout(YIELDS) }).catch(() => this.hold({ steal: true }));
    }
    this.channel.onmessage = () => this.yield();
  }

  /** Whether this tab got the lock, which it then holds until `free` runs. */
  hold(options) {
    return new Promise((got, refused) => {
      this.locks
        .request(NAME, options, (lock) => {
          got(Boolean(lock));
          return lock && new Promise((free) => (this.free = free));
        })
        // Refused, or stolen later: then `refused` says nothing any more.
        .catch((error) => {
          refused(error);
          if (this.mine) this.lose();
        });
    });
  }

  /** Another tab asks for the song: it gets it once all is written. */
  async yield() {
    if (!this.mine) return;
    await this.writing;
    const free = this.free;
    this.lose();
    free();
  }

  lose() {
    if (!this.mine) return;
    this.mine = false;
    this.lost = true;
    this.queue = [];
    clearTimeout(this.timer);
    this.onlost?.();
    // Granted when every tab before this one is gone.
    this.locks?.request(NAME, () => this.onfree?.());
  }

  /** Starts a segment with `bytes`. */
  start(bytes) {
    this.failed = false;
    this.write({ first: true, bytes });
  }

  /** Appends `bytes` to the newest segment. */
  append(bytes) {
    this.write({ first: false, bytes });
  }

  write(entry) {
    // After a failure only the whole song makes sense again.
    if (this.lost || this.failed) return;
    this.queue.push(entry);
    this.writing ??= this.drain().finally(() => (this.writing = undefined));
  }

  /** Writes the queue in order, what came meanwhile in one go: a segment
   * goes in with the edit that began it, or not at all. */
  async drain() {
    // The frame that began it hands over the rest of its bytes first.
    await undefined;
    while (this.queue.length) {
      const [{ first }] = this.queue;
      const next = this.queue.findIndex((e, i) => i > 0 && e.first);
      const bytes = joined(this.queue.splice(0, next < 0 ? this.queue.length : next).map((e) => e.bytes));
      try {
        if (first) {
          // A full disk: the song takes its older backups' room.
          if (this.told) await this.shelf.trim(this.segment);
          await this.shelf.start(this.segment + 1, bytes);
          this.segment += 1;
          this.part = 0;
          this.told = false;
        } else {
          await this.shelf.append(this.segment, this.part + 1, bytes);
          this.part += 1;
        }
      } catch (error) {
        if (error instanceof Taken) return this.lose();
        this.fail(error);
      }
    }
  }

  /** Whether the song is stored, once what is on its way has been written. */
  async kept() {
    // The frame that asks may hand over an edit first.
    await undefined;
    await this.writing;
    return Boolean(this.mine && !this.told);
  }

  fail(error) {
    this.failed = true;
    this.queue = [];
    if (!this.told) this.onfail?.(error);
    this.told = true;
    this.timer = setTimeout(() => this.onretry?.(), AGAIN);
  }
}
