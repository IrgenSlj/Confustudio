import type { Telemetry } from './messages';

type AudioClock = Pick<AudioContext, 'currentTime' | 'state' | 'baseLatency'>
  & Partial<Pick<AudioContext, 'getOutputTimestamp' | 'outputLatency'>>;

/** AudioContext time at the output device, estimated when no timestamp is available. */
function outputTime(clock: AudioClock, now: number): number {
  const timestamp = clock.getOutputTimestamp?.();
  const contextTime = timestamp?.contextTime;
  const performanceTime = timestamp?.performanceTime;
  if (contextTime !== undefined && Number.isFinite(contextTime) &&
      performanceTime !== undefined && Number.isFinite(performanceTime) &&
      (contextTime > 0 || performanceTime > 0)) {
    return Math.min(clock.currentTime, contextTime + (now - performanceTime) / 1000);
  }
  return clock.currentTime - (clock.baseLatency || 0) - (clock.outputLatency || 0);
}

// Bound the queue if an output device stalls or a tab stops drawing frames.
const MAX_SAMPLES = 128;
const MAX_PULSE_AGE = 0.08;

/** Releases render telemetry when its quantum reaches the output device. */
export class OutputTelemetry {
  private readonly pending: Telemetry[] = [];

  push(sample: Telemetry): void {
    if (this.pending.length === MAX_SAMPLES) this.pending.shift();
    this.pending.push(sample);
  }

  clear(): void {
    this.pending.length = 0;
  }

  read(clock: AudioClock, now: number): Telemetry | undefined {
    if (!this.pending.length || clock.state !== 'running') return;
    const time = outputTime(clock, now);
    let latest: Telemetry | undefined;
    let notes: Set<number> | undefined;
    while (this.pending[0] && this.pending[0].renderTime <= time) {
      latest = this.pending.shift()!;
      if (latest.noteOns.length && time - latest.renderTime <= MAX_PULSE_AGE) {
        notes ??= new Set<number>();
        for (const note of latest.noteOns) notes.add(note);
      }
    }
    if (latest) return { ...latest, noteOns: latest.playing && notes ? [...notes] : [] };
  }
}
