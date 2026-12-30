// M4A files with plain AAC as a deck plays them in pages (long.js). Loaded on
// demand.

import { compressed, takes } from './packets.js';
import { join, letters, read, text, words } from './pcm.js';
import { AAC as RATES } from './take.js';

/** Frames of a packet. */
const LENGTH = 1024;
/** Bytes the boxes that tell of the sound may have, a cover picture with
 * them, and packets that twenty minutes at the highest rate have. */
const [MOST_TOLD, MOST_PACKETS] = [1 << 26, 120_000];

const u32 = (b, at) => ((b[at] << 24) | (b[at + 1] << 16) | (b[at + 2] << 8) | b[at + 3]) >>> 0;
const u64 = (b, at) => u32(b, at) * 2 ** 32 + u32(b, at + 4);
const kindAt = (b, at) => text(b.subarray(at + 4, at + 8));

/** The box whose first 16 bytes are at `b[at]`: how long it and its head are,
 * `rest` where it goes on to the end. */
function sizeAt(b, at, rest) {
  const size = u32(b, at);
  if (size === 1) return [u64(b, at + 8), 16];
  return [size || rest, 8];
}

/** The boxes in `b`, each kind's one after the other. */
function boxes(b) {
  const all = {};
  for (let at = 0; at + 8 <= b.length;) {
    const [size, head] = sizeAt(b, at, b.length - at);
    if (size < head) break;
    (all[kindAt(b, at)] ??= []).push(b.subarray(at + head, at + size));
    at += size;
  }
  return all;
}

/** The first box down `path` in `b`; an empty one where there is none. */
const inside = (b, ...path) => path.reduce((box, kind) => boxes(box)[kind]?.[0] ?? new Uint8Array(0), b);

/** The box `moov` of `file`, which tells of its sound. */
async function told(file) {
  // The sound itself may come before it.
  for (let at = 0, n = 0; at + 8 <= file.size && n < 256; n++) {
    const b = await read(file, at, at + 16);
    if (at === 0 && kindAt(b, 0) !== 'ftyp') return undefined;
    const [size, head] = sizeAt(b, 0, file.size - at);
    if (size < head) return undefined;
    if (kindAt(b, 0) === 'moov') return size <= MOST_TOLD ? read(file, at + head, at + size) : undefined;
    at += size;
  }
  return undefined;
}

/** How the decoder is told of the sound, by the box `esds`: its descriptors
 * lie in each other, a tag and a length of up to four bytes before each. */
function setup(esds) {
  for (let at = 4; at < esds.length;) {
    const tag = esds[at++];
    let size = 0;
    for (let i = 0, more = true; more && i < 4; i++) {
      size = (size << 7) | (esds[at] & 127);
      more = esds[at++] > 127;
    }
    if (tag === 5) return esds.slice(at, at + size);
    if (tag === 3) {
      const flags = esds[at + 2];
      at += 3 + (flags & 128 && 2) + (flags & 64 && 1 + esds[at + 3]) + (flags & 32 && 2);
    } else at += tag === 4 ? 13 : size;
  }
  return new Uint8Array(0);
}

/** The rate and channels of the plain AAC that `asc` sets a decoder up for;
 * none for another kind, or a low rate, which may hide one: browsers do not
 * agree on those. */
function plain(asc) {
  const rate = RATES[((asc[0] & 7) << 1) | (asc[1] >> 7)];
  const channels = (asc[1] >> 3) & 15;
  // A second half of the sound, told apart, is of the other kind.
  const more = asc[2] === 0x56 && asc[3] === 0xe5 && asc[4] > 127;
  return asc[0] >> 3 === 2 && rate > 24_000 && (channels === 1 || channels === 2) && !more ? { rate, channels } : undefined;
}

/** Where each packet lies by the sample table `stbl`. */
function packets(stbl) {
  const { stsz, stsc, stco, co64 } = Object.fromEntries(Object.entries(boxes(stbl)).map(([kind, [first]]) => [kind, first]));
  if (!stsz || !stsc || !(stco || co64)) return [];
  const [same, count] = [u32(stsz, 4), u32(stsz, 8)];
  const chunks = Math.min(u32(stco ?? co64, 4), MOST_PACKETS);
  const starts = [];
  if (count > MOST_PACKETS) return starts;
  for (let chunk = 0, run = 0; chunk < chunks && starts.length < count; chunk++) {
    // Runs of chunks with as many packets each, by the first one's number.
    while (8 + 12 * (run + 1) < stsc.length && u32(stsc, 8 + 12 * (run + 1)) <= chunk + 1) run++;
    let at = stco ? u32(stco, 8 + 4 * chunk) : u64(co64, 8 + 8 * chunk);
    for (let i = u32(stsc, 12 + 12 * run); i > 0 && starts.length < count; i--) {
      const end = at + (same || u32(stsz, 12 + 4 * starts.length));
      starts.push({ at, end });
      at = end;
    }
  }
  return starts;
}

/** The frames before the sound and of it, of `all` there are: by the tag that
 * the encoder of a phone or a library writes, else by the edit list. */
function lies(moov, trak, all, rate) {
  const tag = /iTunSMPB[^]{16,40}? [0-9A-F]{8} ([0-9A-F]{8}) [0-9A-F]{8} ([0-9A-F]{16})/.exec(new TextDecoder('latin1').decode(inside(moov, 'udta')));
  if (tag) return tag.slice(1).map((x) => parseInt(x, 16));
  const elst = inside(trak, 'edts', 'elst');
  const [wide, scale] = [elst[0] === 1, inside(moov, 'mvhd')];
  for (let i = 0, at = 8; i < u32(elst, 4) && at < elst.length; i++, at += wide ? 20 : 12) {
    const [time, before] = wide ? [u64(elst, at), u64(elst, at + 8)] : [u32(elst, at), u32(elst, at + 4)];
    // The first may be no more than a wait.
    if (before < 2 ** 31) return [before, Math.round((time * rate) / u32(scale, scale[0] === 1 ? 20 : 12)) || all];
  }
  return [0, all];
}

const configOf = ({ rate, channels, head }) => ({ codec: 'mp4a.40.2', sampleRate: rate, numberOfChannels: channels, description: head.slice(12) });

/** The sound of the M4A `file`; none for a file that is not one, whose sound is
 * of another kind, or where the browser does not decode a few packets of it. */
export async function open(file) {
  const moov = await told(file);
  const trak = moov && boxes(moov).trak?.find((b) => text(inside(b, 'mdia', 'hdlr').subarray(8, 12)) === 'soun');
  if (!trak) return undefined;
  const [mdia, stbl] = [inside(trak, 'mdia'), inside(trak, 'mdia', 'minf', 'stbl')];
  const entry = inside(stbl, 'stsd').subarray(8);
  if (kindAt(entry, 0) !== 'mp4a') return undefined;
  const asc = setup(inside(entry.subarray(36), 'esds'));
  const known = plain(asc);
  const [mdhd, stts] = [inside(mdia, 'mdhd'), inside(stbl, 'stts')];
  // Its clock counts frames, and each packet has as many.
  if (!known || u32(mdhd, mdhd[0] === 1 ? 20 : 12) !== known.rate || u32(stts, 12) !== LENGTH) return undefined;
  const starts = packets(stbl);
  if (!starts.length || starts.some(({ at, end }) => !(end > at && end <= file.size))) return undefined;
  const [before, length] = lies(moov, trak, starts.length * LENGTH, known.rate);
  const frames = Math.min(length, starts.length * LENGTH - before);
  const head = join(letters('m4a '), words(before, LENGTH), asc);
  if (!(frames > 0) || !(await takes(configOf({ ...known, head })))) return undefined;
  return { file, head, ...known, frames, starts, size: 2 * file.size };
}

/** Packets do not say where they end: `kept` has how many there are and how
 * long each is first. */
async function gather(file, list) {
  const parts = [words(list.length, ...list.map(({ at, end }) => end - at))];
  for (let i = 0; i < list.length;) {
    let last = i;
    while (list[last + 1]?.at === list[last].end) last++;
    parts.push(await read(file, list[i].at, list[last].end));
    i = last + 1;
  }
  return join(...parts);
}

function split(kept) {
  const count = new Uint32Array(kept.slice(0, 4).buffer)[0];
  let at = 4 + 4 * count;
  return Array.from(new Uint32Array(kept.slice(4, at).buffer), (length) => kept.subarray(at, (at += length)));
}

/** A packet leans on the one before it alone, and no decoder is late. */
export const { record, page, piece } = compressed({ runUp: 2, configOf, gather, split, lateness: () => 0 });
