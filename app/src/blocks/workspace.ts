import {
  DocumentCore,
  type BlockId,
  type DocumentCommand,
  type DocumentUpdate,
  type SongDocument,
} from '../document';
import type { EngineHost } from '../engine';
import { putSong, type SongEntry, type SongSave } from '../store';
import { describeBlocks } from './view';

type Audio = Pick<EngineHost, 'applyDocumentUpdate' | 'monitor'>;
type Monitor = Parameters<Audio['monitor']>[0];
type PatchUpdate = Extract<DocumentUpdate, { kind: 'patch' }>;
type SongIdentity = Omit<SongEntry, 'song' | 'storageRevision'>;
type SaveFailure = 'not saved (storage full)' | 'not saved (storage unavailable)';
type SaveStatus = 'saving…' | 'saved' | 'saved as a recovery copy' | SaveFailure;
interface SongDraft {
  identity: SongIdentity;
  storageRevision: string | null | undefined;
  snapshot: unknown;
  status: SaveStatus;
  recovered: boolean;
}
const SAVE_IDLE_MS = 400;
const SAVE_MAX_DIRTY_MS = 1_500;
const WAITING_AUDIO_UPDATES = 32;
const WAITING_AUDIO_BYTES = 256 * 1024;

function audioCompletion() {
  let resolve!: () => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<void>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

type PendingAudio = ReturnType<typeof audioCompletion> & (
  | { kind: 'update'; update: DocumentUpdate }
  | { kind: 'resync'; fresh: boolean }
);
interface AudioConnection {
  audio: Audio;
  waiting: PendingAudio[];
  bytes: number;
  busy: boolean;
}

function startsFresh(update: DocumentUpdate): boolean {
  return update.kind === 'patch' && !('carry' in update.patch);
}

export interface WorkspaceState {
  song: SongIdentity | null;
  revision: number;
  canUndo: boolean;
  canRedo: boolean;
  saveStatus: SaveStatus | null;
  canRetrySave: boolean;
}

/** Coordinates one Rust document with the song library and the live worklet. */
export class BlocksWorkspace {
  private draft: SongDraft | null = null;
  private songGeneration = 0;
  private update: DocumentUpdate;
  private documentSnapshot: ReturnType<DocumentCore['snapshot']> | undefined;
  private connection: AudioConnection | null = null;
  private taps: Monitor = [];
  private readonly parameterCache = new Map<BlockId, ReturnType<DocumentCore['parameters']>>();
  private saveTimer: ReturnType<typeof setTimeout> | undefined;
  private saveDeadline: number | undefined;
  private writes = Promise.resolve();
  private readonly drafts = new Map<string, SongDraft>();

  constructor(
    private readonly core: DocumentCore,
    private readonly onChange: () => void,
    private readonly onAudioError: (error: unknown) => void,
    private readonly onStored?: (result: SongSave<SongDocument>) => void,
    private readonly onAudioResync?: () => void,
    private readonly liveRuntimeRecords?: (patch: PatchUpdate, resync: boolean) => Uint8Array<ArrayBuffer>,
  ) {
    this.update = core.engine();
  }

  get state(): WorkspaceState {
    return {
      song: this.draft && { ...this.draft.identity },
      revision: this.update.revision,
      canUndo: this.update.canUndo,
      canRedo: this.update.canRedo,
      saveStatus: this.draft?.status ?? null,
      canRetrySave: this.canRetrySave,
    };
  }

  /** Changes only when another document replaces the current song. */
  get audioSongGeneration(): number {
    return this.songGeneration;
  }

  /** One parsed song per document revision, shared by view, save and export. */
  snapshot() {
    return this.documentSnapshot ??= this.core.snapshot();
  }

  /** The saved arrangement uses the base patch. The accompanying live
   * records reapply the scene crossfade when booting or recovering audio. */
  renderPatch() {
    const update = this.core.engine();
    if (update.kind !== 'patch') throw new Error('No song patch to render');
    return { patch: update.patch, slots: update.slots };
  }

  chains() {
    return describeBlocks(this.snapshot().song);
  }

  parameters(block: BlockId) {
    const cached = this.parameterCache.get(block);
    if (cached) return cached;
    const parameters = this.core.parameters(block);
    this.parameterCache.set(block, parameters);
    return parameters;
  }

  preview(command: DocumentCommand) {
    return this.core.preview(command);
  }

  /** Pad lights, decided by the sequencer's own trig conditions. */
  stepLights(...args: Parameters<DocumentCore['stepLights']>) {
    return this.core.stepLights(...args);
  }

  trackInfo(track: BlockId) {
    return this.core.trackInfo(track);
  }

  /** Exact sound graphics for the screen (see `DocumentCore.soundPreview`). */
  get soundPreview(): DocumentCore['soundPreview'] {
    return this.core.soundPreview.bind(this.core);
  }

  /** Exact mixer EQ response in dB, 20 Hz to 20 kHz. */
  eqCurve(...args: Parameters<DocumentCore['eqCurve']>) {
    return this.core.eqCurve(...args);
  }

  blockCurve(...args: Parameters<DocumentCore['blockCurve']>) {
    return this.core.blockCurve(...args);
  }

  async attachAudio(audio: Audio): Promise<void> {
    this.detachAudio();
    this.connection = { audio, waiting: [], bytes: 0, busy: false };
    audio.monitor(this.taps);
    await this.send(this.core.engine());
  }

  detachAudio(): void {
    const connection = this.connection;
    this.connection = null;
    if (connection) {
      for (const waiting of connection.waiting.splice(0)) waiting.resolve();
    }
  }

  monitor(blocks: Monitor): void {
    if (blocks.length === this.taps.length && blocks.every((tap, index) => {
      const current = this.taps[index]!;
      return tap.block === current.block && tap.scope === current.scope && tap.spectrum === current.spectrum
        && tap.noteOns === current.noteOns
        && tap.master === current.master && tap.gainReduction === current.gainReduction && tap.sound === current.sound
        && tap.channels === current.channels;
    })) return;
    this.taps = blocks.map((block) => ({ ...block }));
    this.connection?.audio.monitor(this.taps);
  }

  open(entry: SongEntry, persist = false): Promise<void> {
    void this.flush();
    const { id, name, updated } = entry;
    const draft = this.drafts.get(id) ?? {
      identity: { id, name, updated },
      storageRevision: persist ? null : entry.storageRevision,
      snapshot: entry.song,
      status: 'saved' as const,
      recovered: false,
    };
    const update = this.core.open(draft.snapshot);
    this.drafts.set(id, draft);
    this.draft = draft;
    this.songGeneration++;
    return this.accept(update, persist);
  }

  create(song: SongIdentity): Promise<void> {
    void this.flush();
    const update = this.core.factory();
    this.draft = { identity: { ...song }, storageRevision: null, snapshot: undefined, status: 'saving…', recovered: false };
    this.drafts.set(song.id, this.draft);
    this.songGeneration++;
    return this.accept(update, true);
  }

  apply(command: DocumentCommand, options?: { time?: number; coalesce?: boolean }): Promise<void> {
    return this.accept(this.core.apply(command, options));
  }

  undo(): Promise<void> {
    return this.accept(this.core.undo());
  }

  redo(): Promise<void> {
    return this.accept(this.core.redo());
  }

  captureScene(index: number): Promise<void> {
    return this.accept(this.core.captureScene(index));
  }

  morph(scene: Parameters<DocumentCore['morph']>[0]): Promise<void> {
    return this.accept(this.core.morph(scene), false);
  }

  flush(): Promise<void> {
    if (this.saveTimer !== undefined && this.draft) {
      clearTimeout(this.saveTimer);
      this.saveTimer = undefined;
      this.saveDeadline = undefined;
      const snapshot = this.snapshot().song;
      this.draft.snapshot = snapshot;
      this.save(this.draft, snapshot);
    }
    return this.writes;
  }

  retrySave(): Promise<void> {
    if (!this.draft || !this.canRetrySave) return this.writes;
    this.save(this.draft, this.snapshot().song);
    return this.writes;
  }

  private get canRetrySave(): boolean {
    return this.draft?.status === 'not saved (storage unavailable)' || this.draft?.status === 'not saved (storage full)';
  }

  private save(draft: SongDraft, snapshot: SongDocument): void {
    const updated = draft.identity.updated;
    draft.snapshot = snapshot;
    draft.status = 'saving…';
    this.onChange();
    const operation = this.writes.then(async () => {
      // Resolve the target here. An earlier queued write may have recovered this
      // draft under a new ID while the musician continued editing it.
      const result = await putSong({ ...draft.identity, updated, song: snapshot }, draft.storageRevision);
      const { id, name, storageRevision } = result.entry;
      draft.storageRevision = storageRevision;
      if (id !== draft.identity.id) {
        this.drafts.delete(draft.identity.id);
        draft.identity = { ...draft.identity, id, name };
        draft.recovered = true;
        this.drafts.set(id, draft);
      }
      if (draft.snapshot === snapshot && (this.draft !== draft || this.saveTimer === undefined)) {
        draft.status = draft.recovered ? 'saved as a recovery copy' : 'saved';
      }
      this.onStored?.(result);
    });
    this.writes = operation.catch((error) => {
      if (draft.snapshot === snapshot && (this.draft !== draft || this.saveTimer === undefined)) {
        draft.status = error instanceof DOMException && error.name === 'QuotaExceededError'
          ? 'not saved (storage full)'
          : 'not saved (storage unavailable)';
      }
    }).then(() => {
      if (this.draft === draft) this.onChange();
    });
  }

  async close(): Promise<void> {
    this.detachAudio();
    await this.flush();
    this.core.close();
  }

  private accept(update: DocumentUpdate, persist = update.changed): Promise<void> {
    if (update.revision !== this.update.revision) {
      if (update.songTempo !== undefined) {
        if (this.documentSnapshot) {
          this.documentSnapshot = {
            revision: update.revision,
            song: { ...this.documentSnapshot.song, tempo: update.songTempo },
          };
        }
      } else {
        this.documentSnapshot = undefined;
        this.parameterCache.clear();
      }
    }
    this.update = update;
    if (persist && this.draft) {
      this.draft.identity.updated = Date.now();
      this.draft.status = 'saving…';
      clearTimeout(this.saveTimer);
      const now = performance.now();
      this.saveDeadline ??= now + SAVE_MAX_DIRTY_MS;
      const delay = Math.min(SAVE_IDLE_MS, Math.max(0, this.saveDeadline - now));
      this.saveTimer = setTimeout(() => void this.flush(), delay);
    }
    const audio = this.send(update);
    this.onChange();
    return audio;
  }

  private send(update: DocumentUpdate): Promise<void> {
    const connection = this.connection;
    if (!connection || update.kind === 'none') return Promise.resolve();
    const next = connection.waiting[0];
    if (next?.kind === 'resync') {
      next.fresh ||= startsFresh(update);
      return next.promise;
    }

    let pending: PendingAudio;
    if (connection.busy && (connection.waiting.length >= WAITING_AUDIO_UPDATES
        || connection.bytes + update.wireBytes > WAITING_AUDIO_BYTES)) {
      pending = { ...audioCompletion(), kind: 'resync', fresh: startsFresh(update) };
      for (const waiting of connection.waiting.splice(0)) {
        if (waiting.kind === 'update') pending.fresh ||= startsFresh(waiting.update);
        void pending.promise.then(waiting.resolve, waiting.reject);
      }
      connection.bytes = 0;
    } else {
      pending = { ...audioCompletion(), kind: 'update', update };
      connection.bytes += update.wireBytes;
    }
    connection.waiting.push(pending);
    if (!connection.busy) void this.drainAudio(connection);
    return pending.promise;
  }

  private async drainAudio(connection: AudioConnection): Promise<void> {
    connection.busy = true;
    while (this.connection === connection) {
      const pending = connection.waiting.shift();
      if (!pending) break;
      try {
        if (pending.kind === 'update') {
          connection.bytes -= pending.update.wireBytes;
          await connection.audio.applyDocumentUpdate(this.withRuntime(pending.update));
        } else {
          const songGeneration = this.songGeneration;
          const update = this.core.engine();
          if (update.kind !== 'patch') throw new Error('No song patch for audio recovery');
          await connection.audio.applyDocumentUpdate(pending.fresh ? update : this.withRuntime({
            ...update, patch: { ...update.patch, carry: [] },
          }, true));
          if (this.connection === connection && !pending.fresh && songGeneration === this.songGeneration) {
            this.onAudioResync?.();
          }
        }
        pending.resolve();
      } catch (error) {
        pending.reject(error);
        if (this.connection === connection) {
          this.detachAudio();
          this.onAudioError(error);
        }
      }
    }
    connection.busy = false;
  }

  private withRuntime(update: DocumentUpdate, resync = false): DocumentUpdate {
    if (update.kind !== 'patch' || !('carry' in update.patch) || !this.liveRuntimeRecords) return update;
    const runtime = this.liveRuntimeRecords(update, resync);
    if (!runtime.length) return update;
    const records = new Uint8Array(update.records.length + runtime.length);
    records.set(update.records);
    records.set(runtime, update.records.length);
    return { ...update, records };
  }
}
