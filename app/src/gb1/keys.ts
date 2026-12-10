// Computer-keyboard shortcuts: the commands a key can run, their default
// keys and the owner's changes. Keys are physical (`KeyboardEvent.code`),
// so a binding stays where it is on any layout. A combo is the code with
// its modifiers, as in `Shift+Space` or `Mod+KeyZ`; Mod is ⌘ on a Mac and
// Ctrl elsewhere. The piano keys, the drum keys and the held performance
// keys are fixed and only listed.

export type Combo = string;

export interface Command {
  id: string;
  label: string;
  group: string;
  keys: readonly Combo[];
}

const tracks: Command[] = [
  { id: 'track.master', label: 'Select the master', group: 'Tracks', keys: ['Digit0'] },
  ...Array.from({ length: 19 }, (_, index) => {
    const number = index + 1;
    const keys = number < 10 ? [`Digit${number}`] : number === 10 ? ['Shift+Digit0'] : [`Shift+Digit${number - 10}`];
    return { id: `track.${number}`, label: `Select track ${number}`, group: 'Tracks', keys };
  }),
];

export const commands: readonly Command[] = [
  { id: 'play', label: 'Play or pause', group: 'Transport', keys: ['Space'] },
  { id: 'restart', label: 'Stop, or play from the start', group: 'Transport', keys: ['Shift+Space'] },
  { id: 'record', label: 'Arm recording', group: 'Transport', keys: ['Shift+KeyR'] },
  { id: 'click', label: 'Metronome', group: 'Transport', keys: ['Shift+KeyK'] },
  { id: 'view.seq', label: 'Sequencer', group: 'Views', keys: ['KeyQ'] },
  { id: 'view.mixer', label: 'Mixer', group: 'Views', keys: ['KeyW'] },
  { id: 'view.roll', label: 'Piano roll', group: 'Views', keys: ['KeyE'] },
  { id: 'view.automation', label: 'Automation', group: 'Views', keys: ['KeyR'] },
  { id: 'view.fx', label: 'Effects', group: 'Views', keys: ['KeyT'] },
  { id: 'view.project', label: 'Project', group: 'Views', keys: ['KeyY'] },
  { id: 'view.settings', label: 'Settings', group: 'Views', keys: ['KeyU'] },
  { id: 'view.instrument', label: 'Instrument', group: 'Views', keys: ['KeyI'] },
  { id: 'hints', label: 'Show the key hints', group: 'Views', keys: ['Shift+Slash'] },
  ...tracks,
  { id: 'track.previous', label: 'Previous track', group: 'Tracks', keys: ['ArrowUp'] },
  { id: 'track.next', label: 'Next track', group: 'Tracks', keys: ['ArrowDown'] },
  { id: 'track.mute', label: 'Mute the track', group: 'Tracks', keys: ['Shift+KeyM'] },
  { id: 'track.solo', label: 'Solo the track', group: 'Tracks', keys: ['Shift+KeyS'] },
  { id: 'track.add', label: 'Add a track', group: 'Tracks', keys: ['Insert', 'Shift+KeyN'] },
  { id: 'track.rename', label: 'Rename the track', group: 'Tracks', keys: ['F2'] },
  { id: 'track.delete', label: 'Delete the selection', group: 'Tracks', keys: ['Delete', 'Backspace'] },
  { id: 'undo', label: 'Undo', group: 'Edit', keys: ['Mod+KeyZ'] },
  { id: 'redo', label: 'Redo', group: 'Edit', keys: ['Mod+Shift+KeyZ', 'Mod+KeyY'] },
  { id: 'save', label: 'Save now', group: 'Edit', keys: ['Mod+KeyS'] },
  { id: 'export', label: 'Export the song file', group: 'Edit', keys: ['Mod+Shift+KeyE'] },
  { id: 'step.previous', label: 'Previous step', group: 'Sequencer', keys: ['ArrowLeft'] },
  { id: 'step.next', label: 'Next step', group: 'Sequencer', keys: ['ArrowRight'] },
  { id: 'step.toggle', label: 'Switch the step on or off', group: 'Sequencer', keys: ['Enter'] },
  { id: 'pattern.previous', label: 'Previous pattern', group: 'Sequencer', keys: ['BracketLeft'] },
  { id: 'pattern.next', label: 'Next pattern', group: 'Sequencer', keys: ['BracketRight'] },
  { id: 'octave.down', label: 'Octave down', group: 'Keys', keys: ['Minus'] },
  { id: 'octave.up', label: 'Octave up', group: 'Keys', keys: ['Equal'] },
];

/** Keys that are not programmable, listed on the settings page. */
export const fixedKeys: readonly { keys: string; label: string }[] = [
  { keys: 'Z S X D C V G B H N J M', label: 'Piano keys, an octave from C (melodic tracks)' },
  { keys: 'Z X C V B', label: 'Play the drums (drum tracks)' },
  { keys: 'F, G, H', label: 'Fill (held); repeat and arp: held on the master while playing, a switch for the track when stopped' },
  { keys: 'Esc', label: 'Close, cancel or go back to the sequencer' },
  { keys: 'Alt + arrows', label: 'Move the focused track or group' },
];

/** Codes the shortcuts must leave alone: they play notes or hold effects. */
const reserved = new Set(['KeyZ', 'KeyS', 'KeyX', 'KeyD', 'KeyC', 'KeyV', 'KeyG', 'KeyB', 'KeyH', 'KeyN', 'KeyJ', 'KeyM', 'KeyF', 'Escape']);

export type Bindings = Readonly<Record<string, readonly Combo[]>>;

const STORE = 'confu.gb1.keys';
const modifiers = new Set(['ShiftLeft', 'ShiftRight', 'ControlLeft', 'ControlRight', 'AltLeft', 'AltRight', 'MetaLeft', 'MetaRight', 'CapsLock', 'Fn']);

export const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

export function defaults(): Bindings {
  return Object.fromEntries(commands.map((command) => [command.id, command.keys]));
}

/** The defaults with the owner's changes over them. */
export function loadBindings(): Bindings {
  const base = defaults();
  try {
    const saved = JSON.parse(localStorage.getItem(STORE) ?? '{}') as Record<string, unknown>;
    const merged: Record<string, readonly Combo[]> = { ...base };
    for (const [id, keys] of Object.entries(saved)) {
      if (id in base && Array.isArray(keys) && keys.every((key) => typeof key === 'string')) merged[id] = keys as Combo[];
    }
    return merged;
  } catch { return base; }
}

/** Stores only what differs from the defaults; false if the browser refused. */
export function saveBindings(bindings: Bindings): boolean {
  const base = defaults();
  const changed = Object.fromEntries(Object.entries(bindings).filter(([id, keys]) => (base[id] ?? []).join() !== keys.join()));
  try {
    if (Object.keys(changed).length) localStorage.setItem(STORE, JSON.stringify(changed));
    else localStorage.removeItem(STORE);
    return true;
  } catch { return false; }
}

/** The combo a key press makes, or '' for a lone modifier. */
export function comboOf(event: Pick<KeyboardEvent, 'code' | 'shiftKey' | 'altKey' | 'ctrlKey' | 'metaKey'>): Combo {
  if (!event.code || modifiers.has(event.code)) return '';
  const parts: string[] = [];
  if (isMac ? event.metaKey : event.ctrlKey) parts.push('Mod');
  if (isMac && event.ctrlKey) parts.push('Ctrl');
  if (!isMac && event.metaKey) parts.push('Meta');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  parts.push(event.code);
  return parts.join('+');
}

/** True when a combo would take a note or a held-effect key away. */
export function isReserved(combo: Combo): boolean {
  return !combo.includes('+') && reserved.has(combo);
}

/** Combo → command id, for the key handler. */
export function lookup(bindings: Bindings): Map<Combo, string> {
  const map = new Map<Combo, string>();
  for (const command of commands) for (const key of bindings[command.id] ?? []) if (!map.has(key)) map.set(key, command.id);
  return map;
}

/** Rebinds a command to one combo, taking it from any other command. */
export function rebind(bindings: Bindings, id: string, combo: Combo): { bindings: Bindings; taken?: string } {
  const next: Record<string, readonly Combo[]> = {};
  let taken: string | undefined;
  for (const [other, keys] of Object.entries(bindings)) {
    if (other !== id && keys.includes(combo)) { taken = other; next[other] = keys.filter((key) => key !== combo); }
    else next[other] = keys;
  }
  next[id] = [combo];
  return taken ? { bindings: next, taken } : { bindings: next };
}

const names: Record<string, string> = {
  Space: 'Space', Enter: 'Return', Backspace: 'Backspace', Delete: 'Delete', Insert: 'Insert', Escape: 'Esc', Tab: 'Tab',
  ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', BracketLeft: '[', BracketRight: ']',
  Minus: '-', Equal: '=', Slash: '/', Backslash: '\\', Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Backquote: '`',
  Home: 'Home', End: 'End', PageUp: 'Page Up', PageDown: 'Page Down',
};

/** A combo as the key caps read, e.g. `⌘ Shift Z` or `Ctrl Shift Z`. */
export function label(combo: Combo): string {
  return combo.split('+').map((part) => {
    if (part === 'Mod') return isMac ? '⌘' : 'Ctrl';
    if (part === 'Alt') return isMac ? '⌥' : 'Alt';
    if (part === 'Meta') return 'Win';
    if (part.startsWith('Key')) return part.slice(3);
    if (part.startsWith('Digit')) return part.slice(5);
    if (part.startsWith('Numpad')) return `Num ${part.slice(6)}`;
    return names[part] ?? part;
  }).join(' ');
}
