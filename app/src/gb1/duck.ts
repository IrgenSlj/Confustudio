/** The ducker's curve (`confu.ducker`), mirrored from `ducker.rs` so the
 * pedal draws exactly what the engine plays. */

import { PPQ } from '../clock';

/** Period of each Rate position, in quarter notes. */
export const DUCK_RATES = [0.25, 0.5, 1, 2, 4];

/** Period in quarter notes for a Rate value, rounded as `ducker.rs` does. */
export const duckBeats = (rate: number) => DUCK_RATES[Math.round(Math.max(0, rate)) % DUCK_RATES.length]!;

export interface DuckParams { depth: number; rate: number; attack: number; hold: number; release: number; shape: number; mix: number; source: number }

export interface DuckShape { floor: number; attack: number; hold: number; release: number; k: number }

export function duckShape(p: DuckParams, tempo: number): DuckShape {
  const beats = duckBeats(p.rate);
  const minAttack = 0.001 * tempo / (60 * beats);
  const attack = Math.min(1, Math.max(p.attack, minAttack));
  const hold = Math.min(1, attack + p.hold);
  return { floor: 1 - p.depth * p.mix, attack, hold, release: Math.min(1, hold + p.release), k: Math.pow(8, p.shape) - 1 };
}

/** Gain at a phase in [0, 1) of the period. */
export function duckGain(s: DuckShape, phase: number): number {
  let duck = 0;
  if (phase < s.attack) {
    const t = phase / s.attack;
    duck = t * t * (3 - 2 * t);
  } else if (phase < s.hold) {
    duck = 1;
  } else if (phase < s.release) {
    const t = (phase - s.hold) / (s.release - s.hold);
    duck = 1 - (t * (1 + s.k)) / (1 + s.k * t);
  }
  return 1 - (1 - s.floor) * duck;
}

/** Invert the rational release at its midpoint. A flat trace has no shape information. */
export function shapeAtMidpoint(gain: number, floor: number, previous: number) {
  if (floor >= 1) return previous;
  const recovery = Math.min(8 / 9, Math.max(1 / 9, (gain - floor) / (1 - floor)));
  return Math.log(recovery / (1 - recovery)) / Math.log(8);
}

/** Phase of the period at a transport position in ticks. */
export function duckPhase(tick: number, rate: number): number {
  const period = PPQ * duckBeats(rate);
  return ((tick % period) + period) % period / period;
}
