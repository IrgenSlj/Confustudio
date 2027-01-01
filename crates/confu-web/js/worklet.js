// The audio thread: runs the engine (confu_web.wasm) one render quantum at
// a time. Loaded with `audioWorklet.addModule`; the page talks to it only
// through host.js.
//
// Messages from the page, applied in the order they arrive:
//   {type: 'edit', bytes, key?, ticket}   control records (one transaction)
//   {type: 'load', bytes, id}             patch JSON as UTF-8, built a module
//                                         a block; what follows it waits
//   {type: 'take', bytes, id}             key and canonical PCM, staged
//                                         beside the running edit queue; no PCM
//                                         after a header that says it comes in
//                                         pages
//   {type: 'page', name, sound?}          the page `name` that was wanted, or
//                                         word that there is none to be had
//   {type: 'pager', port?}                who to ask for pages from now on, in
//                                         the same words; the page without one
//   {type: 'underrun'}                    the device played without audio
//   {type: 'settle'}                      it moved here: dropouts of the next
//                                         seconds call for no break
//   {type: 'mode', mode}                  how much of the device to use: 0 auto,
//                                         1 full, 2 light; ends a break
//   {type: 'apart', apart}                the headphones have outputs of their
//                                         own: the node's second output plays
//   {type: 'recycle', buffer}             a status buffer back to the pool
//   {type: 'capture', bars}               a take of the next bars, from a bar
//                                         line on; 0 ends it early, and below 0
//                                         it is of the last that played
//   {type: 'captured', buffer}            a take's buffer back to its pool
//   {type: 'close'}                       the page is done with it: it
//                                         stops, and its engine goes with it
// Messages to the page:
//   {type: 'hello', bytes}                once, after boot (F5)
//   {type: 'loaded', id}                  the load is in place
//   {type: 'rejected', id, bytes}         its reason, as UTF-8
//   {type: 'take-ready', id, bytes?}      resident, or a UTF-8 refusal
//   {type: 'want', name}                  a deck needs a page of a take: the
//                                         take's key, then the page's number
//   {type: 'drained', ticket, at}         every edit up to it was applied;
//                                         `at` is the context frame they
//                                         sound from
//   {type: 'overflow'}                    edits were dropped: resync
//   {type: 'status', buffer, at}          about 30 a second; `at` is the
//                                         context frame after the block
//   {type: 'midi', buffer, at}            MIDI for devices (`confu_midi`), its
//                                         frames counted from context frame `at`
//   {type: 'warning', text}               at most once a second
//   {type: 'captured', buffer?, frames, bars, over, whole, short}
//                                         interleaved stereo of the take, the
//                                         frame each bar in it begins at with
//                                         the ticks it lasts, whether it is
//                                         over, on a bar line, or as the page
//                                         fell behind
//
// The scope has no TextEncoder or TextDecoder, and in most engines no
// `performance`: text crosses as bytes, and load timing falls back to
// `Date`, whose step the engine learns (B10).

/** Frames the output ramps over to silence when the engine stops short or
 * faults: 1.3 ms at 48 kHz, long enough to hide the step. */
const FADE_FRAMES = 64;
/** Transactions and bytes applied per block; the rest waits a block. */
const BLOCK_EDITS = 16;
const BLOCK_BYTES = 12 * 1024;
const TAKE_HEADER_BYTES = 48;
const TAKE_PAGE_BYTES = 128 * 1024;
/** A page's name (crates/confu-web/src/pages.rs). */
const NAME_BYTES = 36;
/** The edit backlog the worklet holds before dropping edits. Previews
 * (edits with a key) stop short of it so commits and releases still fit.
 * Loads always queue: the host bounds them. */
const QUEUE_EDITS = 128;
const QUEUE_BYTES = 256 * 1024;
const PREVIEW_EDITS = QUEUE_EDITS - BLOCK_EDITS;
const PREVIEW_BYTES = QUEUE_BYTES - BLOCK_BYTES;
/** Status buffers in flight; a report waits when all are with the page. */
const STATUS_BUFFERS = 4;
/** `status::LEN` (crates/confu-engine/src/status.rs): all of it goes to the page. */
const STATUS_LEN = 2592;
const STATUS_PER_SECOND = 30;
/** Frames a buffer of a take holds (`CAPTURE_FRAMES` in host.js), and
 * the buffers: the page may be busy for 2.7 s at 48 kHz. */
const CAPTURE_FRAMES = 4096;
const CAPTURE_BUFFERS = 32;
const NO_BAR = 0xffffffff;

/** Seconds on the best clock the scope has, for load timing only (B10). */
const now = globalThis.performance ? () => performance.now() / 1000 : () => Date.now() / 1000;

/** Where the song is, for the microphone's worklet, which shares the scope:
 * whether it plays, and the frame its last bar line is heard at. */
const song = (globalThis.song ??= { playing: false, line: -1 });

class ConfuProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const { module, bytes, block } = options.processorOptions;
    this.x = new WebAssembly.Instance(module ?? new WebAssembly.Module(bytes), {}).exports;
    this.web = this.x.confu_create(sampleRate, block);
    if (!this.web) throw new Error('refused');
    this.block = block;
    this.buffer = null;
    this.views();
    this.queue = [];
    this.queuedBytes = 0;
    // Pages of long takes, one a callback.
    this.pages = [];
    this.pager = this.port;
    // The load being built, a module a block; nothing after it applies yet.
    this.staging = undefined;
    // The highest edit ticket applied, and the highest dropped; a dropped
    // one counts as drained once nothing before it waits.
    this.ticket = 0;
    this.dropped = 0;
    this.sent = 0;
    this.lastWarning = -Infinity;
    this.pool = Array.from({ length: STATUS_BUFFERS }, () => new ArrayBuffer(STATUS_LEN));
    // Frames since the last status, its phase kept so reports average
    // STATUS_PER_SECOND at any block size; the first block reports.
    this.sinceStatus = sampleRate / STATUS_PER_SECOND;
    this.apart = false;
    this.last = [0, 0, 0, 0];
    this.fault = undefined;
    this.port.onmessage = (e) => this.receive(e.data);
    const hello = this.x.confu_hello(this.web);
    this.port.postMessage({ type: 'hello', bytes: this.bytes(hello, this.u16(hello)) });
  }

  /** Makes the views on the engine's memory again after it grew. */
  views() {
    const buffer = this.x.memory.buffer;
    if (buffer === this.buffer) return;
    this.buffer = buffer;
    this.memory = new Uint8Array(buffer);
    this.words = new Uint32Array(buffer);
    this.floats = new Float32Array(buffer);
    this.outputs = [];
    for (let c = 0; ; c++) {
      const at = this.x.confu_output(this.web, c);
      if (!at) break;
      this.outputs.push(new Float32Array(buffer, at, this.block));
    }
    this.ears = [0, 1].map((side) => new Float32Array(buffer, this.x.confu_ear(this.web, side), this.block));
  }

  u16(at) {
    return this.memory[at] | (this.memory[at + 1] << 8);
  }

  /** A copy of `len` bytes of the engine's memory at `at`. */
  bytes(at, len) {
    return this.memory.slice(at, at + len).buffer;
  }

  /** Copies `bytes`, and `more` after them, to the engine's input; returns
   * their length. May grow the memory, so only on receipt or between blocks. */
  put(bytes, more = []) {
    const len = bytes.length + more.length;
    const at = this.x.confu_input(this.web, len);
    this.views();
    this.memory.set(bytes, at);
    this.memory.set(more, at + bytes.length);
    return len;
  }

  receive(m) {
    if (!this.web) return;
    if (m.type === 'close') {
      // A processor runs until it says it is done, connected or not. Its
      // instance and memory go with it; one that trapped is not called.
      this.web = 0;
      song.playing = false;
    } else if (m.type === 'take') {
      this.take = { id: m.id, bytes: new Uint8Array(m.bytes), at: 0 };
      this.x.confu_input(this.web, TAKE_PAGE_BYTES);
      this.views();
    } else if (m.type === 'page') {
      this.pages.push(m);
    } else if (m.type === 'pager') {
      this.pager = m.port ?? this.port;
      this.pager.onmessage = (e) => this.receive(e.data);
    } else if (m.type === 'edit' || m.type === 'load') {
      this.enqueue(m);
    } else if (m.type === 'underrun') {
      // The page does not know how long.
      this.x.confu_underrun(this.web, 0);
    } else if (m.type === 'settle') {
      this.x.confu_settle(this.web);
    } else if (m.type === 'mode') {
      this.x.confu_mode(this.web, m.mode);
    } else if (m.type === 'apart') {
      this.apart = m.apart;
      this.x.confu_apart(this.web, Number(m.apart));
    } else if (m.type === 'recycle' && m.buffer.byteLength === STATUS_LEN && this.pool.length < STATUS_BUFFERS) {
      this.pool.push(m.buffer);
    } else if (m.type === 'capture') {
      this.x.confu_capture(this.web, m.bars);
      this.views();
      if (m.bars) this.capture = { pool: Array.from({ length: CAPTURE_BUFFERS }, () => new Float32Array(2 * CAPTURE_FRAMES)), frames: 0, bars: [], last: m.bars < 0 };
    } else if (m.type === 'captured') {
      this.capture?.pool.push(new Float32Array(m.buffer));
    }
  }

  /** Adds what the block gave the take to the buffer under way, and posts
   * one that is full, or the last. A page that holds them all ends it. */
  listen() {
    const take = this.capture;
    if (!take) return;
    // What has played waits for the page.
    if (take.last && take.pool.length < 2) return;
    const at = this.x.confu_captured(this.web) >> 2;
    const samples = this.words[at] >> 2;
    const frames = this.words[at + 1];
    const bar = this.words[at + 2];
    if (take.frames + frames > CAPTURE_FRAMES) this.hand(false);
    const to = take.pool[0];
    if (!to) {
      this.x.confu_capture(this.web, 0);
      this.capture = undefined;
      this.port.postMessage({ type: 'captured', frames: 0, bars: [], over: true, short: true });
      return;
    }
    if (bar !== NO_BAR) take.bars.push([take.frames + bar, this.words[at + 3]]);
    for (let i = 0; i < 2 * frames; i++) to[2 * take.frames + i] = this.floats[samples + i];
    take.frames += frames;
    const over = this.words[at + 4];
    if (over) {
      this.hand(true, over);
      this.capture = undefined;
    }
  }

  /** Sends the page the MIDI of the block that ends at context frame `at`. */
  play(at) {
    const from = this.x.confu_midi(this.web);
    const count = this.words[from >> 2];
    if (count) this.port.postMessage({ type: 'midi', buffer: this.memory.slice(from + 4, from + 4 + 8 * count).buffer, at });
  }

  hand(over, how = 0) {
    const take = this.capture;
    const { buffer } = take.pool.shift();
    this.port.postMessage({ type: 'captured', buffer, frames: take.frames, bars: take.bars, over, whole: how === 1, short: how === 2 }, [buffer]);
    take.frames = 0;
    take.bars = [];
  }

  enqueue(m) {
    const bytes = new Uint8Array(m.bytes);
    if (m.type === 'edit' && m.key !== undefined) {
      // A preview replaces the one at the tail only: an edit between the
      // two may have read the earlier value.
      const tail = this.queue[this.queue.length - 1];
      if (tail?.key === m.key && tail.bytes.byteLength === bytes.byteLength) {
        tail.bytes = bytes;
        tail.ticket = m.ticket;
        return;
      }
      if (this.queue.length >= PREVIEW_EDITS || this.queuedBytes + bytes.byteLength > PREVIEW_BYTES) {
        this.dropped = Math.max(this.dropped, m.ticket);
        return;
      }
    }
    // One transaction may pass the byte limit on its own; the limit stops
    // more piling up behind it.
    const full = this.queue.length >= QUEUE_EDITS || (this.queue.length && this.queuedBytes + bytes.byteLength > QUEUE_BYTES);
    if (m.type === 'edit' && full) {
      this.dropped = Math.max(this.dropped, m.ticket);
      this.port.postMessage({ type: 'overflow' });
      return;
    }
    // Grow the input now, not in the render callback.
    this.x.confu_input(this.web, bytes.byteLength);
    this.views();
    this.queue.push({ type: m.type, bytes, key: m.key, ticket: m.ticket ?? 0, id: m.id });
    this.queuedBytes += bytes.byteLength;
  }

  warn() {
    if (currentTime - this.lastWarning < 1) return;
    this.lastWarning = currentTime;
    this.port.postMessage({ type: 'warning' });
  }

  /** Applies whole transactions in order, up to the block's budget. A
   * load parses its patch in one block and builds one module in each block
   * after; once it is in place, what followed it applies. */
  apply(offset) {
    let edits = 0;
    let bytes = 0;
    // Builds the next module of a load, or frees the graph the last one
    // replaced.
    const building = this.x.confu_stage(this.web);
    if (this.staging) {
      this.views();
      if (!building) {
        this.port.postMessage({ type: 'loaded', id: this.staging.id });
        this.staging = undefined;
      }
    }
    while (this.queue.length && !this.staging) {
      const m = this.queue[0];
      if (edits && (edits === BLOCK_EDITS || bytes + m.bytes.byteLength > BLOCK_BYTES)) break;
      this.queue.shift();
      this.queuedBytes -= m.bytes.byteLength;
      const len = this.put(m.bytes);
      if (m.type === 'load') {
        const why = this.x.confu_load(this.web, len);
        this.views();
        if (why) {
          this.port.postMessage({ type: 'rejected', id: m.id, bytes: this.bytes(this.x.confu_error(this.web), why) });
        } else {
          this.staging = m;
        }
      } else {
        if (this.x.confu_apply(this.web, len) !== len) this.warn();
        this.ticket = Math.max(this.ticket, m.ticket);
      }
      edits++;
      bytes += m.bytes.byteLength;
    }
    if (!this.queue.length && !this.staging) this.ticket = Math.max(this.ticket, this.dropped);
    if (this.ticket !== this.sent) {
      this.sent = this.ticket;
      this.port.postMessage({ type: 'drained', ticket: this.ticket, at: currentFrame + offset });
    }
  }

  /** Pays for one page per callback while the previous take still plays. */
  upload() {
    const take = this.take;
    if (!take) {
      const page = this.pages.shift();
      if (page) this.x.confu_page(this.web, this.put(new Uint8Array(page.name), page.sound && new Uint8Array(page.sound)));
      return;
    }
    const begin = take.at === 0;
    const end = Math.min(take.at + (begin ? TAKE_HEADER_BYTES : TAKE_PAGE_BYTES), take.bytes.length);
    const len = this.put(take.bytes.subarray(take.at, end));
    const why = this.x.confu_take(this.web, len, Number(begin));
    this.views();
    if (why || len === 0) {
      this.take = undefined;
      const bytes = why ? this.bytes(this.x.confu_error(this.web), why) : undefined;
      this.port.postMessage({ type: 'take-ready', id: take.id, bytes });
    } else {
      take.at = end;
    }
  }

  process([input], outputs) {
    if (!this.web) return false;
    const start = now();
    const out = outputs[Number(this.apart)];
    const frames = outputs[0][0]?.length ?? 0;
    // An engine that trapped is in an unknown state: this quantum fades
    // out, and the next raises the fault, so the page rebuilds against
    // silence rather than a step.
    if (this.fault !== undefined) throw this.fault;
    // Publish only completed callbacks. The current callback's status
    // work is included in its own timing, which the next report can read.
    this.report();
    for (let offset = 0; offset < frames; offset += this.block) {
      try {
        if (!offset) this.upload();
        this.apply(offset);
        this.hear(input, offset);
        this.render(out, offset, Math.min(frames - offset, this.block));
      } catch (error) {
        this.fault = error ?? new Error('faulted');
        this.fade(out, offset, frames);
        break;
      }
    }
    // The whole callback, beside the render alone (G3); it reaches the
    // page with the next status.
    this.x.confu_callback(this.web, frames, now() - start);
    return true;
  }

  /** Hands the engine the block of the device's input at `offset`: no sides
   * while none is connected. */
  hear(input, offset) {
    const sides = Math.min(input?.length ?? 0, this.ears.length);
    if (!sides) return;
    for (let c = 0; c < sides; c++) {
      const [from, to] = [input[c], this.ears[c]];
      for (let i = 0; i < to.length; i++) to[i] = from[offset + i] ?? 0;
    }
    this.x.confu_hear(this.web, sides);
  }

  render(out, offset, frames) {
    const start = now();
    const n = this.x.confu_process(this.web, frames);
    this.x.confu_timed(this.web, now() - start);
    const line = this.x.confu_line(this.web);
    song.playing = line !== -2;
    if (line >= 0) song.line = currentFrame + offset + line;
    this.listen();
    this.play(currentFrame + offset + n);
    for (let c = 0; c < out.length; c++) {
      const from = this.outputs[c];
      const to = out[c];
      if (from) for (let i = 0; i < n; i++) to[offset + i] = from[i];
    }
    if (n) for (let c = 0; c < this.last.length; c++) this.last[c] = out[c]?.[offset + n - 1] ?? 0;
    if (n < frames) this.fade(out, offset + n, offset + frames);
    this.sinceStatus += n;
    if (n) this.statusAt = currentFrame + offset + n;
  }

  report() {
    const every = sampleRate / STATUS_PER_SECOND;
    if (this.statusAt !== undefined && this.sinceStatus >= every && this.pool.length) {
      this.sinceStatus %= every;
      const buffer = this.pool.pop();
      const at = this.x.confu_status(this.web);
      new Uint8Array(buffer).set(this.memory.subarray(at, at + STATUS_LEN));
      this.port.postMessage({ type: 'status', buffer, at: this.statusAt }, [buffer]);
      for (let name; (name = this.x.confu_want(this.web)); ) {
        this.views();
        this.pager.postMessage({ type: 'want', name: this.bytes(name, NAME_BYTES) });
      }
      this.views();
    }
  }

  /** Ramps from the last sample heard to silence over `[from, to)`. */
  fade(out, from, to) {
    for (let c = 0; c < out.length; c++) {
      const last = this.last[c] ?? 0;
      for (let i = from; i < to; i++) out[c][i] = last * Math.max(0, 1 - (i - from + 1) / FADE_FRAMES);
    }
    const left = Math.max(0, 1 - (to - from) / FADE_FRAMES);
    for (let c = 0; c < this.last.length; c++) this.last[c] *= left;
  }
}

registerProcessor('confu', ConfuProcessor);
