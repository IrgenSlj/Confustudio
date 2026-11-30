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
}

export interface ModuleDescriptor {
  id: string;
  name: string;
  version: number;
  kind: string;
  params: Param[];
}

const modules = (descriptorsJson as unknown as { modules: ModuleDescriptor[] }).modules;

export function descriptor(id: string): ModuleDescriptor {
  const d = modules.find((m) => m.id === id);
  if (!d) throw new Error(`unknown module ${id}`);
  return d;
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

/** Display names for stepped params whose positions have meanings. */
const CHOICES: Record<string, string[]> = {
  waveform: ['saw', 'pulse', 'tri', 'sine'],
  time: ['1/16', '1/8', '3/16', '1/4', '3/8', '1/2'],
};

export function format(p: Param, v: number): string {
  const choices = CHOICES[p.id];
  if (p.curve.type === 'stepped' && choices) return choices[Math.round(v - p.min)] ?? String(v);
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
