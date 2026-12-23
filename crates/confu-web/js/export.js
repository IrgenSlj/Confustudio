// The song as a sound file: starts its render, stops it, and hands the
// file on. Loaded on demand.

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
  return { play, tail, rate, start, stop, patch, name: new TextDecoder().decode(name) };
}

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
        this.file = new File([data.wav], name, { type: 'audio/wav' });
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
    const phone = globalThis.matchMedia?.('(pointer: coarse)').matches;
    if (phone && navigator.canShare?.({ files: [this.file] })) {
      try {
        await navigator.share({ files: [this.file] });
      } catch (error) {
        if (error.name === 'AbortError') return;
        this.download();
      }
    } else {
      this.download();
    }
    this.onstate(0, 0);
  }

  download() {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(this.file);
    link.download = this.name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
  }
}
