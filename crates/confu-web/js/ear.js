// The microphone's worklet: posts what comes in as interleaved stereo, a
// buffer at a time, with the loudest sample in it. It plays nothing.

/** Frames a buffer holds (`CAPTURE_FRAMES` in host.js), and the buffers it
 * begins with; the page sends each back. */
const FRAMES = 4096;
const BUFFERS = 4;

class Ear extends AudioWorkletProcessor {
  constructor() {
    super();
    this.pool = Array.from({ length: BUFFERS }, () => new Float32Array(2 * FRAMES));
    this.frames = 0;
    this.peak = 0;
    this.port.onmessage = ({ data }) => {
      if (data.buffer) this.pool.push(new Float32Array(data.buffer));
      else this.over = true;
    };
  }

  hand(over) {
    const samples = this.pool.shift() ?? new Float32Array(2 * FRAMES);
    this.port.postMessage({ buffer: samples.buffer, frames: this.frames, peak: this.peak, over }, [samples.buffer]);
    this.frames = this.peak = 0;
  }

  process([[left, right = left]]) {
    if (this.over) {
      this.hand(true);
      return false;
    }
    // Nothing comes in before the microphone has begun.
    if (!left) return true;
    if (this.frames + left.length > FRAMES) this.hand(false);
    if (!this.pool.length) this.pool.push(new Float32Array(2 * FRAMES));
    const to = this.pool[0];
    for (let i = 0; i < left.length; i++) {
      const [l, r] = [left[i], right[i]];
      to[2 * (this.frames + i)] = l;
      to[2 * (this.frames + i) + 1] = r;
      this.peak = Math.max(this.peak, Math.abs(l), Math.abs(r));
    }
    this.frames += left.length;
    return true;
  }
}

registerProcessor('confu-ear', Ear);
