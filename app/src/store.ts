// Songs and the user's presets in IndexedDB, plus the id of the last open
// song (a preference, in localStorage). Older single-song saves in
// localStorage are imported once.

/** A stored song is untrusted until the document reader validates it. */
export interface SongEntry<T = unknown> {
  id: string;
  name: string;
  updated: number;
  song: T;
}

const DB = 'confustudio';
const STORE = 'songs';
/** Sound presets: a user library, never part of a song. */
export const PRESETS = 'presets';
const LAST = 'confu.lastSong';
const LEGACY_KEYS = ['confu.song.v2', 'confu.song.v1'];

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 2);
    req.onupgradeneeded = () => {
      for (const name of [STORE, PRESETS]) {
        if (!req.result.objectStoreNames.contains(name)) req.result.createObjectStore(name, { keyPath: 'id' });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error('IndexedDB unavailable'));
  });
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
          db.close();
          reject(error);
          return;
        }
        tx.oncomplete = () => {
          db.close();
          resolve(req.result);
        };
        tx.onabort = () => {
          db.close();
          reject(tx.error ?? new Error('transaction aborted'));
        };
      }),
  );
}

export const listSongs = (): Promise<SongEntry[]> =>
  run('readonly', (s) => s.getAll() as IDBRequest<SongEntry[]>).then((all) => all.sort((a, b) => b.updated - a.updated));

export const putSong = (e: SongEntry): Promise<unknown> => run('readwrite', (s) => s.put(e));

export const deleteSong = (id: string): Promise<unknown> => run('readwrite', (s) => s.delete(id));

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
  await putSong(entry);
  return [entry];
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
