// Files to and from the server and the person. Loaded on demand.

/** The exports of the import-free module in `file`; throws `missing`, a
 * sentence, when it cannot be had. */
export async function load(file, missing) {
  const response = await fetch(file);
  if (!response.ok) throw new Error(missing);
  return (await WebAssembly.instantiate(await response.arrayBuffer(), {})).instance.exports;
}

/** What `worker`, one of its own for this `job`, answers. It gets the buffers
 * `moved` themselves, no copies. */
export function ask(job, worker, moved = []) {
  return new Promise((resolve, reject) => {
    worker.onmessage = ({ data }) => (data.error === undefined ? resolve(data) : reject(new Error(data.error)));
    worker.onerror = (e) => reject(new Error(e.message ?? ''));
    worker.postMessage(job, moved);
  }).finally(() => worker.terminate());
}

/** Hands `file` to the browser to save. */
export function download(file) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(file);
  link.download = file.name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

/** Hands `file` to a phone's share sheet, or saves it; false when the sheet
 * was closed without a choice. */
export async function hand(file) {
  const phone = globalThis.matchMedia?.('(pointer: coarse)').matches;
  if (phone && navigator.canShare?.({ files: [file] })) {
    try {
      await navigator.share({ files: [file] });
      return true;
    } catch (error) {
      if (error.name === 'AbortError') return false;
    }
  }
  download(file);
  return true;
}
