// Undo and redo over whole-song snapshots. A song is small (kilobytes), so
// snapshots are exact by construction and cheap; the engine is moved
// between them with `sync.diff`. Rapid edits with the same key (a slider
// drag) coalesce into one step.

const LIMIT = 200;
const COALESCE_MS = 800;

export class History<T> {
  private past: T[] = [];
  private future: T[] = [];
  private lastKey: string | null = null;
  private lastAt = 0;

  constructor(private current: T) {}

  /** Records that the document became `next`. */
  push(next: T, key: string | null = null, now = Date.now()): void {
    const coalesce = key !== null && key === this.lastKey && now - this.lastAt < COALESCE_MS;
    if (!coalesce) {
      this.past.push(this.current);
      if (this.past.length > LIMIT) this.past.shift();
    }
    this.current = next;
    this.future = [];
    this.lastKey = key;
    this.lastAt = now;
  }

  /** Starts over from `doc` (after loading another song). */
  reset(doc: T): void {
    this.past = [];
    this.future = [];
    this.current = doc;
    this.lastKey = null;
  }

  /** The document as last recorded. */
  peek(): T {
    return this.current;
  }

  get canUndo(): boolean {
    return this.past.length > 0;
  }

  get canRedo(): boolean {
    return this.future.length > 0;
  }

  undo(): T | null {
    const prev = this.past.pop();
    if (prev === undefined) return null;
    this.future.push(this.current);
    this.current = prev;
    this.lastKey = null;
    return prev;
  }

  redo(): T | null {
    const next = this.future.pop();
    if (next === undefined) return null;
    this.past.push(this.current);
    this.current = next;
    this.lastKey = null;
    return next;
  }
}
