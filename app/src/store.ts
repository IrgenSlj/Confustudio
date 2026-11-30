// Songs in IndexedDB, plus the id of the last open song (a preference, in
// localStorage). Older single-song saves in localStorage are imported once.

import { loadLegacySong, type Song } from './song';

export interface SongEntry {
  id: string;
  name: string;
  updated: number;
  song: Song;
}

const DB = 'confustudio';
const STORE = 'songs';
const LAST = 'confu.lastSong';

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE, { keyPath: 'id' });
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error('IndexedDB unavailable'));
  });
}

function run<T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  return open().then(
    (db) =>
      new Promise<T>((resolve, reject) => {
        const tx = db.transaction(STORE, mode);
        const req = f(tx.objectStore(STORE));
        tx.oncomplete = () => {
          db.close();
          resolve(req.result);
        };
        tx.onerror = () => reject(tx.error ?? new Error('transaction failed'));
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
  const legacy = loadLegacySong();
  if (!legacy) return [];
  const entry = { id: newId(), name: 'My first song', updated: Date.now(), song: legacy };
  await putSong(entry);
  return [entry];
}
