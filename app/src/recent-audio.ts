import { stereoPcmHeader } from './wav';

/** Rolling stereo output for the Keep button. Writes run on the audio thread. */
export class RecentAudio {
  private readonly samples: Float32Array<ArrayBuffer>;
  private write = 0;
  private length = 0;

  constructor(sampleRate: number) {
    // Two 4/4 bars at the document's slowest tempo (20 BPM).
    this.samples = new Float32Array(2 * sampleRate * 24);
  }

  clear() {
    this.write = 0;
    this.length = 0;
  }

  push(left: Float32Array, right: Float32Array, frames: number) {
    for (let frame = 0; frame < frames; frame++) {
      this.samples[this.write++] = left[frame]!;
      this.samples[this.write++] = right[frame]!;
      if (this.write === this.samples.length) this.write = 0;
    }
    this.length = Math.min(this.length + 2 * frames, this.samples.length);
  }

  range(maxSamples: number): { start: number; length: number } {
    const length = Math.min(this.length, maxSamples);
    return { start: (this.write - length + this.samples.length) % this.samples.length, length };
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
export function stereoWav(samples: Float32Array, rate: number): Blob {
  const buffer = new ArrayBuffer(samples.length * 2);
  const data = new DataView(buffer);
  for (let i = 0; i < samples.length; i++) {
    const sample = Math.max(-1, Math.min(1, samples[i]!));
    data.setInt16(i * 2, Math.round(sample * (sample < 0 ? 32768 : 32767)), true);
  }
  return new Blob([stereoPcmHeader(samples.length / 2, rate, 16), buffer], { type: 'audio/wav' });
}
