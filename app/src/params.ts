// Param descriptors as exported by `confu descriptors`, and the mapping
// between control travel (0..1) and values. Mirrors confu-sdk's descriptor.rs.

import descriptorsJson from './descriptors.json';

export type Curve = { type: 'linear' } | { type: 'exponential' } | { type: 'fader' } | { type: 'cubic' } | { type: 'stepped'; steps: number };

/** The console fader law, `(travel, dB)` breakpoints: mirrors confu-sdk's FADER_LAW. */
export const FADER_LAW: readonly (readonly [number, number])[] = [
  [0, -60], [0.06, -50], [0.14, -40], [0.24, -30], [0.37, -20], [0.54, -10], [0.75, 0], [1, 12],
];
/** A fader at or below this is off. */
export const FADER_OFF_DB = -60;
const FADER_UNITY = 0.75;

function segment(i: 0 | 1, v: number): number {
  const last = FADER_LAW.length - 2;
  const k = FADER_LAW.slice(1).findIndex((p) => v <= p[i]);
  return k < 0 ? last : k;
}
export function faderDb(travel: number): number {
  const t = Math.min(1, Math.max(0, travel));
  const k = segment(0, t);
  const [x0, y0] = FADER_LAW[k]!, [x1, y1] = FADER_LAW[k + 1]!;
  return y0 + (t - x0) / (x1 - x0) * (y1 - y0);
}
export function faderTravel(db: number): number {
  const d = Math.min(12, Math.max(FADER_OFF_DB, db));
  const k = segment(1, d);
  const [x0, y0] = FADER_LAW[k]!, [x1, y1] = FADER_LAW[k + 1]!;
  return x0 + (d - y0) / (y1 - y0) * (x1 - x0);
}

export interface Param {
  id: string;
  name: string;
  unit: 'none' | 'hz' | 'db' | 'ms' | 'semitones' | 'percent';
  min: number;
  max: number;
  default: number;
  curve: Curve;
  /** Display labels for the positions of a stepped param; empty: numbers. */
  labels: string[];
}

export type Notch = 'events' | 'sound' | 'modulation';

/** How a module appears as a block (ADR 0004). */
export interface Block {
  family: 'sound' | 'time' | 'effect' | 'utility';
  input: Notch | null;
  output: Notch | null;
  /** Big controls, param ids in order. */
  controls: string[];
  pages: { name: string; params: string[] }[];
}

export interface ModuleDescriptor {
  id: string;
  name: string;
  version: number;
  kind: string;
  params: Param[];
  block: Block;
}

export const moduleDescriptors: readonly ModuleDescriptor[] = (descriptorsJson as unknown as { modules: ModuleDescriptor[] }).modules;

export function descriptor(id: string): ModuleDescriptor {
  const d = moduleDescriptors.find((m) => m.id === id);
  if (!d) throw new Error(`unknown module ${id}`);
  return d;
}

/** A block's descriptor. An insert this build doesn't know (a pedal from a
 * newer version, which the Rust document keeps as a pass-through and saves
 * unchanged) gets a stand-in with no params, marked `missing`. */
export function blockDescriptor(id: string): ModuleDescriptor & { missing?: true } {
  return moduleDescriptors.find((m) => m.id === id) ?? {
    id, name: 'Missing pedal', version: 0, kind: 'effect', params: [], missing: true,
    block: { family: 'effect', input: 'sound', output: 'sound', controls: [], pages: [] },
  };
}

export function clamp(p: Param, v: number): number {
  return Number.isNaN(v) ? p.default : Math.min(p.max, Math.max(p.min, v));
}

export function toNormalized(p: Param, value: number): number {
  const v = clamp(p, value);
  const n = p.curve.type === 'exponential' ? Math.log(v / p.min) / Math.log(p.max / p.min)
    : p.curve.type === 'cubic' ? Math.cbrt((v - p.min) / (p.max - p.min))
    : p.curve.type === 'fader' ? (p.unit === 'db' ? faderTravel(v) : v <= 0 ? 0 : faderTravel(20 * Math.log10(v / p.max)) / FADER_UNITY)
      : (v - p.min) / (p.max - p.min);
  return Math.min(1, Math.max(0, n));
}

export function fromNormalized(p: Param, normalized: number): number {
  const n = Math.min(1, Math.max(0, normalized));
  switch (p.curve.type) {
    case 'linear':
      return clamp(p, p.min + n * (p.max - p.min));
    case 'exponential':
      return clamp(p, p.min * Math.pow(p.max / p.min, n));
    case 'cubic':
      return clamp(p, p.min + n * n * n * (p.max - p.min));
    case 'fader': {
      if (p.unit === 'db') return clamp(p, faderDb(n));
      const db = faderDb(n * FADER_UNITY);
      return n <= 0 || db <= FADER_OFF_DB ? 0 : clamp(p, p.max * Math.pow(10, db / 20));
    }
    case 'stepped': {
      const last = Math.max(2, p.curve.steps) - 1;
      return clamp(p, p.min + (Math.round(n * last) / last) * (p.max - p.min));
    }
  }
}

/** Mirrors `confu_sdk::fits`: `lower` can stand directly under `upper`. */
export function fits(upper: ModuleDescriptor, lower: ModuleDescriptor): boolean {
  return upper.block.output !== null && upper.block.output === lower.block.input;
}

export function format(p: Param, v: number): string {
  if (p.curve.type === 'stepped' && p.labels.length > 0) return p.labels[Math.round(v - p.min)] ?? String(v);
  if (p.curve.type === 'stepped' && p.curve.steps === 2) return v >= 0.5 ? 'on' : 'off';
  if (p.curve.type === 'fader') {
    // A fader reads in dB, off at the bottom, whatever it stores.
    const db = p.unit === 'db' ? v : v <= 0 ? -Infinity : 20 * Math.log10(v);
    if (db <= FADER_OFF_DB) return '−∞ dB';
    const r = Math.round(db * 10) / 10;
    return `${r > 0 ? '+' : ''}${r.toFixed(1)} dB`;
  }
  switch (p.unit) {
    case 'hz':
      return v >= 1000 ? `${(v / 1000).toFixed(v >= 10000 ? 1 : 2)} kHz` : `${v.toFixed(0)} Hz`;
    case 'db':
      return `${v > 0 ? '+' : ''}${v.toFixed(1)} dB`;
    case 'ms':
      return v >= 1000 ? `${(v / 1000).toFixed(2)} s` : `${v.toFixed(v < 10 ? 1 : 0)} ms`;
    case 'percent':
      return `${Math.round(v * 100)}%`;
    case 'semitones':
      return `${v.toFixed(2)} st`;
    case 'none':
      return Number.isInteger(v) ? String(v) : v.toFixed(2);
  }
}
