import { CHANNEL_VALUES, type BlockSignal } from '../messages';

/** One mixer meter, as positions on the meter scale (0 bottom, 1 full scale). */
export interface Meter {
  level: number;
  hold: number;
  /** Full-scale samples since the tap began; the UI latches its clip light. */
  overs: number;
}

export interface MeterRouting {
  mixer: number;
  bus: number;
  limiter: number;
  voices: readonly { instrument: { id: number }; channel: number }[];
  returns: readonly { send: number }[];
  groups?: readonly { strip: { id: number } }[];
}

const STEPS = 64;

/** Meter scale: 0 to −12 dBFS fills the top 40%, −12 to −30 the next 35%,
 * −30 to −60 the bottom 25%. Detail lives where mixing decisions happen. */
function scale(db: number): number {
  return db >= -12 ? 0.6 + 0.4 * (1 + Math.min(0, db) / 12)
    : db >= -30 ? 0.25 + 0.35 * (1 + (db + 12) / 18)
      : Math.max(0, 0.25 * (1 + (db + 30) / 30));
}

/** Gain to a meter position, in 1/64 steps so a steady signal draws once. */
export function meterPosition(gain: number): number {
  return gain > 0 ? Math.round(scale(20 * Math.log10(gain)) * STEPS) / STEPS : 0;
}

/** Position of −6 dBFS: lights above it switch to the warning colour. */
export const WARN_AT = scale(-6);
/** Position of −18 dBFS, the reference level mark. */
export const REFERENCE_AT = scale(-18);

const meter = (bar: number, hold: number, overs: number): Meter =>
  ({ level: meterPosition(bar), hold: meterPosition(hold), overs });

/** Keys: `track:<instrument>`, `return:<send>`, `group:<strip>`, `master`. */
export function readMeters(signals: readonly BlockSignal[], routing: MeterRouting): Record<string, Meter> {
  const next: Record<string, Meter> = {};
  const channel = (values: Float32Array | undefined, index: number) => values
    ? meter(values[index * CHANNEL_VALUES + 1]!, values[index * CHANNEL_VALUES + 2]!, values[index * CHANNEL_VALUES + 3]!)
    : undefined;
  const groups = new Set(routing.groups?.map((group) => group.strip.id));
  for (const signal of signals) {
    if (signal.block === routing.mixer) {
      for (const voice of routing.voices) {
        const value = channel(signal.channels, voice.channel);
        if (value) next[`track:${voice.instrument.id}`] = value;
      }
    } else if (signal.block === routing.bus) {
      for (const entry of routing.returns) {
        const value = channel(signal.channels, entry.send);
        if (value) next[`return:${entry.send}`] = value;
      }
    } else if (signal.block === routing.limiter) {
      next.master = meter(signal.peak, signal.hold, signal.overs);
    } else if (groups.has(signal.block)) {
      next[`group:${signal.block}`] = meter(signal.peak, signal.hold, signal.overs);
    }
  }
  return next;
}

export function sameMeters(a: Record<string, Meter>, b: Record<string, Meter>): boolean {
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length && keys.every((key) => {
    const x = a[key]!, y = b[key];
    return y !== undefined && x.level === y.level && x.hold === y.hold && x.overs === y.overs;
  });
}

/** What a light ladder draws: bar and hold positions, and the latched clip light. */
export interface MeterView {
  level: number;
  hold: number;
  clip: boolean;
}

/** Lights a ladder of `count` level lights (top first) for a meter view. */
export function ladder(view: MeterView, count: number): { on: boolean; warn: boolean; reference: boolean }[] {
  const holdAt = Math.floor(view.hold * count + 1e-6);
  const reference = Math.round(REFERENCE_AT * count);
  return Array.from({ length: count }, (_, i) => {
    const k = count - i;
    return { on: view.level * count >= k - 1e-6 || k === holdAt, warn: k / count > WARN_AT, reference: k === reference };
  });
}
