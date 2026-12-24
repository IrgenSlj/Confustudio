// Asks the importer about recordings, beside the frames. Loaded on demand.

import { ROOM } from './host.js';

const start = () => new Worker(new URL('./importer.js', import.meta.url), { type: 'module' });

/** What a worker of its own answers to `job`. */
function ask(job, worker) {
  return new Promise((resolve, reject) => {
    worker.onmessage = ({ data }) => (data.error === undefined ? resolve(data.bytes) : reject(new Error(data.error)));
    worker.onerror = (e) => reject(new Error(e.message ?? ''));
    worker.postMessage(job);
  }).finally(() => worker.terminate());
}

/** The key of the WAV `file` followed by its canonical PCM, if it is no
 * longer than this device takes. */
export const decodeTake = (file, worker = start()) => ask({ file, room: ROOM }, worker);

/** The study of the recording `hash` in this browser, for the screen; none
 * when it does not have it. */
export const studyTake = (hash, worker = start()) => ask({ hash }, worker);
