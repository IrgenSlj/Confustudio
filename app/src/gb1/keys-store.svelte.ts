import { defaults, loadBindings, lookup, saveBindings, type Bindings } from './keys';

/** The keyboard shortcuts in use, kept in this browser. */
let bindings = $state.raw<Bindings>(loadBindings());
let table = $derived(lookup(bindings));

export const keyStore = {
  get bindings(): Bindings { return bindings; },
  /** Combo → command id. */
  get table(): Map<string, string> { return table; },
  /** Saves and applies; returns false if the browser refused to store them. */
  set(next: Bindings): boolean {
    bindings = next;
    return saveBindings(next);
  },
  reset(): boolean { return keyStore.set(defaults()); },
};
