import { factoryCaps, knobKey, loadKnobs, saveKnobs, type KnobCap, type KnobPreferences } from './knob-library';

/** The knob library's choices, shared by the box, the synth faces and the
 * pedals, and kept in this browser. */
let preferences = $state.raw<KnobPreferences>(loadKnobs());

export const knobStore = {
  get preferences(): KnobPreferences { return preferences; },
  /** Saves and applies; returns false if the browser refused to store them. */
  set(next: KnobPreferences): boolean {
    preferences = next;
    try { saveKnobs(next); return true; } catch { return false; }
  },
};

/** A cap by id, from the factory set or the user's imports. */
export function capById(id: string | undefined): KnobCap | undefined {
  if (!id) return undefined;
  return factoryCaps.find((cap) => cap.id === id) ?? preferences.imported.find((cap) => cap.id === id);
}

/** The cap chosen for a synth's or pedal's knob, if any. */
export function deviceCap(module: string, param: string): KnobCap | undefined {
  return capById(preferences.devices?.[module]?.[knobKey(param)]);
}
