// Param descriptors as exported by `confu descriptors`, and the mapping
// between control travel (0..1) and values. Mirrors confu-sdk's descriptor.rs.

import descriptorsJson from './descriptors.json';

export type Curve = { type: 'linear' } | { type: 'exponential' } | { type: 'stepped'; steps: number };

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
  const n = p.curve.type === 'exponential' ? Math.log(v / p.min) / Math.log(p.max / p.min) : (v - p.min) / (p.max - p.min);
  return Math.min(1, Math.max(0, n));
}

export function fromNormalized(p: Param, normalized: number): number {
  const n = Math.min(1, Math.max(0, normalized));
  switch (p.curve.type) {
    case 'linear':
      return clamp(p, p.min + n * (p.max - p.min));
    case 'exponential':
      return clamp(p, p.min * Math.pow(p.max / p.min, n));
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
