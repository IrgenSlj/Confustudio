// The owner's instrument artworks: each instrument face carries its print in
// the small top plate (title decals and audition key), as the pedals carry
// theirs, and the instrument picker reuses them as its tiles.
import type { FaceKit } from './faces';
import piano from './design/faces/art/piano.webp';
import monoceros from './design/faces/art/monoceros.webp';
import polypragmon from './design/faces/art/polypragmon.webp';
import acidlove from './design/faces/art/acidlove.webp';

export interface FaceArt {
  src: string;
  /** What the print shows, for the picker tile's description. */
  alt: string;
  /** The part of the print to keep in a crop (CSS object-position). */
  focus: string;
  /** The print is dark at the top, so plate keys and decals need no extra shade. */
  dark: boolean;
}

export const FACE_ART: Record<FaceKit, FaceArt> = {
  piano: { src: piano, alt: 'A theatre stage under spotlights', focus: '50% 30%', dark: true },
  mono: { src: monoceros, alt: 'A charging rhino', focus: '62% 48%', dark: true },
  poly: { src: polypragmon, alt: 'An archer drawing a bow', focus: '58% 40%', dark: false },
  acid: { src: acidlove, alt: 'A melting smiley beside a heart', focus: '68% 42%', dark: false },
};
