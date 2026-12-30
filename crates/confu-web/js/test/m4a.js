// M4A files to test with, round given packets, laid out as others lay them.

const bytes = (...parts) => new Uint8Array(parts.flatMap((x) => (typeof x === 'string' ? [...x].map((c) => c.charCodeAt(0)) : [...x])));
const u32 = (...all) => all.flatMap((n) => [n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255]);
const u64 = (n) => u32(Math.floor(n / 2 ** 32), n % 2 ** 32);
const box = (kind, ...parts) => {
  const all = bytes(...parts);
  return bytes(u32(8 + all.length), kind, all);
};

/** How a decoder is set up for plain AAC of `rate`. */
export const plain = (rate, channels) => {
  const index = [96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050].indexOf(rate);
  return [0x10 | (index >> 1), ((index & 1) << 7) | (channels << 3)];
};

/** An M4A of `packets`, in chunks of `runs` of them by turns. Its encoder says
 * how much silence it put `before` and `after` the sound by the `tag` of a
 * library, or by the `edit` list. `last`: what tells of the sound comes after
 * it. `video` lies between the chunks and has a track before the sound's.
 * `wide`: numbers of 64 bits. `told`: what stands where a decoder is told of
 * the sound. */
export function m4a(packets, { rate = 48_000, channels = 2, before = 1024, after = 0, runs = [3], tag, edit = !tag, last, video, wide, cover = 0,
  asc = plain(rate, channels), told = undefined, kind = 'mp4a', scale = rate, movie = 1000, step = 1024 } = {}) {
  const chunks = [];
  for (let n = 0; n < packets.length; n += runs[(chunks.length - 1) % runs.length]) chunks.push(packets.slice(n, n + runs[chunks.length % runs.length]));
  const frames = packets.length * 1024 - before - after;
  const describe = told ?? bytes([3, 0x80, 0x80, 0x80, 25 + asc.length, 0, 1, 0, 4, 17 + asc.length, 0x40, 0x15, 0, 0, 0], u32(128_000, 128_000), [5, 0x80, 0x80, asc.length], asc, [6, 1, 2]);
  const long = wide ? u64 : (n) => u32(n);
  const track = (type, ...rest) => box('trak', box('tkhd', new Uint8Array(84)), ...rest, box('mdia',
    box('mdhd', wide ? [1, 0, 0, 0, ...new Array(16).fill(0)] : new Array(12).fill(0), u32(scale), long(packets.length * 1024), u32(0)),
    box('hdlr', new Uint8Array(8), type, new Uint8Array(13)), table(type)));
  const table = (type) => type !== 'soun' ? box('minf', box('stbl', box('stsz', u32(0, 9, 9)))) : box('minf', box('smhd', u32(0, 0)), box('stbl',
    box('stsd', u32(0, 1), box(kind, new Array(6).fill(0), [0, 1], new Array(8).fill(0), [0, channels, 0, 16], u32(0), u32(rate * 65_536), box('esds', u32(0), describe))),
    box('stts', u32(0, 1, packets.length, step)),
    box('stsc', u32(0, chunks.length), ...chunks.map((chunk, i) => u32(i + 1, chunk.length, 1))),
    box('stsz', u32(0, 0, packets.length), ...packets.map((p) => u32(p.length))),
    box(wide ? 'co64' : 'stco', u32(0, chunks.length), ...starts.map((at) => long(at)))));
  const words = (n, digits = 8) => ` ${n.toString(16).toUpperCase().padStart(digits, '0')}`;
  const said = tag ? box('udta', box('meta', u32(0), box('ilst', box('covr', new Uint8Array(cover)), box('----', box('mean', u32(0), 'com.library'), box('name', u32(0), 'iTunSMPB'),
    box('data', u32(1, 0), words(0), words(before), words(after), words(frames, 16), words(0)))))) : [];
  const time = Math.ceil((frames * movie) / rate);
  const list = edit ? box('edts', box('elst', wide ? [1, 0, 0, 0] : u32(0), u32(2), long(20), wide ? u32(0xffffffff, 0xffffffff) : u32(0xffffffff), u32(65_536), long(time), long(before), u32(65_536))) : [];
  const starts = chunks.map(() => 0);
  const moov = () => box('moov', box('mvhd', u32(0, 0, 0, movie), new Uint8Array(80)), video ? track('vide') : [], track('soun', list), said);
  const type = box('ftyp', 'M4A ', u32(0));
  const pad = video ? new Uint8Array(500).fill(0x21) : new Uint8Array(0);
  const sound = bytes(...chunks.flatMap((chunk) => [pad, ...chunk]));
  const from = type.length + (last ? 0 : moov().length) + (wide ? 16 : 8);
  chunks.reduce((at, chunk, i) => (starts[i] = at + pad.length) + chunk.reduce((n, p) => n + p.length, 0), from);
  const mdat = wide ? [bytes(u32(1), 'mdat', u64(16 + sound.length)), sound] : [box('mdat', sound)];
  return new File([type, ...(last ? [...mdat, moov()] : [moov(), ...mdat])], 'mix.m4a');
}
