// Asks the importer about recordings, beside the frames. Loaded on demand.

import { ask } from './files.js';
import { ROOM } from './host.js';

const start = () => new Worker(new URL('./importer.js', import.meta.url), { type: 'module' });

/** The key of the WAV `file` followed by its canonical PCM, if it is no
 * longer than this device takes. */
export const decodeTake = async (file, worker = start()) => (await ask({ file, room: ROOM }, worker)).bytes;

/** The study of the recording `hash` in this browser, for the screen; none
 * when it does not have it. */
export const studyTake = async (hash, worker = start()) => (await ask({ hash }, worker)).bytes;
