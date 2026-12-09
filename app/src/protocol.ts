// Encoder for the engine's control records. Mirrors
// `crates/confu-engine/src/protocol.rs`; both are checked against
// `tests/protocol/fixture.hex`.

export const Code = {
  SetParam: 1,
  Note: 2,
  Play: 3,
  Stop: 4,
  Seek: 5,
  Tempo: 6,
  WriteData: 7,
  SetParamAt: 8,
  Bypass: 9,
  Click: 10,
  CountIn: 11,
  Repeat: 12,
} as const;

export class Encoder {
  private buf = new ArrayBuffer(256);
  private view = new DataView(this.buf);
  private len = 0;

  private reserve(n: number): number {
    if (this.len + n > this.buf.byteLength) {
      const bigger = new ArrayBuffer(Math.max(this.buf.byteLength * 2, this.len + n));
      new Uint8Array(bigger).set(new Uint8Array(this.buf, 0, this.len));
      this.buf = bigger;
      this.view = new DataView(bigger);
    }
    const at = this.len;
    this.len += n;
    return at;
  }

  private header(code: number, payload: number): number {
    const at = this.reserve(4 + payload);
    this.view.setUint16(at, code, true);
    this.view.setUint16(at + 2, payload, true);
    return at + 4;
  }

  setParam(slot: number, param: number, value: number): this {
    const p = this.header(Code.SetParam, 8);
    this.view.setUint16(p, slot, true);
    this.view.setUint16(p + 2, param, true);
    this.view.setFloat32(p + 4, value, true);
    return this;
  }

  note(slot: number, on: boolean, pitch: number, velocity: number): this {
    const p = this.header(Code.Note, 12);
    this.view.setUint16(p, slot, true);
    this.view.setUint8(p + 2, on ? 1 : 0);
    this.view.setUint8(p + 3, 0);
    this.view.setFloat32(p + 4, pitch, true);
    this.view.setFloat32(p + 8, velocity, true);
    return this;
  }

  /** Sets a param on the sample the playhead reaches `tick`. */
  setParamAt(slot: number, param: number, value: number, tick: number): this {
    const p = this.header(Code.SetParamAt, 16);
    this.view.setUint16(p, slot, true);
    this.view.setUint16(p + 2, param, true);
    this.view.setFloat32(p + 4, value, true);
    this.view.setFloat64(p + 8, tick, true);
    return this;
  }

  /** Steps on an insert's footswitch: 0 on, 1 bypassed, 2 bypassed with trails. */
  bypass(slot: number, mode: 0 | 1 | 2): this {
    const p = this.header(Code.Bypass, 4);
    this.view.setUint16(p, slot, true);
    this.view.setUint16(p + 2, mode, true);
    return this;
  }

  /** Clicks every beat while playing (runtime only, never saved). */
  click(on: boolean): this {
    const p = this.header(Code.Click, 4);
    this.view.setUint16(p, on ? 1 : 0, true);
    this.view.setUint16(p + 2, 0, true);
    return this;
  }

  /** Clicks `beats` beats, then starts playback on the next beat's frame. */
  countIn(beats: number): this {
    const p = this.header(Code.CountIn, 4);
    this.view.setUint16(p, beats, true);
    this.view.setUint16(p + 2, 0, true);
    return this;
  }

  /** Retriggers the slot's held live notes every `interval` ticks on the
   * engine clock (0 is off): all of them, or one per line as an arpeggio
   * `pattern` (see `ARP_PATTERNS`). */
  repeat(slot: number, interval: number, pattern = 0): this {
    const p = this.header(Code.Repeat, 8);
    this.view.setUint16(p, slot, true);
    this.view.setUint16(p + 2, pattern, true);
    this.view.setFloat32(p + 4, interval, true);
    return this;
  }

  play(): this {
    this.header(Code.Play, 0);
    return this;
  }

  stop(): this {
    this.header(Code.Stop, 0);
    return this;
  }

  seek(tick: number): this {
    this.view.setFloat64(this.header(Code.Seek, 8), tick, true);
    return this;
  }

  tempo(bpm: number): this {
    this.view.setFloat64(this.header(Code.Tempo, 8), bpm, true);
    return this;
  }

  writeData(slot: number, offset: number, values: ArrayLike<number>): this {
    const p = this.header(Code.WriteData, 8 + 4 * values.length);
    this.view.setUint16(p, slot, true);
    this.view.setUint16(p + 2, 0, true);
    this.view.setUint32(p + 4, offset, true);
    for (let i = 0; i < values.length; i++) this.view.setFloat32(p + 8 + 4 * i, values[i] ?? 0, true);
    return this;
  }

  get size(): number {
    return this.len;
  }

  /** The encoded records; resets the encoder. */
  take(): Uint8Array<ArrayBuffer> {
    const out = new Uint8Array(this.buf.slice(0, this.len));
    this.len = 0;
    return out;
  }
}

/** Arpeggio patterns by protocol code (Rust `repeat::Pattern`); 0 repeats every held note. */
export const ARP_PATTERNS = [
  { code: 1, label: 'UP' }, { code: 2, label: 'DOWN' }, { code: 3, label: 'UP-DN' }, { code: 4, label: 'RAND' }, { code: 5, label: 'PLAYED' },
] as const;
