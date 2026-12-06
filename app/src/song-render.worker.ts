import { Encoder } from './protocol';
import { applySamplePage, sendSample, type SampleExports } from './sample-transfer';
import { MAX_SONG_WAV_SECONDS, SONG_WAV_RATE, SONG_WAV_TAIL_SECONDS, stereoPcmHeader } from './wav';
import type { SongRenderReply, SongRenderRequest } from './song-render';

interface EngineExports extends SampleExports {
  memory: WebAssembly.Memory;
  confu_create(rate: number, block: number): number;
  confu_destroy(engine: number): void;
  confu_buffer(engine: number, length: number): number;
  confu_load_patch(engine: number, length: number): number;
  confu_apply(engine: number, length: number): number;
  confu_process(engine: number, frames: number): number;
  confu_output_ptr(engine: number, channel: number): number;
}

const BLOCK = 128;
const CHUNK_FRAMES = BLOCK * 128;

function pcm24(bytes: Uint8Array, offset: number, sample: number) {
  const value = Math.max(-8388608, Math.min(8388607, Math.round(sample * 8388608)));
  bytes[offset] = value;
  bytes[offset + 1] = value >> 8;
  bytes[offset + 2] = value >> 16;
}

async function render({ engineUrl, patch, assets, controls, musicalFrames }: SongRenderRequest, send: (reply: SongRenderReply) => void) {
  const frames = musicalFrames + SONG_WAV_RATE * SONG_WAV_TAIL_SECONDS;
  if (!Number.isSafeInteger(frames) || musicalFrames <= 0 || frames > SONG_WAV_RATE * MAX_SONG_WAV_SECONDS) {
    throw new Error('WAV export supports up to ten minutes including the effect tail');
  }
  const response = await fetch(engineUrl);
  if (!response.ok) throw new Error(`Audio engine HTTP ${response.status}`);
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {});
  const x = instance.exports as unknown as EngineExports;
  const engine = x.confu_create(SONG_WAV_RATE, BLOCK);
  const put = (bytes: Uint8Array) => {
    const ptr = x.confu_buffer(engine, bytes.length);
    new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
    return bytes.length;
  };
  const apply = (bytes: Uint8Array) => {
    if (x.confu_apply(engine, put(bytes)) === 0xffffffff) throw new Error('Invalid song render controls');
  };
  try {
    if (x.confu_load_patch(engine, put(new TextEncoder().encode(JSON.stringify(patch)))) !== 0) {
      throw new Error('The song patch could not be loaded for WAV export');
    }
    for (const { hash, pcm } of assets) await sendSample(hash, pcm, (page) => applySamplePage(x, engine, page, put));
    apply(controls);
    const stop = new Encoder().stop().take();
    const left = new Float32Array(x.memory.buffer, x.confu_output_ptr(engine, 0), BLOCK);
    const right = new Float32Array(x.memory.buffer, x.confu_output_ptr(engine, 1), BLOCK);
    const parts: BlobPart[] = [stereoPcmHeader(frames, SONG_WAV_RATE, 24)];
    let rendered = 0;
    let percent = 0;
    while (rendered < frames) {
      const end = Math.min(rendered + CHUNK_FRAMES, frames);
      const chunk = new Uint8Array(6 * (end - rendered));
      let offset = 0;
      while (rendered < end) {
        if (rendered === musicalFrames) apply(stop);
        const remaining = rendered < musicalFrames ? musicalFrames - rendered : frames - rendered;
        const n = Math.min(BLOCK, end - rendered, remaining);
        if (x.confu_process(engine, n) !== n) throw new Error('The audio engine stopped rendering');
        for (let i = 0; i < n; i++) {
          pcm24(chunk, offset, left[i]!);
          pcm24(chunk, offset + 3, right[i]!);
          offset += 6;
        }
        rendered += n;
      }
      parts.push(new Blob([chunk]));
      const next = Math.floor(rendered * 100 / frames);
      if (next !== percent) {
        percent = next;
        send({ type: 'progress', percent });
      }
    }
    send({ type: 'wav', blob: new Blob(parts, { type: 'audio/wav' }) });
  } finally { x.confu_destroy(engine); }
}

self.onmessage = ({ data }: MessageEvent<SongRenderRequest>) => {
  const send = (reply: SongRenderReply) => self.postMessage(reply);
  void render(data, send).catch((error: unknown) => send({
    type: 'error', message: error instanceof Error ? error.message : String(error),
  }));
};
