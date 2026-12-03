// Sound presets: a module's param values under a name. A user library kept
// in IndexedDB (never in a song), plus the factory set shipped in
// `presets/factory.json`. Applying a preset is one undoable batch of Rust
// `setParam` commands, so the document still validates every value.

import type { BlockId, DocumentCommand } from './document';
import factoryJson from './presets/factory.json';
import { descriptor, moduleDescriptors } from './params';
import { PRESETS, newId, run } from './store';

export interface Preset {
  id: string;
  name: string;
  /** Registry module id, e.g. `confu.synth`. */
  module: string;
  /** The module's descriptor version when the preset was made. */
  version: number;
  /** Param id → value; params left out play their default. */
  params: Record<string, number>;
  /** Shipped with the app; read-only. */
  factory?: boolean;
  /** A user preset's place among its module's presets (lowest first). */
  order?: number;
}

/** The file Export writes and Import reads. */
export interface PresetFile {
  format: 'confustudio-presets';
  version: 1;
  presets: Omit<Preset, 'id' | 'factory'>[];
}

/** A preset of `module` from current param values; defaults are left out
 * so the preset stays readable and follows future default changes. */
export function capture(module: string, name: string, values: { id: string; value: number; default: number }[]): Preset {
  const d = descriptor(module);
  const params: Record<string, number> = {};
  for (const { id, value, default: fallback } of values) {
    if (value !== fallback && d.params.some((p) => p.id === id)) params[id] = value;
  }
  return { id: newId(), name: name.trim() || 'Untitled', module, version: d.version, params };
}

/** The batch that sets `block` to `preset`: every param the module has,
 * the preset's value clamped to range, or back to its default. Params the
 * module no longer has are skipped. */
export function presetCommand(block: BlockId, preset: Pick<Preset, 'module' | 'params'>): DocumentCommand {
  const d = descriptor(preset.module);
  return {
    type: 'batch',
    commands: d.params.map((p) => {
      const value = preset.params[p.id];
      return {
        type: 'setParam', block, param: p.id,
        value: value === undefined || !Number.isFinite(value) ? null : Math.max(p.min, Math.min(p.max, value)),
      };
    }),
  };
}

/** Whether `preset` currently describes `values` exactly (the selected one). */
export function matches(preset: Pick<Preset, 'params'>, values: { id: string; value: number; default: number }[]): boolean {
  return values.every(({ id, value, default: fallback }) => (preset.params[id] ?? fallback) === value);
}

/** Validates untrusted preset data (a file or a stored entry); keeps what is
 * usable and drops the rest. */
export function readPresets(data: unknown): Omit<Preset, 'id' | 'factory'>[] {
  const list = (data as Partial<PresetFile> | null)?.format === 'confustudio-presets' ? (data as PresetFile).presets : data;
  if (!Array.isArray(list)) return [];
  return list.flatMap((entry: unknown) => {
    const p = entry as Partial<Preset> | null;
    if (!p || typeof p.name !== 'string' || typeof p.module !== 'string' || typeof p.params !== 'object' || !p.params) return [];
    const d = moduleDescriptors.find((m) => m.id === p.module);
    if (!d) return [];
    const params: Record<string, number> = {};
    for (const [id, value] of Object.entries(p.params)) {
      if (typeof value === 'number' && Number.isFinite(value) && d.params.some((q) => q.id === id)) params[id] = value;
    }
    return [{ name: p.name.slice(0, 40), module: p.module, version: typeof p.version === 'number' ? p.version : d.version, params }];
  });
}

export function presetFile(presets: Preset[]): PresetFile {
  return {
    format: 'confustudio-presets', version: 1,
    presets: presets.map(({ name, module, version, params }) => ({ name, module, version, params })),
  };
}

export const factoryPresets: readonly Preset[] = readPresets(factoryJson)
  .map((preset, index) => ({ ...preset, id: `factory-${index}`, factory: true }));

export const listUserPresets = (): Promise<Preset[]> =>
  run('readonly', (s) => s.getAll() as IDBRequest<unknown[]>, PRESETS)
    .then((all) => all.flatMap((entry) => {
      const { id, order } = entry as { id?: unknown; order?: unknown };
      const [preset] = readPresets([entry]);
      return typeof id === 'string' && preset ? [{ ...preset, id, ...(typeof order === 'number' ? { order } : {}) }] : [];
    }))
    // The player's order; presets saved before ordering existed follow, by name.
    .then((all) => all.sort((a, b) => (a.order ?? Infinity) - (b.order ?? Infinity) || a.name.localeCompare(b.name)));

export const putPreset = (preset: Preset): Promise<unknown> => run('readwrite', (s) => s.put(preset), PRESETS);

export const deletePreset = (id: string): Promise<unknown> => run('readwrite', (s) => s.delete(id), PRESETS);
