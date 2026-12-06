// Songs and the user's presets in IndexedDB, plus the id of the last open
// song (a preference, in localStorage). Older single-song saves in
// localStorage are imported once.

/** A stored song is untrusted until the document reader validates it. */
export interface SongEntry<T = unknown> {
  id: string;
  name: string;
  updated: number;
  storageRevision?: string;
  song: T;
}

export interface SongSave<T> {
  entry: SongEntry<T> & { storageRevision: string };
  originalId: string;
  previous: SongEntry | undefined;
}

const DB = 'confustudio';
const STORE = 'songs';
export const ASSETS = 'assets';
/** Sound presets: a user library, never part of a song. */
export const PRESETS = 'presets';
const LAST = 'confu.lastSong';
const LEGACY_KEYS = ['confu.song.v2', 'confu.song.v1'];
let connection: Promise<IDBDatabase> | undefined;

function open(): Promise<IDBDatabase> {
  if (connection) return connection;
  const pending = new Promise<IDBDatabase>((resolve, reject) => {
    const req = indexedDB.open(DB, 3);
    req.onupgradeneeded = () => {
      for (const name of [STORE, PRESETS, ASSETS]) {
        if (!req.result.objectStoreNames.contains(name)) req.result.createObjectStore(name, { keyPath: 'id' });
      }
    };
    req.onsuccess = () => {
      const db = req.result;
      const forget = () => {
        if (connection === pending) connection = undefined;
      };
      db.onversionchange = () => {
        forget();
        db.close();
      };
      db.onclose = forget;
      resolve(db);
    };
    req.onerror = () => reject(req.error ?? new Error('IndexedDB unavailable'));
  });
  connection = pending;
  void pending.catch(() => {
    if (connection === pending) connection = undefined;
  });
  return pending;
}

export function run<T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest<T>, store = STORE): Promise<T> {
  return open().then(
    (db) =>
      new Promise<T>((resolve, reject) => {
        const tx = db.transaction(store, mode);
        let req: IDBRequest<T>;
        try {
          req = f(tx.objectStore(store));
        } catch (error) {
          tx.abort();
          reject(error);
          return;
        }
        tx.oncomplete = () => resolve(req.result);
        tx.onabort = () => reject(tx.error ?? new Error('transaction aborted'));
      }),
  );
}

export const listSongs = (): Promise<SongEntry[]> =>
  run('readonly', (s) => s.getAll() as IDBRequest<SongEntry[]>).then((all) => all.sort((a, b) => b.updated - a.updated));

/** Compare and write in the same transaction so tabs cannot overwrite one another.
 * A null revision means a new song. Undefined is an existing pre-revision save. */
export async function putSong<T>(entry: SongEntry<T>, expected: string | null | undefined): Promise<SongSave<T>> {
  const storageRevision = newId();
  const recoveryId = newId();
  let saved: SongSave<T> | undefined;
  let writeError: unknown;
  await run('readwrite', (store) => {
    const read = store.get(entry.id);
    read.onsuccess = () => {
      const current = read.result as SongEntry | undefined;
      const matches = expected === null ? !current : !!current && current.storageRevision === expected;
      const stored = { ...entry, storageRevision };
      try {
        if (matches) store.put(stored);
        else {
          stored.id = recoveryId;
          if (!stored.name.endsWith(' (recovered)')) stored.name += ' (recovered)';
          store.add(stored);
        }
      } catch (error) {
        writeError = error;
        store.transaction.abort();
        return;
      }
      saved = { entry: stored, originalId: entry.id, previous: matches ? undefined : current };
    };
    return read;
  }).catch((error) => { throw writeError ?? error; });
  if (!saved) throw new Error('Song transaction completed without a save');
  return saved;
}

export function newId(): string {
  return crypto.randomUUID();
}

export function lastSongId(): string | null {
  try {
    return localStorage.getItem(LAST);
  } catch {
    return null;
  }
}

export function rememberSong(id: string): void {
  try {
    localStorage.setItem(LAST, id);
  } catch {
    // A preference; fine to lose.
  }
}

/** The songs, importing a legacy localStorage song on first run. */
export async function loadLibrary(): Promise<SongEntry[]> {
  const songs = await listSongs();
  if (songs.length > 0) return songs;
  const legacy = readLegacySong();
  if (!legacy) return [];
  const entry = { id: newId(), name: 'My first song', updated: Date.now(), song: legacy };
  return [(await putSong(entry, null)).entry];
}

function readLegacySong(): unknown {
  for (const key of LEGACY_KEYS) {
    try {
      const text = localStorage.getItem(key);
      if (!text) continue;
      const value = JSON.parse(text) as { version?: unknown } | null;
      if (value && typeof value.version === 'number' && [1, 2, 3, 4].includes(value.version)) {
        return value;
      }
    } catch {
      // A damaged entry does not prevent trying an older key.
    }
  }
  return null;
}
