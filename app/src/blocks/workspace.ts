import { Autosave, type SaveStatus } from '../autosave';
import {
  DocumentCore,
  type BlockId,
  type DocumentCommand,
  type DocumentUpdate,
  type SongDocument,
} from '../document';
import type { EngineHost } from '../engine';
import { deleteSong, putSong, type SongEntry } from '../store';
import { describeBlocks } from './view';

type Audio = Pick<EngineHost, 'applyDocumentUpdate' | 'monitor'>;
type Monitor = Parameters<Audio['monitor']>[0];
type SongIdentity = Omit<SongEntry, 'song'>;
const SAVE_IDLE_MS = 400;
const SAVE_MAX_DIRTY_MS = 1_500;

export interface WorkspaceState {
  song: SongIdentity | null;
  revision: number;
  canUndo: boolean;
  canRedo: boolean;
  saveStatus: SaveStatus | null;
}

/** Coordinates one Rust document with the song library and the live worklet. */
export class BlocksWorkspace {
  private song: SongIdentity | null = null;
  private update: DocumentUpdate;
  private connection: { audio: Audio } | null = null;
  private audioQueue = Promise.resolve();
  private taps: Monitor = [];
  private readonly parameterCache = new Map<BlockId, ReturnType<DocumentCore['parameters']>>();
  private saveTimer: ReturnType<typeof setTimeout> | undefined;
  private saveDeadline: number | undefined;
  private readonly saves: Autosave<SongEntry<SongDocument>>;
  private readonly local = new Map<string, SongEntry<SongDocument>>();

  constructor(
    private readonly core: DocumentCore,
    private readonly onChange: () => void,
    private readonly onAudioError: (error: unknown) => void,
  ) {
    this.update = core.engine();
    this.saves = new Autosave<SongEntry<SongDocument>>(putSong, deleteSong, (id) => {
      if (this.song?.id === id) this.onChange();
    });
  }

  get state(): WorkspaceState {
    return {
      song: this.song && { ...this.song },
      revision: this.update.revision,
      canUndo: this.update.canUndo,
      canRedo: this.update.canRedo,
      saveStatus: this.song ? this.saveTimer === undefined ? this.saves.status(this.song.id) : 'saving…' : null,
    };
  }

  /** Read on a view update or just before saving. Continuous controls can
   * read individual parameters without serializing every step in the song. */
  snapshot() {
    return this.core.snapshot();
  }

  /** Fresh patch for rendering a saved arrangement in a separate engine. */
  renderPatch() {
    const update = this.core.engine();
    if (update.kind !== 'patch') throw new Error('No song patch to render');
    return update;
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
    this.connection = { audio };
    audio.monitor(this.taps);
    await this.send(this.core.engine());
  }

  detachAudio(): void {
    this.connection = null;
  }

  monitor(blocks: Monitor): void {
    if (blocks.length === this.taps.length && blocks.every((tap, index) => {
      const current = this.taps[index]!;
      return tap.block === current.block && tap.scope === current.scope && tap.noteOns === current.noteOns
        && tap.master === current.master && tap.gainReduction === current.gainReduction && tap.sound === current.sound;
    })) return;
    this.taps = blocks.map((block) => ({ ...block }));
    this.connection?.audio.monitor(this.taps);
  }

  open(entry: SongEntry, persist = false): Promise<void> {
    void this.flush();
    const local = this.local.get(entry.id);
    const { id, name, updated, song } = local && local.updated >= entry.updated ? local : entry;
    const update = this.core.open(song);
    this.song = { id, name, updated };
    return this.accept(update, persist);
  }

  create(song: SongIdentity): Promise<void> {
    void this.flush();
    this.song = { ...song };
    return this.accept(this.core.factory());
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
    if (this.saveTimer !== undefined && this.song) {
      clearTimeout(this.saveTimer);
      this.saveTimer = undefined;
      this.saveDeadline = undefined;
      const entry = { ...this.song, song: this.snapshot().song };
      this.local.set(entry.id, entry);
      this.saves.stage(entry);
    }
    return this.saves.flush();
  }

  async close(): Promise<void> {
    this.detachAudio();
    await this.flush();
    this.core.close();
  }

  private accept(update: DocumentUpdate, persist = update.changed): Promise<void> {
    this.parameterCache.clear();
    this.update = update;
    if (persist && this.song) {
      this.song.updated = Date.now();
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
    const pending = this.audioQueue.then(() => {
      if (this.connection === connection) return connection.audio.applyDocumentUpdate(update);
    });
    this.audioQueue = pending.catch((error) => {
      // A replacement may have failed. Recover from the canonical document
      // on the next attachment instead of sending deltas to an unknown graph.
      if (this.connection === connection) {
        this.connection = null;
        this.onAudioError(error);
      }
    });
    return pending;
  }
}
