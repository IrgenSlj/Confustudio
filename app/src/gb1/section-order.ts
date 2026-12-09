/**
 * The order of an instrument panel's sections is a view preference: it is
 * kept per instrument design in local storage, never in the song, so a song
 * sounds and loads the same everywhere and each player arranges their own
 * panel.
 */
const KEY = 'confu.section-order';

type Orders = Record<string, string[]>;

function readAll(): Orders {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    return parsed && typeof parsed === 'object' ? parsed as Orders : {};
  } catch {
    return {};
  }
}

/** The saved section names for `scope`, or an empty list. */
export function readOrder(scope: string): string[] {
  const order = readAll()[scope];
  return Array.isArray(order) ? order.filter((name): name is string => typeof name === 'string') : [];
}

export function saveOrder(scope: string, names: string[]) {
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...readAll(), [scope]: names }));
  } catch {
    // Storage can be full or blocked; the order then lasts for this visit.
  }
}

/** `items` in the saved order; sections the order does not name keep their
 * design order after the named ones. */
export function ordered<T>(items: readonly T[], name: (item: T) => string, order: readonly string[]): T[] {
  const rank = (item: T) => {
    const at = order.indexOf(name(item));
    return at < 0 ? order.length + items.indexOf(item) : at;
  };
  return [...items].sort((a, b) => rank(a) - rank(b));
}

/** The names after moving the one at `from` to `to`. */
export function moved(names: readonly string[], from: number, to: number): string[] {
  const next = [...names];
  const clamped = Math.max(0, Math.min(next.length - 1, to));
  const [item] = next.splice(from, 1);
  if (item !== undefined) next.splice(clamped, 0, item);
  return next;
}
