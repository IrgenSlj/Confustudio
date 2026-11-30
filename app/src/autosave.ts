export type SaveStatus = 'saving…' | 'saved' | 'not saved (storage unavailable)';

interface Revision<T> {
  snapshot: T;
  status: SaveStatus;
}

/** Serializes storage writes and scopes completion to the latest revision of each song. */
export class Autosave<T extends { id: string }> {
  private readonly revisions = new Map<string, Revision<T>>();
  private pending: Revision<T> | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private writes = Promise.resolve();

  constructor(
    private readonly put: (snapshot: T) => Promise<unknown>,
    private readonly remove: (id: string) => Promise<unknown>,
    private readonly onStatus: (id: string, status: SaveStatus) => void,
    private readonly delay = 400,
  ) {}

  status(id: string): SaveStatus {
    return this.revisions.get(id)?.status ?? 'saved';
  }

  stage(entry: T): void {
    if (this.pending && this.pending.snapshot.id !== entry.id) void this.flush();
    const revision: Revision<T> = { snapshot: structuredClone(entry), status: 'saving…' };
    this.revisions.set(entry.id, revision);
    this.pending = revision;
    this.onStatus(entry.id, revision.status);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), this.delay);
  }

  flush(): Promise<void> {
    const revision = this.pending;
    if (!revision) return this.writes;
    this.pending = undefined;
    clearTimeout(this.timer);
    const id = revision.snapshot.id;
    return this.enqueue(() => this.put(revision.snapshot)).then(
      () => this.complete(id, revision, 'saved'),
      () => this.complete(id, revision, 'not saved (storage unavailable)'),
    );
  }

  async delete(id: string): Promise<void> {
    if (this.pending?.snapshot.id === id) {
      this.pending = undefined;
      clearTimeout(this.timer);
    }
    await this.enqueue(() => this.remove(id));
    this.revisions.delete(id);
  }

  private enqueue(write: () => Promise<unknown>): Promise<void> {
    const operation = this.writes.then(async () => { await write(); });
    this.writes = operation.catch(() => {});
    return operation;
  }

  private complete(id: string, revision: Revision<T>, status: SaveStatus): void {
    if (this.revisions.get(id) !== revision) return;
    revision.status = status;
    this.onStatus(id, status);
  }
}
