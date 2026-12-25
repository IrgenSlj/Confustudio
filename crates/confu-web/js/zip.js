// A ZIP of files as they are, not compressed. Loaded on demand.

const TABLE = Uint32Array.from({ length: 256 }, (_, n) => {
  for (let bit = 0; bit < 8; bit++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
  return n;
});

/** The CRC-32 of `bytes`, after those that gave `before`. */
export function crc(bytes, before = 0) {
  let c = ~before;
  for (let i = 0; i < bytes.length; i++) c = TABLE[(c ^ bytes[i]) & 255] ^ (c >>> 8);
  return ~c >>> 0;
}

/** Little-endian numbers, each a value and its bytes. */
function packed(...fields) {
  const out = [];
  for (const [value, size] of fields) for (let i = 0; i < size; i++) out.push((value >>> (8 * i)) & 255);
  return Uint8Array.from(out);
}

export class Zip {
  constructor(now = new Date()) {
    this.parts = [];
    this.list = [];
    this.at = 0;
    this.time = (now.getHours() << 11) | (now.getMinutes() << 5) | (now.getSeconds() >> 1);
    this.date = ((now.getFullYear() - 1980) << 9) | ((now.getMonth() + 1) << 5) | now.getDate();
  }

  put(...parts) {
    this.parts.push(...parts);
  }

  /** Adds the file `name` made of `parts`, whose size and CRC are known. */
  add(name, parts, { size, crc }) {
    const text = new TextEncoder().encode(name);
    // Version 2.0, a name in UTF-8, stored; then its time, sums and sizes.
    const same = [[20, 2], [0x800, 2], [0, 2], [this.time, 2], [this.date, 2], [crc, 4], [size, 4], [size, 4], [text.length, 2], [0, 2]];
    this.put(packed([0x04034b50, 4], ...same), text, ...parts);
    this.list.push(packed([0x02014b50, 4], [20, 2], ...same, [0, 2], [0, 2], [0, 2], [0, 4], [this.at, 4]), text);
    this.at += 30 + text.length + size;
  }

  finish() {
    const files = this.list.length / 2;
    const length = this.list.reduce((n, part) => n + part.length, 0);
    const end = packed([0x06054b50, 4], [0, 2], [0, 2], [files, 2], [files, 2], [length, 4], [this.at, 4], [0, 2]);
    return new Blob([...this.parts, ...this.list, end], { type: 'application/zip' });
  }
}
