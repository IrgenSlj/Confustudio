import { deletePreset, factoryPresets, listUserPresets, putPreset, type Preset } from '../presets';

/** The user's presets, shared by every preset bar so a save shows up
 * everywhere at once. Loaded on first use. */
let user = $state<Preset[]>([]);
let loaded = false;

export const presetLibrary = {
  get user() { return user; },
  /** Factory and user presets for `module`. */
  of(module: string) {
    return { factory: factoryPresets.filter((p) => p.module === module), user: user.filter((p) => p.module === module) };
  },
  async load() {
    if (loaded) return;
    loaded = true;
    try { user = await listUserPresets(); } catch { loaded = false; }
  },
  async save(preset: Preset) {
    await putPreset(preset);
    user = await listUserPresets();
  },
  async remove(id: string) {
    await deletePreset(id);
    user = await listUserPresets();
  },
};
