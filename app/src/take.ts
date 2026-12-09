import { pcm24, stereoPcmHeader } from './wav';

/** Stereo frames in one take chunk: about a third of a second at 48 kHz. */
export const TAKE_CHUNK_FRAMES = 16_384;
/** Chunks lent to the audio thread: a few seconds of slack for a busy page. */
export const TAKE_POOL = 8;
/** The longest take, enough for a whole live set. */
export const MAX_TAKE_SECONDS = 2 * 60 * 60;

/** Audio thread to page, over the take's own port. */
export type TakeMessage =
  | { type: 'chunk'; samples: Float32Array<ArrayBuffer>; frames: number }
  | { type: 'bar'; frame: number }
  | { type: 'end'; frames: number; dropped: number };

/**
 * A timed recording on the audio thread. It starts on the next bar line of
 * the engine clock and ends on the bar line that completes the take, when
 * the transport stops, or on `stop`. Samples go out in chunks the page lends
 * and returns, so the audio thread never allocates sample memory; if the page
 * falls behind, frames are counted as dropped instead.
 */
export class TakeRecorder {
  private port: MessagePort | undefined;
  private readonly pool: Float32Array<ArrayBuffer>[] = [];
  private chunk: Float32Array<ArrayBuffer> | undefined;
  private fill = 0;
  private armed = false;
  private barsLeft = 0;
  private frames = 0;
  private dropped = 0;

  get active(): boolean { return this.port !== undefined; }

  start(bars: number, buffers: Float32Array<ArrayBuffer>[], port: MessagePort): void {
    this.stop();
    this.port = port;
    this.pool.length = 0;
    this.pool.push(...buffers);
    port.onmessage = (event: MessageEvent<Float32Array<ArrayBuffer>>) => {
      if (this.port === port) this.pool.push(event.data);
    };
    this.chunk = undefined;
    this.fill = 0;
    this.armed = true;
    this.barsLeft = Math.max(1, Math.floor(bars));
    this.frames = 0;
    this.dropped = 0;
  }

  /** Ends the take now; what was recorded is kept. */
  stop(): void {
    const port = this.port;
    if (!port) return;
    if (this.chunk && this.fill) this.send();
    port.postMessage({ type: 'end', frames: this.frames, dropped: this.dropped } satisfies TakeMessage);
    this.port = undefined;
    this.chunk = undefined;
    this.pool.length = 0;
  }

  /** One rendered block. `barOffset` is the frame of a bar line in it, -1
   * for none, -2 while the transport is stopped. */
  push(left: Float32Array, right: Float32Array, n: number, barOffset: number): void {
    if (!this.port) return;
    if (barOffset === -2) {
      if (!this.armed) this.stop();
      return;
    }
    let from = 0;
    let end = n;
    if (this.armed) {
      if (barOffset < 0) return;
      this.armed = false;
      from = barOffset;
    } else if (barOffset >= 0) {
      if (--this.barsLeft === 0) end = barOffset;
      else this.post({ type: 'bar', frame: this.frames + barOffset });
    }
    this.write(left, right, from, end);
    if (this.barsLeft === 0) this.stop();
  }

  private write(left: Float32Array, right: Float32Array, from: number, end: number): void {
    for (let i = from; i < end; i++) {
      if (!this.chunk) {
        this.chunk = this.pool.pop();
        this.fill = 0;
        if (!this.chunk) {
          this.dropped += end - i;
          this.frames += end - i;
          return;
        }
      }
      this.chunk[2 * this.fill] = left[i]!;
      this.chunk[2 * this.fill + 1] = right[i]!;
      this.frames++;
      if (++this.fill * 2 === this.chunk.length) this.send();
    }
  }

  private send(): void {
    const samples = this.chunk!;
    this.port!.postMessage({ type: 'chunk', samples, frames: this.fill } satisfies TakeMessage, [samples.buffer]);
    this.chunk = undefined;
    this.fill = 0;
  }

  private post(message: TakeMessage): void { this.port!.postMessage(message); }
}

/**
 * Builds a take's WAV on the page, chunk by chunk: each chunk becomes 24-bit
 * PCM in its own Blob part, which the browser may keep out of the JS heap, so
 * a two-hour take never needs one buffer for all of it.
 */
export class TakeWriter {
  private readonly parts: Blob[] = [];
  private readonly bars: number[] = [0];
  private frames = 0;

  push(samples: Float32Array, frames: number): void {
    const bytes = new Uint8Array(frames * 6);
    for (let i = 0; i < 2 * frames; i++) pcm24(bytes, i * 3, samples[i]!);
    this.parts.push(new Blob([bytes]));
    this.frames += frames;
  }

  bar(frame: number): void { this.bars.push(frame); }

  get length(): number { return this.frames; }

  /** The WAV, with a cue at every bar line; undefined if nothing was recorded. */
  finish(rate: number): Blob | undefined {
    if (!this.frames) return undefined;
    const cues = cueChunk(this.bars.filter((frame) => frame < this.frames));
    return new Blob([stereoPcmHeader(this.frames, rate, 24, cues.byteLength), ...this.parts, cues], { type: 'audio/wav' });
  }
}

/** A RIFF `cue ` chunk with one point per frame, or nothing for none. */
export function cueChunk(frames: readonly number[]): ArrayBuffer {
  const cues = new ArrayBuffer(frames.length ? 12 + frames.length * 24 : 0);
  if (!frames.length) return cues;
  const view = new DataView(cues);
  view.setUint32(0, 0x63756520); // 'cue '
  view.setUint32(4, cues.byteLength - 8, true);
  view.setUint32(8, frames.length, true);
  for (const [index, frame] of frames.entries()) {
    const offset = 12 + index * 24;
    view.setUint32(offset, index + 1, true);
    view.setUint32(offset + 4, frame, true);
    view.setUint32(offset + 8, 0x64617461); // 'data'
    view.setUint32(offset + 20, frame, true);
  }
  return cues;
}

/** Bars in the longest take at this tempo (4/4). */
export function maxTakeBars(tempo: number): number {
  return Math.max(1, Math.floor(MAX_TAKE_SECONDS * tempo / 240));
}
