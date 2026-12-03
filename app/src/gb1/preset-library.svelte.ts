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
  /** Saves `preset`; a new one goes to the end of its module's list. */
  async save(preset: Preset) {
    const existing = user.find((p) => p.id === preset.id);
    const order = existing?.order ?? preset.order ?? Math.max(-1, ...user.filter((p) => p.module === preset.module).map((p) => p.order ?? -1)) + 1;
    await putPreset({ ...preset, order });
    user = await listUserPresets();
  },
  async rename(id: string, name: string) {
    const preset = user.find((p) => p.id === id);
    const trimmed = name.trim().slice(0, 40);
    if (!preset || !trimmed || trimmed === preset.name) return;
    await putPreset({ ...$state.snapshot(preset), name: trimmed });
    user = await listUserPresets();
  },
  /** Moves a preset `by` places within its module's list. */
  async move(id: string, by: number) {
    const preset = user.find((p) => p.id === id);
    if (!preset) return;
    const list = user.filter((p) => p.module === preset.module);
    const from = list.indexOf(preset);
    const to = Math.max(0, Math.min(list.length - 1, from + by));
    if (from === to) return;
    list.splice(to, 0, ...list.splice(from, 1));
    // Renumber the module's list; only the presets whose place changed are written.
    await Promise.all(list.flatMap((p, order) => p.order === order ? [] : [putPreset({ ...$state.snapshot(p), order })]));
    user = await listUserPresets();
  },
  async remove(id: string) {
    await deletePreset(id);
    user = await listUserPresets();
  },
};
