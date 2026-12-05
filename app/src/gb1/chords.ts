/**
 * Chord qualities a step can carry (song v13). Intervals are semitones from
 * the step's note, in the document's canonical form: ascending, distinct,
 * never 0, at most five, within two octaves either side (Rust `Step::chord`).
 */
/** `short` is the step screen's name: never ambiguous in capitals. */
export type ChordQuality = { id: string; short: string; label: string; intervals: readonly number[] };

export const CHORDS: readonly ChordQuality[] = [
  { id: 'maj', short: 'MAJ', label: 'Major', intervals: [4, 7] },
  { id: 'min', short: 'MIN', label: 'Minor', intervals: [3, 7] },
  { id: 'sus2', short: 'SUS2', label: 'Sus 2', intervals: [2, 7] },
  { id: 'sus4', short: 'SUS4', label: 'Sus 4', intervals: [5, 7] },
  { id: 'dim', short: 'DIM', label: 'Dim', intervals: [3, 6] },
  { id: 'aug', short: 'AUG', label: 'Aug', intervals: [4, 8] },
  { id: '5', short: '5TH', label: 'Power', intervals: [7, 12] },
  { id: '6', short: '6', label: '6', intervals: [4, 7, 9] },
  { id: 'm6', short: 'MIN6', label: 'Minor 6', intervals: [3, 7, 9] },
  { id: '7', short: '7', label: '7', intervals: [4, 7, 10] },
  { id: 'maj7', short: 'MAJ7', label: 'Major 7', intervals: [4, 7, 11] },
  { id: 'm7', short: 'MIN7', label: 'Minor 7', intervals: [3, 7, 10] },
  { id: 'm7b5', short: 'MIN7B5', label: 'Half-dim', intervals: [3, 6, 10] },
  { id: '9', short: '9', label: '9', intervals: [4, 7, 10, 14] },
  { id: 'maj9', short: 'MAJ9', label: 'Major 9', intervals: [4, 7, 11, 14] },
  { id: 'm9', short: 'MIN9', label: 'Minor 9', intervals: [3, 7, 10, 14] },
  { id: 'm11', short: 'MIN11', label: 'Minor 11', intervals: [3, 7, 10, 14, 17] },
];

/** The quality whose intervals are exactly `chord`; `'none'` for no chord,
 * `'custom'` for a chord saved by something else (an import, a later UI). */
export function chordId(chord: readonly number[] | undefined): string {
  if (!chord || chord.length === 0) return 'none';
  return CHORDS.find((c) => c.intervals.length === chord.length && c.intervals.every((n, i) => n === chord[i]))?.id ?? 'custom';
}

/** Short screen label: `''` for none. */
export function chordLabel(chord: readonly number[] | undefined): string {
  const id = chordId(chord);
  if (id === 'none') return '';
  return CHORDS.find((c) => c.id === id)?.short ?? 'CHORD';
}
