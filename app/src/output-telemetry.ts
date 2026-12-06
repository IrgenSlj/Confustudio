import type { Telemetry } from './messages';

type AudioClock = Pick<AudioContext, 'currentTime' | 'state' | 'baseLatency'>
  & Partial<Pick<AudioContext, 'getOutputTimestamp' | 'outputLatency'>>;

/** AudioContext time at the output device, estimated when no timestamp is available. */
function outputTime(clock: AudioClock, now: number, timestamp = now): number {
  const anchor = clock.getOutputTimestamp?.();
  const contextTime = anchor?.contextTime;
  const performanceTime = anchor?.performanceTime;
  if (contextTime !== undefined && Number.isFinite(contextTime) &&
      performanceTime !== undefined && Number.isFinite(performanceTime) &&
      (contextTime > 0 || performanceTime > 0)) {
    return Math.min(clock.currentTime, contextTime + (timestamp - performanceTime) / 1000);
  }
  return clock.currentTime - (clock.baseLatency || 0) - (clock.outputLatency || 0) - (now - timestamp) / 1000;
}

/** Map a DOM event timestamp (pointer, key, MIDI) to the audible sample. */
export function inputOutputTime(clock: AudioClock, timestamp: number, now: number): number | undefined {
  if (clock.state !== 'running' || !Number.isFinite(timestamp) || timestamp <= 0 || timestamp > now) return;
  const time = outputTime(clock, now, timestamp);
  if (Number.isFinite(time) && time >= 0) return time;
}

// Bound the queue if an output device stalls or a tab stops drawing frames.
const MAX_SAMPLES = 128;
const MAX_PULSE_AGE = 0.08;
// No real output path is later than this. A device clock that trails the
// engine by more (Safari "interrupted", headless WebKit, a stalled
// timestamp) must not freeze the playhead.
const MAX_LATENCY = 0.25;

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
    const newest = this.pending.at(-1)?.renderTime;
    if (newest === undefined) return;
    // Without a running device clock, follow the engine's own clock.
    const time = clock.state === 'running'
      ? Math.max(outputTime(clock, now), newest - MAX_LATENCY)
      : Infinity;
    // Pulses older than this were missed, not late; without a device clock
    // the engine's newest quantum is "now".
    const pulseNow = Math.min(time, newest);
    let latest: Telemetry | undefined;
    let notes: Set<number> | undefined;
    let signals: Telemetry['signals'] = [];
    while (this.pending[0] && this.pending[0].renderTime <= time) {
      latest = this.pending.shift()!;
      if (latest.signals.length) signals = latest.signals;
      if (latest.noteOns.length && pulseNow - latest.renderTime <= MAX_PULSE_AGE) {
        notes ??= new Set<number>();
        for (const note of latest.noteOns) notes.add(note);
      }
    }
    if (latest) return { ...latest, signals, noteOns: latest.playing && notes ? [...notes] : [] };
  }
}
