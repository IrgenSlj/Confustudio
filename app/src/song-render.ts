export interface SongRenderRequest {
  engineUrl: string;
  patch: object;
  assets: { hash: string; pcm: Blob }[];
  controls: Uint8Array<ArrayBuffer>;
  musicalFrames: number;
}

export type SongRenderReply =
  | { type: 'progress'; percent: number }
  | { type: 'wav'; blob: Blob }
  | { type: 'error'; message: string };

export function renderSong(request: SongRenderRequest, signal: AbortSignal, progress: (percent: number) => void): Promise<Blob> {
  signal.throwIfAborted();
  const worker = new Worker(new URL('./song-render.worker.ts', import.meta.url), { type: 'module' });
  return new Promise((resolve, reject) => {
    const cleanup = () => {
      worker.terminate();
      signal.removeEventListener('abort', abort);
    };
    const abort = () => {
      cleanup();
      reject(signal.reason);
    };
    worker.onmessage = ({ data }: MessageEvent<SongRenderReply>) => {
      if (data.type === 'progress') {
        progress(data.percent);
        return;
      }
      cleanup();
      if (data.type === 'wav') resolve(data.blob);
      else reject(new Error(data.message));
    };
    worker.onerror = (error) => {
      cleanup();
      reject(new Error(error.message || 'The song render worker stopped'));
    };
    signal.addEventListener('abort', abort);
    try { worker.postMessage(request, [request.controls.buffer]); }
    catch (error) { cleanup(); reject(error); }
  });
}
