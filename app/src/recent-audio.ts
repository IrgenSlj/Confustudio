import { stereoPcmHeader } from './wav';

/** Rolling stereo output for the Keep button. Writes run on the audio thread. */
export class RecentAudio {
  private readonly samples: Float32Array<ArrayBuffer>;
  // At 400 BPM, 24 seconds holds 40 bar lines during continuous playback.
  private readonly bars = new Float64Array(64);
  private barCount = 0;
  private totalFrames = 0;
  private write = 0;
  private length = 0;

  constructor(sampleRate: number) {
    // Two 4/4 bars at the document's slowest tempo (20 BPM).
    this.samples = new Float32Array(2 * sampleRate * 24);
  }

  clear() {
    this.write = 0;
    this.length = 0;
    this.totalFrames = 0;
    this.barCount = 0;
  }

  push(left: Float32Array, right: Float32Array, frames: number, barOffset: number) {
    if (barOffset >= 0) this.bars[this.barCount++ % this.bars.length] = this.totalFrames + barOffset;
    this.totalFrames += frames;
    for (let frame = 0; frame < frames; frame++) {
      this.samples[this.write++] = left[frame]!;
      this.samples[this.write++] = right[frame]!;
      if (this.write === this.samples.length) this.write = 0;
    }
    this.length = Math.min(this.length + 2 * frames, this.samples.length);
  }

  range(maxSamples: number): { start: number; length: number; barFrames: number[] } {
    const length = Math.min(this.length, maxSamples);
    const firstFrame = this.totalFrames - length / 2;
    const barFrames: number[] = [];
    for (let i = Math.max(0, this.barCount - this.bars.length); i < this.barCount; i++) {
      const frame = this.bars[i % this.bars.length]!;
      if (frame >= firstFrame) barFrames.push(frame - firstFrame);
    }
    return { start: (this.write - length + this.samples.length) % this.samples.length, length, barFrames };
  }

  /** Copies an interleaved chunk. A running reader must stay ahead of the writer. */
  read(start: number, target: Float32Array, from: number, to: number): void {
    const index = (start + from) % this.samples.length;
    const first = Math.min(to - from, this.samples.length - index);
    target.set(this.samples.subarray(index, index + first), from);
    if (from + first < to) target.set(this.samples.subarray(0, to - from - first), from + first);
  }
}

/** Encode the engine's interleaved stereo output as 16-bit PCM. */
export function stereoWav(samples: Float32Array, rate: number, barFrames: readonly number[]): Blob {
  const buffer = new ArrayBuffer(samples.length * 2);
  const data = new DataView(buffer);
  for (let i = 0; i < samples.length; i++) {
    const sample = Math.max(-1, Math.min(1, samples[i]!));
    data.setInt16(i * 2, Math.round(sample * (sample < 0 ? 32768 : 32767)), true);
  }
  const cues = new ArrayBuffer(barFrames.length ? 12 + barFrames.length * 24 : 0);
  if (barFrames.length) {
    const view = new DataView(cues);
    view.setUint32(0, 0x63756520); // 'cue '
    view.setUint32(4, cues.byteLength - 8, true);
    view.setUint32(8, barFrames.length, true);
    for (const [index, frame] of barFrames.entries()) {
      const offset = 12 + index * 24;
      view.setUint32(offset, index + 1, true);
      view.setUint32(offset + 4, frame, true);
      view.setUint32(offset + 8, 0x64617461); // 'data'
      view.setUint32(offset + 20, frame, true);
    }
  }
  return new Blob([stereoPcmHeader(samples.length / 2, rate, 16, cues.byteLength), buffer, cues], { type: 'audio/wav' });
}
