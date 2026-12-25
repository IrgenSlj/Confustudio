// The song as a sound file: starts its render, stops it, and hands the
// file on. Loaded on demand.

import { hand } from './files.js';

/** The record the interface wrote (`App::export_job`), read apart. */
export function read(bytes) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const [play, tail, rate] = [0, 4, 8].map((at) => v.getUint32(at, true));
  let at = 12;
  const [name, start, stop, patch] = Array.from({ length: 4 }, () => {
    const from = at + 4;
    at = from + v.getUint32(at, true);
    return bytes.slice(from, at);
  });
  const job = { play, tail, rate, start, stop, patch, name: new TextDecoder().decode(name) };
  // An export of the stems lists them last.
  return at < bytes.length ? { ...job, stems: bytes.slice(at) } : job;
}

/** The file of the export `bytes`, for the page's own use. */
export const rendered = (bytes, options) =>
  new Promise((resolve, reject) => {
    const sound = new Export(bytes, {
      ...options,
      onstate: (state) => state === 2 && resolve(sound.file),
      onerror: (why) => reject(new Error(why)),
    });
  });

/** One export. `onstate` hears `(state, percent)` as the interface takes
 * them: 0 for none, 1 while it renders, 2 once it can be saved. */
export class Export {
  constructor(bytes, { onstate, onerror, worker = () => new Worker(new URL('./render.js', import.meta.url), { type: 'module' }) }) {
    const { name, ...job } = read(bytes);
    this.name = name;
    this.onstate = onstate;
    this.worker = worker();
    this.worker.onmessage = ({ data }) => {
      if (data.percent !== undefined) return onstate(1, data.percent);
      this.stop();
      if (data.wav) {
        this.file = new File([data.wav], name, { type: data.wav.type });
        return onstate(2, 100);
      }
      onstate(0, 0);
      return onerror(data.error);
    };
    this.worker.onerror = (e) => {
      this.stop();
      onstate(0, 0);
      onerror(e.message ?? '');
    };
    this.worker.postMessage(job);
  }

  /** Ends the render at once, wherever it is. */
  stop() {
    this.worker?.terminate();
    this.worker = undefined;
  }

  /** Hands the file to the phone's share sheet, or saves it. It stays
   * ready when the sheet was closed without a choice. */
  async save() {
    if (await hand(this.file)) this.onstate(0, 0);
  }
}
