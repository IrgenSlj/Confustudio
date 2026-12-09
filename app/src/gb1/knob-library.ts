export const KNOB_MARKS = '①②③④⑤⑥';
const STORAGE = 'confu.gb1.knob-caps.v1';
const SHARE_FORMAT = 'confu.cap-art/1';
const MAX_IMAGE_BYTES = 180_000;
const MAX_SHARE_BYTES = 250_000;
export const MAX_IMPORTED = 12;

type CapRecipe = {
  id: string; name: string; description?: string; kind: string; author: string;
  value?: { mode: string; steps?: number };
  parts?: { cutaway?: { layers?: [number, string][] }; material?: { color?: string }; print?: { color?: string } }[];
};
/** How a cap shows its value: it turns, shows a die face, or opens a slice. */
export type CapMotion =
  | { mode: 'faces'; steps: number; body: string; pips: string }
  | { mode: 'cutaway'; layers: [number, string][] };
/** The synths' own dials, by face kit. */
export const DIALS = ['classic', 'acid', 'mono', 'poly', 'piano'] as const;
export type Dial = typeof DIALS[number];
type NativeCap = { id: 'factory' | 'round' | 'wing' | `dial-${Dial}`; name: string; kind: 'native' };
/** The synth dial a cap draws, if it is one. */
export const dialOf = (cap: KnobCap | undefined): Dial | null =>
  cap?.kind === 'native' && cap.id.startsWith('dial-') ? cap.id.slice(5) as Dial : null;
type ArtworkCap = {
  id: string;
  name: string;
  kind: 'art';
  art: string;
  author?: string | undefined;
  angle?: number | undefined;
  description?: string | undefined;
  motion?: CapMotion | undefined;
  /** The round body's radius and centre height in the 200-unit art, so the
   * body, not the whole picture, fills the LED ring; wings and pointers
   * hang over the dots. */
  body?: readonly [radius: number, cy: number] | undefined;
};
type ImportedCap = ArtworkCap & { id: `custom-${string}` };
export type KnobCap = NativeCap | ArtworkCap;
export type KnobPreferences = {
  slots: string[];
  imported: ImportedCap[];
  /** Caps chosen for a synth's or pedal's own knobs: module → knob → cap. */
  devices?: Record<string, Record<string, string>>;
};

/** A device knob's key: EQ band knobs share one per role (`b4_gain` → `b_gain`). */
export function knobKey(param: string): string {
  return param.replace(/^b\d_/, 'b_');
}

const recipes = import.meta.glob<CapRecipe>('./design/caps/*/cap.json', { eager: true, import: 'default' });
const artwork = import.meta.glob<string>('./design/caps/*/art.svg', { eager: true, import: 'default', query: '?url' });
// The supplied portraits show these cap pointers at their demo positions.
const referenceAngles: Record<string, number> = {
  'chicken-head': -54, 'glazed-donut': -18.9, 'hifi-white': -18.9, jukebox: 32.4,
  'liquid-glass': 32.4, lollipop: 13.5, 'see-through': 13.5, 'studio-phenolic': 32.4,
};
/** Measured from each art.svg's body circle. */
const bodies: Record<string, readonly [number, number]> = {
  'chicken-head': [46, 100], flywheel: [66, 100], 'glazed-donut': [58, 100], 'hifi-white': [50, 100], jawbreaker: [54, 100],
  jukebox: [57, 100], 'liquid-glass': [56, 100], lollipop: [54, 100], macaron: [52, 96], maglev: [48, 88], marble: [46, 94],
  mercury: [53, 100], 'see-through': [54, 100], 'studio-phenolic': [55, 100],
};
export const factoryCaps: KnobCap[] = [
  { id: 'factory', name: 'Factory', kind: 'native' },
  { id: 'round', name: 'Studio Round', kind: 'native' },
  { id: 'wing', name: 'Studio Wing', kind: 'native' },
  { id: 'dial-classic', name: 'Synth Dial', kind: 'native' },
  { id: 'dial-acid', name: 'Acid Dial', kind: 'native' },
  { id: 'dial-mono', name: 'Mono Dial', kind: 'native' },
  { id: 'dial-poly', name: 'Poly Dial', kind: 'native' },
  { id: 'dial-piano', name: 'Piano Dial', kind: 'native' },
  ...Object.entries(recipes).map(([path, recipe]): ArtworkCap => ({
    id: recipe.id, name: recipe.name, description: recipe.description, kind: 'art', author: recipe.author,
    art: artwork[path.replace('cap.json', 'art.svg')]!,
    angle: recipe.kind !== 'button' && recipe.value?.mode === 'rotate' ? referenceAngles[recipe.id] ?? 0 : undefined,
    motion: motionOf(recipe),
    body: bodies[recipe.id],
  })).sort((a, b) => a.name.localeCompare(b.name)),
];

function motionOf(recipe: CapRecipe): CapMotion | undefined {
  const part = recipe.parts?.[0];
  if (recipe.value?.mode === 'faces') {
    return { mode: 'faces', steps: Math.max(2, Math.min(6, recipe.value.steps ?? 6)),
      body: part?.material?.color ?? '#f7f3ea', pips: part?.print?.color ?? '#26262a' };
  }
  const layers = part?.cutaway?.layers;
  if (recipe.value?.mode === 'cutaway' && layers?.length) return { mode: 'cutaway', layers };
  return undefined;
}

function text(value: unknown, limit: number): string {
  return typeof value === 'string' ? value.trim().slice(0, limit) : '';
}

function checkArtwork(art: unknown): art is string {
  if (typeof art !== 'string' || art.length > MAX_SHARE_BYTES || !/^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/.test(art)) return false;
  const encoded = art.slice('data:image/png;base64,'.length);
  if (Math.floor(encoded.length * 3 / 4) > MAX_IMAGE_BYTES + 2) return false;
  try {
    const header = atob(encoded.slice(0, 32));
    if (header.length !== 24 || !header.startsWith('\x89PNG\r\n\x1a\n') || header.slice(12, 16) !== 'IHDR') return false;
    const dimension = (offset: number) => header.charCodeAt(offset) * 16777216 + header.charCodeAt(offset + 1) * 65536
      + header.charCodeAt(offset + 2) * 256 + header.charCodeAt(offset + 3);
    const width = dimension(16);
    return width > 0 && width <= 512 && width === dimension(20);
  } catch { return false; }
}

function importedCap(value: unknown): value is ImportedCap {
  if (!value || typeof value !== 'object') return false;
  const cap = value as Partial<ImportedCap>;
  return cap.kind === 'art' && typeof cap.id === 'string' && /^custom-[0-9a-f-]{36}$/.test(cap.id)
    && typeof cap.name === 'string' && cap.name.trim().length > 0 && cap.name.length <= 40 && checkArtwork(cap.art);
}

export function loadKnobs(): KnobPreferences {
  const fallback: KnobPreferences = { slots: Array(KNOB_MARKS.length).fill('factory'), imported: [] };
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE) ?? 'null') as Partial<KnobPreferences> | null;
    if (!saved) return fallback;
    const imported = Array.isArray(saved.imported)
      ? saved.imported.filter(importedCap).slice(0, MAX_IMPORTED).map(({ id, name, kind, art, author }): ImportedCap =>
        ({ id, name, kind, art, author: text(author, 60) || undefined, angle: 0 }))
      : [];
    const ids = new Set([...factoryCaps, ...imported].map(({ id }) => id));
    const devices: Record<string, Record<string, string>> = {};
    for (const [module, knobs] of Object.entries(saved.devices ?? {})) {
      if (!knobs || typeof knobs !== 'object') continue;
      const kept = Object.entries(knobs).filter(([, id]) => typeof id === 'string' && ids.has(id) && id !== 'factory');
      if (kept.length) devices[module] = Object.fromEntries(kept);
    }
    return {
      imported,
      slots: fallback.slots.map((id, i) => ids.has(saved.slots?.[i] ?? '') ? saved.slots![i]! : id),
      devices,
    };
  } catch { return fallback; }
}

export function saveKnobs(preferences: KnobPreferences) {
  localStorage.setItem(STORAGE, JSON.stringify(preferences));
}

export async function readKnob(file: File): Promise<ImportedCap> {
  let name = text(file.name.replace(/\.png$/i, ''), 40);
  let author: string | undefined;
  let art: unknown;
  if (file.type === 'image/png' || /\.png$/i.test(file.name)) {
    if (file.size > MAX_IMAGE_BYTES) throw new Error('Use a PNG under 180 KB.');
    const bytes = new Uint8Array(await file.arrayBuffer());
    let binary = '';
    for (const byte of bytes) binary += String.fromCharCode(byte);
    art = `data:image/png;base64,${btoa(binary)}`;
  } else {
    if (file.size > MAX_SHARE_BYTES) throw new Error('Use a knob file under 250 KB.');
    let data: unknown;
    try { data = JSON.parse(await file.text()); } catch { throw new Error('Choose a PNG or a shared knob file.'); }
    const pack = data as { format?: string; name?: string; author?: string; artwork?: string } | null;
    if (!pack || pack.format !== SHARE_FORMAT) throw new Error('Choose a PNG or a shared knob file.');
    name = text(pack.name, 40);
    author = text(pack.author, 60) || undefined;
    art = pack.artwork;
  }
  if (!name || !checkArtwork(art)) throw new Error('Give the cap a name and use a square PNG up to 512 × 512 pixels.');
  const image = new Image();
  image.src = art;
  try { await image.decode(); } catch { throw new Error('The cap artwork could not be opened.'); }
  return { id: `custom-${crypto.randomUUID()}`, name, kind: 'art', art, author, angle: 0 };
}

export function shareKnob(cap: ImportedCap) {
  const file = JSON.stringify({ format: SHARE_FORMAT, name: cap.name, author: cap.author, artwork: cap.art });
  const url = URL.createObjectURL(new Blob([file], { type: 'application/json' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = `${cap.name.replace(/[^\w-]+/g, '-').replace(/^-|-$/g, '') || 'knob'}.confu-cap.json`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 5000);
}
