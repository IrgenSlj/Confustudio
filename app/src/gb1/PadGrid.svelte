<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { CONDITIONS, MAX_STEPS, type LockEdit, type Step, type StepEdit, type StepLight } from '../document';
  import { ARP_PATTERNS } from '../protocol';
  import { cap, light, noteName, noteRange, toneOf, type Track } from './controls';

  /**
   * The sequencer: one pad per step of the selected track.
   *
   * Tap toggles a step. Double tap resets it (root note, normal velocity).
   * A slide paints: from an empty pad every empty pad it crosses turns on,
   * from a filled pad every filled pad it crosses turns off (one undo).
   * Hold selects a step and opens its options on the screen; hold, then drag
   * up or down for velocity, left or right for the note (melodic), the pitch
   * (drums with a tune) or the timing. A pad's brightness is its velocity;
   * conditional steps flash in their own rhythm and go solid on loops where
   * they play.
   *
   * Holding a pad starts a pick: while it is held, taps on other pads join
   * it, and afterwards taps add or drop pads. The pick stays while you set
   * step locks; a double tap on any pad, another pad mode or another track
   * ends it. Picked steps share the MICRO and COND boxes, and COPY, PASTE
   * and CLEAR act on them alone.
   */
  let { actions, track, lane, length, selected, held, picked, playhead, lights, pitchParam, pitchBase, keyHints, onToggle, onPick, onLocks, onPaint, onReset, onEdit, onHold, onLength, onReadout, onPage, onNotes, onRepeat, onLatch }: {
    /** Pattern keys (copy, paste, clear) above the function pads. */
    actions?: Snippet;
    track: Track;
    lane: (Step | null)[];
    length: number;
    selected: number;
    held: number | null;
    /** Steps in the current pick (empty when no pad was held). */
    picked: readonly number[];
    /** Step under this track's playhead, or -1. */
    playhead: number;
    lights: StepLight[];
    /** The param a drum pitch drag locks (Rust `Track::pitch_param`). */
    pitchParam: string | null;
    /** Its current value, the reference for semitones. */
    pitchBase: number | null;
    keyHints: string;
    /** Toggle a step; `velocity` is the fixed level for a new one and
     * `accent` marks it accented. */
    onToggle: (index: number, velocity?: number, accent?: boolean) => void;
    /** Chromatic mode: play these semitones from the track's root (and
     * record the first, if the track holds that note). The notes sound
     * until the returned release runs. */
    onNotes: (semitones: number[], velocity: number, time: number) => (() => void) | undefined;
    /** NOTE REPEAT: retrigger held notes every `ticks` on the engine clock
     * (0 is off), all together or one at a time as arpeggio `pattern`. */
    onRepeat: (ticks: number, pattern: number) => void;
    /** HOLD: notes keep sounding after the pads are released, until HOLD turns off. */
    onLatch: (on: boolean) => void;
    onReset: (index: number) => void;
    /** A slide: these steps turn on (from an empty pad) or off (from a
     * filled one), as one undo step. */
    onPaint: (steps: { index: number; velocity: number; accent: boolean }[], erase: boolean) => void;
    onEdit: (index: number, edit: StepEdit, coalesce: boolean) => void;
    onHold: (index: number) => void;
    /** The pick changed; empty ends it. */
    onPick: (steps: number[]) => void;
    /** MICRO or COND for every picked step that plays (one undo step per drag). */
    onLocks: (edit: LockEdit) => void;
    onLength: (length: number, everyTrack: boolean) => void;
    onPage: (first: number) => void;
    onReadout: (caption: string, value: string) => void;
  } = $props();

  const HOLD_MS = 360;
  const DOUBLE_MS = 300;
  const SLOP = 8;
  const PAGE = 16;
  const bars = [1, 2, 3, 4];
  /** The fixed level the Vel 90 key gives new steps and played notes. */
  const FIXED = 0.9;
  /** NOTE REPEAT rates, slow to fast, in ticks (960 a quarter note). */
  const RATES = [
    { label: '1/4', ticks: 960 }, { label: '1/8', ticks: 480 }, { label: '1/16', ticks: 240 },
    { label: '1/16T', ticks: 160 }, { label: '1/32', ticks: 120 }, { label: '1/32T', ticks: 80 },
  ] as const;
  /** Vertical travel per NOTE REPEAT rate while dragging the key, in CSS px. */
  const RATE_PX = 22;
  let page = $state(0);
  let pinnedPage = $state(false);
  /** Pads as a keyboard: 16 semitones from `base`, low notes at the bottom. */
  /** The CHROMATIC key cycles off → chromatic → chords → off. */
  let keyboard = $state<'off' | 'chromatic' | 'chords'>('off');
  const chromatic = $derived(keyboard !== 'off');
  const chords = $derived(keyboard === 'chords');
  /** ACCENT (full velocity, accented steps) or VEL 90; never both, or neither. */
  let velocityMode = $state<'accent' | 'vel90' | null>(null);
  const fixed = $derived(velocityMode !== null);
  const fixedVelocity = $derived(velocityMode === 'accent' ? 1 : FIXED);
  /** The REPEAT key cycles off → repeat → arpeggio → off. */
  let repeatMode = $state<'off' | 'repeat' | 'arp'>('off');
  const repeatOn = $derived(repeatMode !== 'off');
  let rate = $state(2);
  /** The arpeggio pattern, an index into ARP_PATTERNS. */
  let arp = $state(0);
  const repeatLabel = $derived(repeatMode === 'arp' ? `${ARP_PATTERNS[arp]!.label} ${RATES[rate]!.label}` : RATES[rate]!.label);
  let latch = $state(false);
  // Unmounting (another area, another track's pads) turns both off.
  $effect(() => {
    onRepeat(repeatOn ? RATES[rate]!.ticks : 0, repeatMode === 'arp' ? ARP_PATTERNS[arp]!.code : 0);
    return () => onRepeat(0, 0);
  });
  $effect(() => { onLatch(latch); return () => onLatch(false); });
  /** Releases of the chromatic keys under a finger, by pointer. */
  const sounding = new Map<number, () => void>();
  let base = $state(0);
  $effect(() => { if (track.kind !== 'melodic') keyboard = 'off'; });
  const paged = $derived(length > PAGE);
  const pages = $derived(paged ? Math.ceil(length / PAGE) : 1);
  $effect(() => {
    // Follow the playhead across pages unless the player picked one.
    if (paged && !pinnedPage && playhead >= 0) page = Math.floor(playhead / PAGE);
    if (page >= pages) page = pages - 1;
  });
  $effect(() => { if (playhead < 0) pinnedPage = false; });
  const first = $derived(paged ? page * PAGE : 0);
  $effect(() => onPage(first));
  /** Always a full 4×4: steps past the track's length stay, greyed. */
  const visible = $derived(Array.from({ length: PAGE }, (_, i) => first + i));
  /** Chromatic keys: 16 semitones from the track's root plus `base`, low
   * notes at the bottom (as on a pad controller). Notes the track holds are
   * lit, the key note brightest; every key plays and records (v12). */
  const keys = $derived(Array.from({ length: PAGE }, (_, i) => base + (3 - Math.floor(i / 4)) * 4 + (i % 4)));
  const pc = (semis: number) => ((Math.round(semis) % 12) + 12) % 12;
  /** In the track's scale, at any octave. */
  const inTrack = (semis: number) => track.kind === 'melodic' && track.rows.some((row) => pc(row) === pc(semis));
  /** The scale's notes over the whole note range, low to high: a sideways
   * drag on a pad walks them. */
  const scaleNotes = $derived(track.kind !== 'melodic' ? [] : (() => {
    const [low, high] = noteRange(track);
    const notes: number[] = [];
    for (let n = low; n <= high; n++) if (inTrack(n)) notes.push(n);
    return notes;
  })());
  const pitchName = (semis: number) => {
    if (track.kind !== 'melodic') return '';
    const midi = Math.round(60 + track.root * 12 + semis);
    return `${['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'][(midi % 12 + 12) % 12]}${Math.floor(midi / 12) - 1}`;
  };
  function octave(direction: 1 | -1) {
    base = Math.max(-24, Math.min(24, base + 12 * direction));
    onReadout('OCT', pitchName(base));
  }
  function flip(direction: 1 | -1) {
    if (chromatic) { octave(direction); return; }
    if (!paged) return;
    page = Math.max(0, Math.min(pages - 1, page - direction));
    pinnedPage = true;
  }
  /** A diatonic triad of the track's key (major) on `semis`, or a power
   * chord off key. */
  function chord(semis: number): number[] {
    const scale = [0, 2, 4, 5, 7, 9, 11];
    const pc = ((semis % 12) + 12) % 12;
    const degree = scale.indexOf(pc);
    if (degree < 0) return [semis, semis + 7];
    const up = (steps: number) => scale[(degree + steps) % 7]! - pc + (degree + steps >= 7 ? 12 : 0);
    return [semis, semis + up(2), semis + up(4)];
  }
  function play(semis: number, time: number): (() => void) | undefined {
    if (track.kind !== 'melodic') return;
    onReadout(chords ? 'CHORD' : 'NOTE', pitchName(semis));
    return onNotes(chords ? chord(semis) : [semis], fixed ? fixedVelocity : 0.8, time);
  }
  function strike(event: PointerEvent, semis: number) {
    if (event.button !== 0) return;
    event.currentTarget instanceof HTMLElement && event.currentTarget.classList.add('is-struck');
    try { (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId); } catch { /* pointer gone */ }
    sounding.get(event.pointerId)?.();
    const release = play(semis, event.timeStamp);
    if (release) sounding.set(event.pointerId, release);
  }
  function lift(event: PointerEvent) {
    (event.currentTarget as HTMLElement).classList.remove('is-struck');
    sounding.get(event.pointerId)?.();
    sounding.delete(event.pointerId);
  }
  /** Keyboard play has no release event of its own: a short gate. */
  function tap(semis: number, time: number) {
    const release = play(semis, time);
    if (release) setTimeout(release, 160);
  }
  $effect(() => () => { for (const release of sounding.values()) release(); sounding.clear(); });

  /** NOTE REPEAT key: a click cycles off → repeat → arpeggio; a vertical
   * drag picks the rate (and turns repeat on), a sideways drag the
   * arpeggio pattern (and turns the arpeggio on). The first clear direction
   * of the drag decides which. */
  let rateDrag: { pointer: number; x: number; y: number; rate: number; arp: number; axis: 'x' | 'y' | null } | null = null;
  function rateDown(event: PointerEvent) {
    if (event.button !== 0) return;
    try { (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId); } catch { /* pointer gone */ }
    rateDrag = { pointer: event.pointerId, x: event.clientX, y: event.clientY, rate, arp, axis: null };
  }
  function rateMove(event: PointerEvent) {
    if (!rateDrag || rateDrag.pointer !== event.pointerId) return;
    const dx = event.clientX - rateDrag.x;
    const dy = rateDrag.y - event.clientY;
    if (!rateDrag.axis) {
      if (Math.max(Math.abs(dx), Math.abs(dy)) < SLOP) return;
      rateDrag.axis = Math.abs(dx) > Math.abs(dy) ? 'x' : 'y';
    }
    if (rateDrag.axis === 'y') {
      rate = Math.max(0, Math.min(RATES.length - 1, rateDrag.rate + Math.round(dy / RATE_PX)));
      if (repeatMode === 'off') repeatMode = 'repeat';
    } else {
      const n = ARP_PATTERNS.length;
      arp = (((rateDrag.arp + Math.round(dx / RATE_PX)) % n) + n) % n;
      repeatMode = 'arp';
    }
    onReadout(repeatMode === 'arp' ? 'ARP' : 'REPEAT', repeatLabel);
  }
  function cycleRepeat() {
    repeatMode = repeatMode === 'off' ? 'repeat' : repeatMode === 'repeat' ? 'arp' : 'off';
    onReadout(repeatMode === 'arp' ? 'ARP' : 'REPEAT', repeatOn ? repeatLabel : 'OFF');
  }
  function rateUp(event: PointerEvent) {
    if (!rateDrag || rateDrag.pointer !== event.pointerId) return;
    const { axis } = rateDrag;
    rateDrag = null;
    if (axis || event.type === 'pointercancel') return;
    cycleRepeat();
  }
  function rateKey(event: KeyboardEvent) {
    if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault();
      event.stopPropagation();
      rate = Math.max(0, Math.min(RATES.length - 1, rate + (event.key === 'ArrowUp' ? 1 : -1)));
      onReadout(repeatMode === 'arp' ? 'ARP' : 'REPEAT', repeatLabel);
    } else if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      event.preventDefault();
      event.stopPropagation();
      const n = ARP_PATTERNS.length;
      arp = (arp + (event.key === 'ArrowRight' ? 1 : n - 1)) % n;
      repeatMode = 'arp';
      onReadout('ARP', repeatLabel);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      cycleRepeat();
    }
  }
  // Another pad mode ends the pick.
  $effect(() => { void keyboard; if (untrack(() => picked.length)) untrack(() => onPick([])); });
  function cycleKeyboard() {
    keyboard = keyboard === 'off' ? 'chromatic' : keyboard === 'chromatic' ? 'chords' : 'off';
    onReadout('PADS', keyboard === 'off' ? 'STEPS' : keyboard.toUpperCase());
  }
  function pickVelocity(mode: 'accent' | 'vel90') {
    velocityMode = velocityMode === mode ? null : mode;
  }

  const tone = $derived(toneOf(track));

  type Press = { index: number; pointer: number; x: number; y: number; axis: 'x' | 'y' | null; held: boolean; timer: ReturnType<typeof setTimeout>; start: Step | null;
    /** Painting: the steps turned on so far, and the last sample for speed. */
    paint: { index: number; velocity: number; accent: boolean }[] | null; last: { x: number; y: number; at: number } };
  let press: Press | null = null;
  let lastTap = { index: -1, at: 0 };

  function semitones(step: Step | null): number {
    const locked = pitchParam && step?.locks[pitchParam];
    return locked && pitchBase ? Math.round(12 * Math.log2(locked / pitchBase)) : 0;
  }

  const pick = (index: number) => { if (!picked.includes(index)) onPick([...picked, index]); };

  function down(event: PointerEvent, index: number) {
    if (event.button !== 0) return;
    // A second finger while a pad is held joins the pick.
    if (press) { if (press.held) pick(index); return; }
    const element = event.currentTarget as HTMLElement;
    // Capture keeps the drag on this pad; never let it abort the gesture.
    try { element.setPointerCapture(event.pointerId); } catch { /* pointer already gone */ }
    const start = lane[index] ?? null;
    press = {
      index, pointer: event.pointerId, x: event.clientX, y: event.clientY, axis: null, held: false, start,
      paint: null, last: { x: event.clientX, y: event.clientY, at: event.timeStamp },
      timer: setTimeout(() => {
        if (!press || press.axis) return;
        press.held = true;
        onHold(index);
        pick(index);
      }, HOLD_MS),
    };
  }

  /** A painted step's velocity: the fixed one, else the touch's pressure
   * where the device reports it, else the slide's speed. */
  function paintVelocity(event: PointerEvent, speed: number) {
    if (fixed) return fixedVelocity;
    const pressure = event.pointerType !== 'mouse' && event.pressure > 0 && event.pressure !== 0.5 ? event.pressure : null;
    const v = pressure !== null ? 0.3 + 0.7 * pressure : 0.5 + 0.3 * speed;
    return Math.round(Math.max(0.3, Math.min(1, v)) * 100) / 100;
  }

  /** The step pad under the pointer (the pointer is captured by the first). */
  function padAt(event: PointerEvent) {
    const hit = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>('[data-step]');
    return hit && !(hit as HTMLButtonElement).disabled ? Number(hit.dataset.step) : -1;
  }

  function paint(event: PointerEvent) {
    if (!press) return false;
    const at = padAt(event);
    if (!press.paint && (press.held || at < 0 || at === press.index)) return false;
    // The first pad decides: a slide from an empty pad paints, from a filled one erases.
    const erase = !!press.start;
    const dt = Math.max(1, event.timeStamp - press.last.at);
    const speed = Math.hypot(event.clientX - press.last.x, event.clientY - press.last.y) / dt;
    press.last = { x: event.clientX, y: event.clientY, at: event.timeStamp };
    const velocity = paintVelocity(event, speed);
    const accent = velocityMode === 'accent';
    if (!press.paint) {
      clearTimeout(press.timer);
      press.paint = [{ index: press.index, velocity, accent }];
    }
    if (at >= 0 && !lane[at] === !erase && !press.paint.some((step) => step.index === at)) {
      press.paint = [...press.paint, { index: at, velocity, accent }];
      onPaint(press.paint, erase);
      onReadout(erase ? 'ERASE' : 'PAINT', `${press.paint.length} STEPS`);
    }
    return true;
  }

  function move(event: PointerEvent) {
    if (!press || press.pointer !== event.pointerId) return;
    if (paint(event)) return;
    // Only a held, filled pad drag-edits; before the hold a slide paints.
    if (!press.start || !press.held) return;
    const dx = event.clientX - press.x;
    const dy = press.y - event.clientY;
    if (!press.axis) {
      if (Math.max(Math.abs(dx), Math.abs(dy)) < SLOP) return;
      press.axis = Math.abs(dx) > Math.abs(dy) ? 'x' : 'y';
      clearTimeout(press.timer);
    }
    const { index, start } = press;
    if (press.axis === 'y') {
      const velocity = Math.max(0.05, Math.min(1, Math.round(((start?.velocity ?? 0.8) + dy / 160) * 100) / 100));
      onEdit(index, { velocity }, true);
      onReadout('VELO', `${Math.round(velocity * 100)}%`);
    } else if (track.kind === 'melodic') {
      const from = start?.note ?? 0;
      const nearest = scaleNotes.reduce((best, n, i) => Math.abs(n - from) < Math.abs(scaleNotes[best]! - from) ? i : best, 0);
      const note = scaleNotes[Math.max(0, Math.min(scaleNotes.length - 1, nearest + Math.round(dx / 26)))] ?? from;
      onEdit(index, { note }, true);
      onReadout('NOTE', noteName(track, note));
    } else if (pitchParam && pitchBase) {
      const pitch = Math.max(-24, Math.min(24, semitones(start) + Math.round(dx / 18)));
      onEdit(index, { pitch }, true);
      onReadout('PITCH', `${pitch > 0 ? '+' : ''}${pitch} st`);
    } else {
      const micro = Math.max(-0.5, Math.min(0.5, Math.round(((start?.micro ?? 0) + dx / 400) * 100) / 100));
      onEdit(index, { micro }, true);
      onReadout('MICRO', `${micro > 0 ? '+' : ''}${Math.round(micro * 100)}%`);
    }
  }

  function up(event: PointerEvent) {
    if (!press || press.pointer !== event.pointerId) return;
    clearTimeout(press.timer);
    const { index, axis, held: wasHeld, paint: painted } = press;
    press = null;
    if (painted || axis || wasHeld || event.type === 'pointercancel') return;
    // During a pick a tap adds or drops a pad instead of toggling its step;
    // a double tap on any pad ends the pick.
    if (picked.length) {
      if (event.timeStamp - lastTap.at < DOUBLE_MS) { lastTap = { index: -1, at: 0 }; onPick([]); return; }
      lastTap = { index, at: event.timeStamp };
      onPick(picked.includes(index) ? picked.filter((i) => i !== index) : [...picked, index]);
      return;
    }
    if (lastTap.index === index && event.timeStamp - lastTap.at < DOUBLE_MS) {
      lastTap = { index: -1, at: 0 };
      onReset(index);
    } else {
      lastTap = { index, at: event.timeStamp };
      onToggle(index, fixed ? fixedVelocity : undefined, velocityMode === 'accent');
    }
  }

  function key(event: KeyboardEvent, index: number) {
    if (event.key === 'Enter' && event.shiftKey) { event.preventDefault(); onHold(index); }
    else if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); onToggle(index, fixed ? fixedVelocity : undefined, velocityMode === 'accent'); }
    else if (event.key === 'Backspace' || event.key === 'Delete') { event.preventDefault(); onReset(index); }
    else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault();
      event.stopPropagation();
      const v = Math.max(0.05, Math.min(1, (lane[index]?.velocity ?? 0.8) + (event.key === 'ArrowUp' ? 0.05 : -0.05)));
      onEdit(index, { velocity: Math.round(v * 100) / 100 }, true);
    }
  }

  /** The track's bars, 1–4: BAR keys step them, tap for this track, hold for every track. */
  const barCount = $derived(Math.max(1, Math.ceil(length / PAGE)));
  /** The bar dots: tap one, hold and slide across them, or scroll. */
  function showBar(i: number) {
    if (i < 0 || i >= barCount) return;
    page = i;
    pinnedPage = true;
  }
  let dotsPointer: number | null = null;
  function dotsAt(event: PointerEvent) {
    const dot = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>('[data-bar]');
    if (dot) showBar(Number(dot.dataset.bar));
  }
  function dotsDown(event: PointerEvent) {
    if (event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    dotsPointer = event.pointerId;
    dotsAt(event);
  }
  function dotsMove(event: PointerEvent) {
    if (dotsPointer === event.pointerId) dotsAt(event);
  }
  function dotsUp(event: PointerEvent) {
    if (dotsPointer === event.pointerId) dotsPointer = null;
  }
  let wheelRest = 0;
  function dotsWheel(event: WheelEvent) {
    event.preventDefault();
    wheelRest += Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
    if (Math.abs(wheelRest) < 40) return;
    showBar(page + Math.sign(wheelRest));
    wheelRest = 0;
  }
  /** BAR ‹ › jump between the usual lengths; − + fine-tune a step at a time. */
  const PRESETS = [4, 16, 32, 64].filter((steps) => steps <= MAX_STEPS);
  const presetLess = $derived([...PRESETS].reverse().find((steps) => steps < length) ?? null);
  const presetMore = $derived(PRESETS.find((steps) => steps > length) ?? null);
  let barPress: { bar: number; timer: ReturnType<typeof setTimeout>; fired: boolean } | null = null;
  function barDown(event: PointerEvent, bar: number) {
    if (event.button !== 0) return;
    const state = { bar, fired: false, timer: setTimeout(() => { state.fired = true; onLength(bar, true); }, 500) };
    barPress = state;
  }
  function barUp(bar: number) {
    if (!barPress || barPress.bar !== bar) return;
    clearTimeout(barPress.timer);
    if (!barPress.fired) onLength(bar, false);
    barPress = null;
  }
  function barKey(event: KeyboardEvent, bar: number) {
    if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); onLength(bar, event.shiftKey); }
  }

  /** The step screen: drag up or down to preview a length, release to set it
   * (one edit); arrow keys step it. */
  let dragSteps = $state<number | null>(null);
  let dragFrom: { id: number; y: number; length: number } | null = null;
  const shownSteps = $derived(dragSteps ?? length);
  const clampSteps = (value: number) => Math.max(1, Math.min(MAX_STEPS, value));
  function screenDown(event: PointerEvent) {
    if (event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    dragFrom = { id: event.pointerId, y: event.clientY, length };
  }
  function screenMove(event: PointerEvent) {
    if (dragFrom?.id !== event.pointerId) return;
    const scale = (event.currentTarget as HTMLElement).offsetHeight / Math.max(1, (event.currentTarget as HTMLElement).getBoundingClientRect().height);
    dragSteps = clampSteps(dragFrom.length + Math.round((dragFrom.y - event.clientY) * scale / 8));
  }
  function screenUp(event: PointerEvent) {
    if (dragFrom?.id !== event.pointerId) return;
    const next = dragSteps;
    dragFrom = null;
    dragSteps = null;
    if (next !== null && next !== length) onLength(next, false);
  }
  /** Step locks while a pad is held: NOTE (melodic note, or a drum's pitch),
   * VELO, MICRO (timing, % of a step) and COND (when it plays). Drag up or
   * down, scroll, or use the arrow keys; each edit reaches every picked step
   * that plays (a note moves them all by the same interval). */
  type LockId = 'note' | 'vel' | 'micro' | 'cond';
  const heldStep = $derived(held === null ? null : lane[held] ?? null);
  const [lowNote, highNote] = $derived(noteRange(track));
  const pitched = $derived(track.kind === 'melodic' || (!!pitchParam && !!pitchBase));
  /** The last value sent, until the async edit comes back in `lane`. */
  let pending = $state<Record<LockId, number | null>>({ note: null, vel: null, micro: null, cond: null });
  const saved = $derived<Record<LockId, number>>({
    note: track.kind === 'melodic' ? heldStep?.note ?? 0 : semitones(heldStep),
    vel: Math.round((heldStep?.velocity ?? 0.8) * 100),
    micro: Math.round((heldStep?.micro ?? 0) * 100),
    cond: Math.max(0, CONDITIONS.findIndex((c) => c.code === (heldStep?.condition ?? 0))),
  });
  $effect(() => { for (const id of Object.keys(pending) as LockId[]) if (pending[id] === saved[id]) pending[id] = null; });
  $effect(() => { void held; pending = { note: null, vel: null, micro: null, cond: null }; });
  const value = (id: LockId) => pending[id] ?? saved[id];
  const condShort = (label: string) => label === 'always' ? 'ALW' : label === 'first' ? '1ST' : label === 'not first' ? '!1ST'
    : label === 'fill' ? 'FILL' : label === 'not fill' ? '!FILL' : label.replace(' of ', ':');
  const signed = (n: number) => `${n > 0 ? '+' : ''}${n}`;
  type Lock = { id: LockId; caption: string; label: string; text: string; spoken: string; value: number; min: number; max: number; px: number; set: (value: number) => void };
  const lockList = $derived.by<Lock[]>(() => {
    const note = value('note'), vel = value('vel'), micro = value('micro'), cond = value('cond');
    const melodic = track.kind === 'melodic';
    const list: Lock[] = [];
    if (pitched) list.push({ id: 'note', caption: melodic ? 'Note' : 'Pitch', label: melodic ? 'Step note' : 'Step pitch',
      text: melodic ? noteName(track, note) : signed(note), spoken: melodic ? noteName(track, note) : `${signed(note)} semitones`,
      value: note, min: melodic ? lowNote : -24, max: melodic ? highNote : 24, px: 8, set: (v) => onLocks(melodic ? { note: v } : { pitch: v }) });
    list.push(
      { id: 'vel', caption: 'Velo', label: 'Step velocity', text: `${vel}`, spoken: `${vel}%`, value: vel, min: 5, max: 100, px: 2, set: (v) => onLocks({ velocity: v / 100 }) },
      { id: 'micro', caption: 'Micro', label: 'Step timing', text: signed(micro), spoken: `${signed(micro)}% of a step`, value: micro, min: -50, max: 50, px: 3, set: (v) => onLocks({ micro: v / 100 }) },
      { id: 'cond', caption: 'Cond', label: 'Step condition', text: condShort(CONDITIONS[cond]!.label), spoken: CONDITIONS[cond]!.label, value: cond, min: 0, max: CONDITIONS.length - 1, px: 14, set: (v) => onLocks({ condition: CONDITIONS[v]!.code }) },
    );
    return list;
  });
  const lockOf = (id: LockId) => lockList.find((lock) => lock.id === id)!;
  let lockDrag: { id: number; y: number; from: number; lock: LockId } | null = null;
  function lockTo(which: LockId, target: number) {
    const lock = lockOf(which);
    const next = Math.max(lock.min, Math.min(lock.max, Math.round(target)));
    if (next === lock.value || !heldStep) return;
    pending[which] = next;
    lock.set(next);
  }
  function lockDown(event: PointerEvent, which: LockId) {
    if (event.button !== 0) return;
    try { (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId); } catch { /* gone */ }
    lockDrag = { id: event.pointerId, y: event.clientY, from: lockOf(which).value, lock: which };
  }
  function lockMove(event: PointerEvent) {
    if (lockDrag?.id !== event.pointerId) return;
    lockTo(lockDrag.lock, lockDrag.from + (lockDrag.y - event.clientY) / lockOf(lockDrag.lock).px);
  }
  function lockKey(event: KeyboardEvent, which: LockId) {
    const delta = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[event.key];
    if (delta === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    lockTo(which, lockOf(which).value + delta * (event.shiftKey && which !== 'cond' ? which === 'note' ? 12 : 10 : 1));
  }
  let lockRest = 0;
  function lockWheel(event: WheelEvent, which: LockId) {
    event.preventDefault();
    lockRest -= Math.abs(event.deltaX) > Math.abs(event.deltaY) ? -event.deltaX : event.deltaY;
    if (Math.abs(lockRest) < 30) return;
    lockTo(which, lockOf(which).value + Math.sign(lockRest));
    lockRest = 0;
  }

  function screenKey(event: KeyboardEvent) {
    const delta = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: PAGE, PageDown: -PAGE }[event.key];
    if (delta === undefined) return;
    event.preventDefault();
    const next = clampSteps(length + delta);
    if (next !== length) onLength(next, event.shiftKey);
  }
</script>

<section class="cx-seq" aria-label={`${track.name} steps`} style:--cf-cap={cap(tone)} style:--cf-led={light(tone)}>
  <div class="cx-seq-bar">
    <div class="cx-seq-length" role="group" aria-label="Track length">
      {#if held !== null}
      <span class="label-11 cx-seq-caption">{picked.length > 1 ? `${picked.length} steps` : `Step ${held + 1}`}</span>
      {#each lockList as lock (lock.id)}
        <div class="cf-screen cx-len-readout cx-lock-box" role="slider" tabindex="0" aria-label={lock.label}
          aria-valuemin={lock.min} aria-valuemax={lock.max} aria-valuenow={lock.value} aria-valuetext={lock.spoken}
          aria-disabled={!heldStep} title={lock.id === 'note' && picked.length > 1 ? 'Moves every picked step by the same interval. Drag up or down, scroll or use the arrow keys' : 'Drag up or down, scroll or use the arrow keys'} data-gesture style:touch-action="none"
          onpointerdown={(event) => lockDown(event, lock.id)} onpointermove={lockMove} onpointerup={() => { lockDrag = null; }} onpointercancel={() => { lockDrag = null; }}
          onwheel={(event) => lockWheel(event, lock.id)} onkeydown={(event) => lockKey(event, lock.id)}>
          <span class="cf-doto cf-doto--13">{heldStep ? lock.text : '--'}</span><small class="cf-doto">{lock.caption.toUpperCase()}</small>
        </div>
      {/each}
      {:else}
      <span class="label-11 cx-seq-caption">Length</span>
      <button type="button" class="cx-bar-key is-less" aria-label="Shorter length preset" title="Previous of 4, 16, 32, 64 steps (hold: every track)" disabled={presetLess === null} data-gesture
        onpointerdown={(event) => presetLess && barDown(event, presetLess)} onpointerup={() => presetLess && barUp(presetLess)} onpointercancel={() => { clearTimeout(barPress?.timer); barPress = null; }}
        onkeydown={(event) => presetLess && barKey(event, presetLess)}><span aria-hidden="true">‹</span>Bar</button>
      <button type="button" class="cx-len-step" aria-label="One step shorter" disabled={length <= 1} onclick={() => onLength(length - 1, false)}>−</button>
      <div class="cf-screen cx-len-readout" role="slider" tabindex="0" aria-label="Steps" aria-valuemin={1} aria-valuemax={MAX_STEPS} aria-valuenow={shownSteps}
        aria-valuetext={`${shownSteps} steps`} title="Drag up or down, or scroll, to set the steps" data-gesture style:touch-action="none"
        onpointerdown={screenDown} onpointermove={screenMove} onpointerup={screenUp} onpointercancel={() => { dragFrom = null; dragSteps = null; }} onkeydown={screenKey}>
        <span class="cf-doto cf-doto--13">{shownSteps}</span>
      </div>
      <button type="button" class="cx-len-step" aria-label="One step longer" disabled={length >= MAX_STEPS} onclick={() => onLength(length + 1, false)}>+</button>
      <button type="button" class="cx-bar-key is-more" aria-label="Longer length preset" title="Next of 4, 16, 32, 64 steps (hold: every track)" disabled={presetMore === null} data-gesture
        onpointerdown={(event) => presetMore && barDown(event, presetMore)} onpointerup={() => presetMore && barUp(presetMore)} onpointercancel={() => { clearTimeout(barPress?.timer); barPress = null; }}
        onkeydown={(event) => presetMore && barKey(event, presetMore)}>Bar<span aria-hidden="true">›</span></button>
      {/if}
      <div class="cx-bar-dots" role="group" aria-label="Bars" data-gesture style:touch-action="none"
        onpointerdown={dotsDown} onpointermove={dotsMove} onpointerup={dotsUp} onpointercancel={dotsUp} onwheel={dotsWheel}>
        {#each bars as bar, i (bar)}
          <button type="button" class="cx-bar-dot" class:is-on={i < barCount} class:is-playing={playhead >= 0 && Math.floor(playhead / PAGE) === i}
            disabled={i >= barCount} aria-pressed={i < barCount ? page === i : undefined} aria-label={`Bar ${bar}`}
            data-bar={i} onclick={() => showBar(i)}><i></i></button>
        {/each}
      </div>
    </div>
    {@render actions?.()}
  </div>
  <div class="cx-pads" class:is-chromatic={chromatic} role="group" aria-label="Pads">
    {#if chromatic}
      {#each keys as semis, i (i)}
        {@const held = inTrack(semis)}
        <button type="button" class="cx-pad is-key" data-gesture
          class:is-root={((semis % 12) + 12) % 12 === 0} class:is-scale={held}
          style:grid-column={i % 4 + 1} style:grid-row={Math.floor(i / 4) + 1}
          aria-label={`Play ${pitchName(semis)}${chords ? ' chord' : ''}${held ? '' : ', off the scale'}`}
          onpointerdown={(event) => strike(event, semis)}
          onpointerup={lift} onpointercancel={lift} onlostpointercapture={lift}
          onkeydown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); tap(semis, event.timeStamp); } }}
          oncontextmenu={(event) => event.preventDefault()}>
          <span class="cx-pad-glow" aria-hidden="true"></span>
          <span class="cx-pad-note value-13" aria-hidden="true">{pitchName(semis)}</span>
        </button>
      {/each}
    {:else}
    {#each visible as index, i (index)}
      {@const out = index >= length}
      {@const trig = out ? null : lane[index] ?? null}
      {@const [kind, plays] = lights[index] ?? ['empty', false]}
      <button type="button" class="cx-pad" data-step={index} title="Hold or Shift+Enter to edit step locks; slide from an empty pad to turn on every pad it crosses" aria-keyshortcuts="Shift+Enter" data-gesture data-kind={kind} class:is-on={!!trig} class:is-plays={plays} class:is-out={out} disabled={out}
        class:is-selected={!out && index === selected} class:is-held={index === held} class:is-picked={picked.includes(index)} class:is-now={index === playhead}
        class:is-beat={index % 4 === 0} class:is-accent={!!trig?.accent}
        style:grid-column={i % 4 + 1} style:grid-row={Math.floor(i / 4) + 1}
        style:--vel={trig?.velocity ?? 0} style:--micro={trig?.micro ?? 0}
        aria-pressed={!!trig}
        aria-label={out ? `Step ${index + 1}, past the track length` : `Step ${index + 1}${trig ? `, on, velocity ${Math.round(trig.velocity * 100)}%${kind !== 'plain' ? `, ${kind} condition` : ''}` : ', off'}`}
        onpointerdown={(event) => down(event, index)} onpointermove={move} onpointerup={up} onpointercancel={up}
        onkeydown={(event) => key(event, index)} oncontextmenu={(event) => event.preventDefault()}>
        <span class="cx-pad-glow" aria-hidden="true"></span>
        <span class="cx-pad-num value-11" aria-hidden="true">{String(index + 1).padStart(2, '0')}</span>
        {#if index % 4 === 0}<span class="cx-pad-beat value-11" aria-hidden="true">{Math.floor(index / 16) + 1}.{Math.floor(index / 4) % 4 + 1}</span>{/if}
        {#if trig && track.kind === 'melodic'}<span class="cx-pad-note value-13" aria-hidden="true">{noteName(track, trig.note ?? 0)}</span>{/if}
        {#if trig?.micro}<span class="cx-pad-micro" aria-hidden="true"></span>{/if}
        {#if keyHints[index - first]}<kbd class="cf-keyhint value-11" aria-hidden="true">{keyHints[index - first]?.toUpperCase()}</kbd>{/if}
      </button>
    {/each}
    {/if}
    <div class="cx-pad-functions" role="group" aria-label="Pad functions">
      <div class="cx-fn-split">
        <button type="button" class="cx-pad is-function is-half" disabled={chromatic ? base >= 24 : !paged || page === 0}
          aria-label={chromatic ? 'Octave up' : 'Previous step page'} title={chromatic ? 'Octave up' : 'Page up'} onclick={() => flip(1)}>
          <span class="cx-fn-icon" aria-hidden="true">▲</span><span class="label-11">{chromatic ? 'Oct' : 'Page'}</span></button>
        <button type="button" class="cx-pad is-function is-half" disabled={chromatic ? base <= -24 : !paged || page >= pages - 1}
          aria-label={chromatic ? 'Octave down' : 'Next step page'} title={chromatic ? 'Octave down' : 'Page down'} onclick={() => flip(-1)}>
          <span class="cx-fn-icon" aria-hidden="true">▼</span><span class="label-11">{chromatic ? 'Oct' : 'Page'}</span></button>
      </div>
      <div class="cx-fn-split">
        <button type="button" class="cx-pad is-function is-half" aria-pressed={repeatOn} data-gesture class:is-arp={repeatMode === 'arp'}
          aria-label={repeatMode === 'arp' ? `Arpeggio ${repeatLabel}` : `Note repeat ${RATES[rate]!.label}`}
          title="Click: off, repeat, arpeggio. Drag up or down for the rate, sideways for the arpeggio pattern"
          style:touch-action="none"
          data-wheel-keys onpointerdown={rateDown} onpointermove={rateMove} onpointerup={rateUp} onpointercancel={rateUp} onkeydown={rateKey}>
          <i class="cx-fn-led" aria-hidden="true"></i><span class="label-11">{repeatMode === 'arp' ? 'Arp' : 'Repeat'} <b class="cx-fn-rate">{repeatLabel}</b></span></button>
        <button type="button" class="cx-pad is-function is-half" aria-pressed={latch} aria-label="Hold notes"
          title="Played notes keep sounding until Hold is off" onclick={() => { latch = !latch; }}>
          <i class="cx-fn-led" aria-hidden="true"></i><span class="label-11">Hold</span></button>
      </div>
      <button type="button" class="cx-pad is-function" aria-pressed={chromatic} disabled={track.kind !== 'melodic'}
        aria-label={`Pad keyboard: ${keyboard}`} title={track.kind === 'melodic' ? 'Cycle: chromatic, chords, off' : 'Drum tracks have no keyboard'}
        onclick={cycleKeyboard}>
        <i class="cx-fn-led" class:is-chords={chords} aria-hidden="true"></i><span class="label-11">{chords ? 'Chords' : 'Chromatic'}</span></button>
      <div class="cx-fn-split">
        <button type="button" class="cx-pad is-function is-half" aria-pressed={velocityMode === 'accent'} aria-label="Accent"
          title="New steps accented at full velocity; played notes at full velocity" onclick={() => pickVelocity('accent')}>
          <i class="cx-fn-led" aria-hidden="true"></i><span class="label-11">Accent</span></button>
        <button type="button" class="cx-pad is-function is-half" aria-pressed={velocityMode === 'vel90'} aria-label="Fixed velocity 90%"
          title="New steps and played notes at 90% velocity" onclick={() => pickVelocity('vel90')}>
          <i class="cx-fn-led" aria-hidden="true"></i><span class="label-11">Vel 90</span></button>
      </div>
    </div>
  </div>
</section>
