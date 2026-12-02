import type { Track } from './controls';

/** The Band: one dot character per track, drawn on a canvas. Each member
 * is an ellipse of square dots with the track's light on its head, two eyes,
 * ember cheeks and a mouth that opens while its note sounds. Ported from the
 * touchscreen handoff v2 (`drawChar`), with the same proportions. */

export const BAND = {
  glass: '#0f0c0b',
  warm: '#fff3e0',
  sand: '#f2c48d',
  dim: '#b8ad9f',
  ember: '#ff4422',
} as const;

/** Member shapes in dots: kick, snare, clap, hat, open hat, bass, lead. */
const DIMS: readonly [number, number][] = [[13, 11], [11, 11], [9, 12], [9, 6], [9, 9], [15, 9], [7, 10]];
/** Drum notes (kick, snare, hat, open, clap) to member shapes. */
const DRUM_MEMBER = [0, 1, 3, 4, 2];

/** The member a track plays as: its drum voice, or bass below the root
 * octave and lead above it. */
export function memberOf(track: Track): number {
  if (track.kind === 'drum') return DRUM_MEMBER[track.note] ?? 0;
  return track.root < 0 ? 5 : 6;
}

export type Pose = {
  /** Hit energy 0–1: squash, hop and spikes. */
  k?: number;
  muted?: boolean;
  /** Pixels above the ground. */
  lift?: number;
  stretch?: number;
  /** No squash (calm mode, or a member that should hold still). */
  still?: boolean;
  /** Eyes: -1 left … 1 right. */
  look?: number;
  blink?: boolean;
  mouth?: boolean | 'o';
  alpha?: number;
  /** Radians. */
  tilt?: number;
};

const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
const alpha = (hex: string, a: number) => `${hex}${Math.round(clamp(a, 0, 1) * 255).toString(16).padStart(2, '0')}`;

/** Draws one member standing on `ground` at `cx`, with dots `c` px apart. */
export function drawMember(ctx: CanvasRenderingContext2D, member: number, cx: number, ground: number, c: number,
  light: string, pose: Pose = {}, calm = false) {
  const k = pose.k ?? 0;
  const muted = !!pose.muted;
  let [w, h] = DIMS[member] ?? DIMS[0]!;
  let lift = pose.lift ?? 0;
  if (pose.stretch) h *= 1 + pose.stretch * 0.25;
  if (!calm && !muted && !pose.still) {
    if (member === 3) lift += 3 * k * c;
    else { w *= 1 + 0.28 * k; h *= 1 - 0.28 * k; }
  }
  if (muted) h *= 0.82;
  ctx.save();
  ctx.translate(cx, ground - lift);
  if (pose.tilt) ctx.rotate(pose.tilt);
  ctx.globalAlpha *= (pose.alpha ?? 1) * (muted ? 0.45 : 1);
  const top = -h * c;
  const rx = w / 2;
  const ry = h / 2;
  // Body: rows of dots inside the ellipse.
  ctx.fillStyle = BAND.warm;
  for (let r = 0; r < Math.ceil(h); r++) {
    const dy = (r + 0.5 - ry) / ry;
    if (dy < -1 || dy > 1) continue;
    const half = rx * Math.sqrt(1 - dy * dy);
    for (let q = Math.round(-half); q < Math.round(half); q++) ctx.fillRect(q * c + 0.4, top + r * c + 0.4, c - 0.8, c - 0.8);
  }
  // The track's light on the head.
  ctx.fillStyle = light;
  ctx.fillRect(-c / 2, top - c * 1.6, c, c);
  // Eyes.
  const ey = top + Math.round(h * 0.36) * c;
  const ex = Math.max(1, Math.round(w * 0.22));
  const lk = Math.round(clamp(pose.look ?? 0, -1, 1));
  ctx.fillStyle = BAND.glass;
  if (muted || pose.blink) {
    ctx.fillRect((-ex - 1 + lk) * c, ey + c * 0.3, c * 2, c * 0.5);
    ctx.fillRect((ex - 1 + lk) * c, ey + c * 0.3, c * 2, c * 0.5);
  } else {
    ctx.fillRect((-ex + lk) * c, ey, c, c);
    ctx.fillRect((ex - 1 + lk) * c, ey, c, c);
  }
  // Mouth while the note sounds (or a yawn).
  if (!muted && (k > 0.4 || pose.mouth)) ctx.fillRect(-c, top + Math.round(h * 0.66) * c, c * 2, c * (pose.mouth === 'o' ? 1.4 : 1));
  // Cheeks.
  ctx.fillStyle = alpha(BAND.ember, muted ? 0.5 : 0.9);
  const cheek = top + Math.round(h * 0.55) * c;
  ctx.fillRect((-rx + 1) * c, cheek, c, c * 0.7);
  ctx.fillRect((rx - 2) * c, cheek, c, c * 0.7);
  // Accents on a strong hit: snare sparks, clap hands, open-hat hair.
  if (!muted && !calm && k > 0.3) {
    ctx.fillStyle = alpha(BAND.ember, 0.8);
    if (member === 1) {
      ctx.fillRect((-rx - 1) * c, top - c, c, c); ctx.fillRect(rx * c, top - c, c, c);
      ctx.fillRect((-rx - 2) * c, top - 2 * c, c, c); ctx.fillRect((rx + 1) * c, top - 2 * c, c, c);
    }
    if (member === 2) { ctx.fillRect((-rx - 3) * c, (-h * c) / 2, c * 2, c); ctx.fillRect((rx + 1) * c, (-h * c) / 2, c * 2, c); }
    if (member === 4) {
      ctx.fillStyle = BAND.warm;
      for (const dx of [-2, 0, 2]) ctx.fillRect(dx * c, top - (2 + Math.round(3 * k)) * c, c * 0.8, Math.round(2 + 3 * k) * c);
    }
  }
  if (muted) {
    const drift = calm ? 0 : (performance.now() / 1400) % 1;
    ctx.globalAlpha = 0.7;
    ctx.fillStyle = BAND.dim;
    ctx.font = `700 ${Math.max(11, c * 3)}px ui-monospace, monospace`;
    ctx.fillText('z', (rx + 1) * c, top - (2 + drift * 4) * c);
  }
  ctx.restore();
}

/** Hit energy from the time of the last hit: a 160 ms decay. */
export function hitEnergy(age: number) {
  return age < 0 ? 0 : Math.exp(-age / 0.16);
}

/** Every 5.3 s each member blinks once, out of step with the others. */
export function idleBlink(member: number, seconds: number) {
  return ((seconds + member * 1.7) % 5.3) < 0.14;
}
