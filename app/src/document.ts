/** Trig conditions, with the engine's codes. */
export const CONDITIONS: { code: number; label: string }[] = [
  { code: 0, label: 'always' },
  { code: 3, label: 'first' },
  { code: 4, label: 'not first' },
  { code: 1, label: 'fill' },
  { code: 2, label: 'not fill' },
  ...[2, 3, 4, 8].flatMap((b) =>
    Array.from({ length: b }, (_, a) => ({ code: 10 * b + a + 1, label: `${a + 1} of ${b}` })),
  ),
];

export interface Step {
  velocity: number;
  accent?: boolean;
  /** Melodic tracks: row index into the track's scale. */
  row?: number;
  chance: number;
  condition: number;
  ratchet: number;
  /** Fraction of a step, -0.5..0.5. */
  micro: number;
  /** Param id of the track's instrument → value, held for this trig. */
  locks: Record<string, number>;
}

export interface ArrangementRow {
  pattern: number;
  bars: number;
}

export type BlockId = number;
export interface Block {
  id: BlockId;
  module: string;
}

export interface Voice {
  channel: number;
  instrument: Block;
  effects: Block[];
}

export type Chain = { kind: 'voice'; instrument: BlockId } | { kind: 'master' };
export type TrackMachine =
  | { kind: 'drum'; note: number }
  | { kind: 'melodic'; root: number; rows: number[]; gate: number };
type TrackSettings = { id: BlockId; name: string; instrument: BlockId } & TrackMachine;
type Pattern = (Step | null)[];
type BlockParams = Record<BlockId, Record<string, number>>;

export interface SongDocument {
  version: 5;
  tempo: number;
  swing: number;
  tracks: (TrackSettings & { patterns: Pattern[] })[];
  routing: {
    voices: Voice[];
    mixer: BlockId;
    returns: [BlockId, BlockId];
    limiter: BlockId;
    master: Block[];
  };
  arrangement: ArrangementRow[];
  params: BlockParams;
  scenes: { params: BlockParams }[];
}

export type DocumentCommand =
  | { type: 'setTempo' | 'setSwing'; value: number }
  | { type: 'setTrackName'; track: BlockId; name: string }
  | { type: 'setParam'; block: BlockId; param: string; value: number | null }
  | { type: 'setStep'; track: BlockId; pattern: number; step: number; value: Step | null }
  | { type: 'moveNote'; track: BlockId; pattern: number; from: number; to: number; row: number }
  | { type: 'setPattern'; track: BlockId; pattern: number; steps: Pattern }
  | { type: 'setArrangement'; rows: ArrangementRow[] }
  | { type: 'setScene'; index: number; params: BlockParams }
  | { type: 'insertBlock'; chain: Chain; index: number; block: Block }
  | { type: 'removeBlock'; block: BlockId }
  | { type: 'moveBlock'; block: BlockId; chain: Chain; index: number }
  | { type: 'replaceInstrument'; block: BlockId; module: string }
  | { type: 'replaceTrackMachine'; track: BlockId; machine: TrackMachine }
  | { type: 'insertTrack'; index: number; track: TrackSettings; voice?: Voice }
  | { type: 'moveTrack'; track: BlockId; index: number }
  | { type: 'removeTrack'; track: BlockId }
  | { type: 'removeVoice'; instrument: BlockId }
  | { type: 'batch'; commands: DocumentCommand[] };

type UpdateBody = {
  revision: number;
  changed: boolean;
  canUndo: boolean;
  canRedo: boolean;
} & (
  | { kind: 'patch'; patch: object; slots: Record<BlockId, number> }
  | { kind: 'none' | 'records' }
);

export type DocumentUpdate = UpdateBody & { records: Uint8Array<ArrayBuffer> };

interface Exports extends WebAssembly.Exports {
  memory: WebAssembly.Memory;
  confu_doc_create(): number;
  confu_doc_input(handle: number, size: number): number;
  confu_doc_request(handle: number): number;
  confu_doc_output(handle: number): number;
  confu_doc_output_len(handle: number): number;
  confu_doc_records(handle: number): number;
  confu_doc_records_len(handle: number): number;
  confu_doc_destroy(handle: number): void;
}

/** Main-thread client of confu-doc. Every edit and preview is validated in Rust. */
export class DocumentCore {
  private readonly encoder = new TextEncoder();
  private readonly decoder = new TextDecoder();
  private handle: number;

  private constructor(private readonly wasm: Exports) {
    this.handle = wasm.confu_doc_create();
  }

  static async load(url = new URL('confu_doc_web.wasm', document.baseURI)): Promise<DocumentCore> {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`document engine: HTTP ${response.status}`);
    return DocumentCore.instantiate(await response.arrayBuffer());
  }

  static async instantiate(bytes: BufferSource): Promise<DocumentCore> {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new DocumentCore(instance.exports as Exports);
  }

  open(song: unknown): DocumentUpdate {
    return this.update({ type: 'open', song });
  }

  factory(): DocumentUpdate {
    return this.update({ type: 'factory' });
  }

  snapshot(): { revision: number; song: SongDocument } {
    return this.request({ type: 'snapshot' }).body as { revision: number; song: SongDocument };
  }

  parameters(block: BlockId): { id: string; default: number; value: number }[] {
    return this.request({ type: 'parameters', block }).body as { id: string; default: number; value: number }[];
  }

  /** A full engine update for first boot or recovery after a worklet restart. */
  engine(): DocumentUpdate {
    return this.update({ type: 'engine' });
  }

  /** Uses the same validation as apply. The session and history stay unchanged. */
  preview(command: DocumentCommand): { valid: true } | { valid: false; reason: string } {
    try {
      this.request({ type: 'preview', command });
      return { valid: true };
    } catch (error) {
      if (!(error instanceof DocumentError)) throw error;
      return { valid: false, reason: error.message };
    }
  }

  apply(command: DocumentCommand, { time = performance.now(), coalesce = false } = {}): DocumentUpdate {
    return this.update({ type: 'apply', command, time, coalesce });
  }

  undo(): DocumentUpdate {
    return this.update({ type: 'undo' });
  }

  redo(): DocumentUpdate {
    return this.update({ type: 'redo' });
  }

  captureScene(index: number): DocumentUpdate {
    return this.update({ type: 'captureScene', index });
  }

  /** Clear the morph overlay with null to restore the song's base sound. */
  morph(scene: { a: number; b: number; position: number } | null): DocumentUpdate {
    return this.update({ type: 'morph', ...(scene ?? { position: null }) });
  }

  close(): void {
    if (this.handle) this.wasm.confu_doc_destroy(this.handle);
    this.handle = 0;
  }

  private update(request: object): DocumentUpdate {
    const { body, records } = this.request(request);
    return { ...(body as UpdateBody), records };
  }

  private request(request: object): { body: unknown; records: Uint8Array<ArrayBuffer> } {
    const handle = this.handle;
    if (!handle) throw new Error('document session is closed');
    const bytes = this.encoder.encode(JSON.stringify(request, (_key, value: unknown) => {
      if (typeof value === 'number' && !Number.isFinite(value)) {
        throw new DocumentError('document requests require finite numbers');
      }
      return value;
    }));
    const input = this.wasm.confu_doc_input(handle, bytes.length);
    if (!input) throw new DocumentError('document request exceeds the exchange buffer limit');
    new Uint8Array(this.wasm.memory.buffer, input, bytes.length).set(bytes);
    const status = this.wasm.confu_doc_request(handle);
    const view = this.wasm.memory.buffer;
    const output = new Uint8Array(view, this.wasm.confu_doc_output(handle), this.wasm.confu_doc_output_len(handle));
    const text = this.decoder.decode(output);
    if (status !== 0) throw new DocumentError(text);
    const records = new Uint8Array(view, this.wasm.confu_doc_records(handle), this.wasm.confu_doc_records_len(handle));
    // The next request can reuse or grow WASM memory.
    return { body: JSON.parse(text), records: records.slice() };
  }
}

export class DocumentError extends Error {}
