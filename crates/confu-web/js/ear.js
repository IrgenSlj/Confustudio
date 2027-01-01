// The microphone's worklet: posts what comes in as interleaved stereo, a
// buffer at a time, with the loudest sample in it. It plays nothing. While
// the song plays, it begins and ends on a bar line.

/** Frames a buffer holds (`CAPTURE_FRAMES` in host.js), and the buffers it
 * begins with; the page sends each back. */
const FRAMES = 4096;
const BUFFERS = 4;
/** Where the song is, as worklet.js says. */
const song = (globalThis.song ??= { playing: false, line: -1 });

class Ear extends AudioWorkletProcessor {
  /** What leaves the context comes back `late` frames later. A tap up to
   * `grace` frames after a bar line means that line. */
  constructor({ processorOptions: { late, grace } }) {
    super();
    Object.assign(this, { late, grace });
    this.pool = Array.from({ length: BUFFERS }, () => new Float32Array(2 * FRAMES));
    // In the buffer, since the last one, and in the recording.
    this.frames = this.since = this.total = 0;
    this.peak = 0;
    // The recording's frame that the last bar begins at, where it began on
    // a line.
    this.bar = undefined;
    this.waits = true;
    this.port.onmessage = ({ data }) => {
      if (data.buffer) this.pool.push(new Float32Array(data.buffer));
      else this.tapped = data;
    };
  }

  hand(over, cut = 0) {
    const { frames, peak, waits, ends } = this;
    const samples = this.pool.shift() ?? new Float32Array(2 * FRAMES);
    this.port.postMessage({ buffer: samples.buffer, frames, peak, waits, ends, over, cut }, [samples.buffer]);
    this.frames = this.since = this.peak = 0;
    return !over;
  }

  /** Where in a block of `n` a bar line comes in, if one does. */
  line(n) {
    const at = song.line + this.late - currentFrame;
    if (song.line === this.last || at <= -n || at >= n) return undefined;
    this.last = song.line;
    return Math.max(at, 0);
  }

  process([[left, right = left]]) {
    const { tapped } = this;
    this.tapped = undefined;
    // The page tapped to end it: at once, or with the bar under way.
    if (tapped) {
      const past = this.total - this.bar;
      if (tapped.now || this.ends || this.waits || !song.playing || !(past >= 0)) return this.hand(true);
      if (this.bar && past < this.grace) return this.hand(true, past);
      this.ends = true;
      this.hand(false);
    }
    if (this.ends && !song.playing) return this.hand(true);
    // Nothing comes in before the microphone has begun.
    if (!left) return true;
    const line = song.playing ? this.line(left.length) : undefined;
    let [from, to] = [0, left.length];
    if (this.waits) {
      if (song.playing) from = line ?? to;
      this.waits = from === to;
      if (!this.waits && song.playing) this.bar = 0;
    } else if (line !== undefined && this.bar !== undefined) {
      if (this.ends) to = line;
      else this.bar = this.total + line;
    }
    if (this.frames + left.length > FRAMES) this.hand(false);
    if (!this.pool.length) this.pool.push(new Float32Array(2 * FRAMES));
    const into = this.pool[0];
    let { frames, peak } = this;
    for (let i = 0; i < left.length; i++) {
      const l = left[i];
      const r = right[i];
      if (l > peak || -l > peak) peak = l < 0 ? -l : l;
      if (r > peak || -r > peak) peak = r < 0 ? -r : r;
      if (i < from || i >= to) continue;
      into[2 * frames] = l;
      into[2 * frames + 1] = r;
      frames++;
    }
    this.total += frames - this.frames;
    this.frames = frames;
    this.peak = peak;
    this.since += left.length;
    if (this.ends && line !== undefined) return this.hand(true);
    // Waiting, it still says how loud it is.
    if (this.since >= FRAMES) this.hand(false);
    return true;
  }
}

registerProcessor('confu-ear', Ear);
