<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import engineWasmUrl from '../wasm/confu_web.wasm?url';
  import { ActionMap, connectMidi, MidiNotes } from '../actions';
  import { BlocksWorkspace, type WorkspaceState } from '../blocks/workspace';
  import { CONDITIONS, DocumentCore, BAR_STEPS, GROUP_LIMITS, MAX_STEPS, SEND_LETTERS, type Group, type SoundPreviewKind, type DocumentCommand, type SongDocument, type Step, type StepEdit, type LockEdit, type TrackMachine } from '../document';
  import { arrangementAt, nextBar, positionAt } from '../clock';
  import { SCOPE_VALUES, type BlockSignal } from '../messages';
  import { AudioRecoveryError, EngineHost, type RepeatHit } from '../engine';
  import { ARP_PATTERNS, Encoder } from '../protocol';
  import { MAX_SONG_WAV_SECONDS, SONG_WAV_RATE, SONG_WAV_TAIL_SECONDS } from '../wav';
  import { maxTakeBars } from '../take';
  import { descriptor, format, toNormalized } from '../params';
  import { loadLibrary, newId, rememberSong, lastSongId, type SongEntry, type SongSave } from '../store';
  import Automation from './Automation.svelte';
  import BandDisplay from './BandDisplay.svelte';
  import ScreenWheel from './ScreenWheel.svelte';
  import { memberOf } from './band';
  import { drawScope, measureScope } from './scope';
  import Control from './Control.svelte';
  import InstrumentFace from './InstrumentFace.svelte';
  import { faceOf } from './faces';
  import { readTrackFile } from '../track-file';
  import InstrumentPanel from './InstrumentPanel.svelte';
  import GroupPanel from './GroupPanel.svelte';
  import KnobLibrary from './KnobLibrary.svelte';
  import { factoryCaps, type KnobPreferences } from './knob-library';
  import { knobStore } from './knob-store.svelte';
  import Joystick from './Joystick.svelte';
  import Crossfader from './Crossfader.svelte';
  import EqCurve from './EqCurve.svelte';
  import MixerArea from './MixerArea.svelte';
  import MainDisplay from './MainDisplay.svelte';
  import SoundPreview from './SoundPreview.svelte';
  import PatternMap from './PatternMap.svelte';
  import PadGrid from './PadGrid.svelte';
  import Stage from './Stage.svelte';
  import TrackStrip from './TrackStrip.svelte';
  import HoldButton from './HoldButton.svelte';
  import Pedalboard from './Pedalboard.svelte';
  import PianoRoll, { SCALES } from './PianoRoll.svelte';
  import Segments from './Segments.svelte';
  import SongArea from './SongArea.svelte';
  import Speaker from './Speaker.svelte';
  import { freeChannels, freshIds, splitCommands } from './studio-document';
  import { letterOf, returnName } from './returns';
  import type { ChainTarget } from './Pedalboard.svelte';
  import { groupAfterMove, groupName, groupOf, members } from './groups';
  import { CHORDS, chordId, chordLabel } from './chords';
  import { blankStep, controls, light, noteName, midiNoteRange, octaveBase, performanceControl, swingControl, tempoControl as songTempo, toneOf, withLive, screenBanks, type ControlModel, type Page, type Track } from './controls';
  import playIcon from './design/icons/play.svg';
  import stopIcon from './design/icons/stop.svg';
  import pauseIcon from './design/icons/pause.svg';
  import recordIcon from './design/icons/record.svg';
  import recordOnIcon from './design/icons/record-on.svg';
  import instrumentIcon from './design/icons/keyboard-keys.svg';
  import closeIcon from './design/icons/close.svg';
  import TrackChip from './TrackChip.svelte';
  import { readMeters, sameMeters, type Meter } from './meter';
  import { Guard } from './guard';
  import { comboOf } from './keys';
  import { keyStore } from './keys-store.svelte';
  import KeyBindings from './KeyBindings.svelte';
  import PerformKey from './PerformKey.svelte';
  import { clearCommand, clearTarget, clearWarning } from './clear';

  const soundGroups = [
    { id: 'sound', label: 'Source' }, { id: 'filter', label: 'Filter' }, { id: 'amp', label: 'Envelope' },
  ] as const;
  const patternLabel = (index: number) => `A${String(index + 1).padStart(2, '0')}`;
  const idleTips = ['Tap a pad to start a beat.', 'Hold a pad to shape its hit.', 'Tap BPM to set the tempo.', 'Hold A or B to store a scene.'];
  const playbackTips = ['Keep records the next bars to WAV; drag it for more.', 'Hold Fill to play fill trigs.', 'Try the crossfader after storing scenes A and B.', 'Double-tap a track key to mute it.'];
  /** Fixed design size of the box, in CSS pixels before the stage scales it. */
  const DEVICE = { width: 980, height: 1340 };
  const SIDE_WIDTH = 360;
  /** Narrow windows: at most this much more box height (design px). */
  const GROW = 560;
  /** How much taller the stage made the box for a tall, narrow window. The
   * extra height goes to plain chassis above the performance strip and
   * above the tracks stripe, and to a taller screen, pads and tracks stripe;
   * the performance strip keeps its height. */
  let extra = $state(0);
  const growth = $derived({
    air: Math.round(Math.min(64, extra * 0.12)),
    screen: Math.round(Math.min(170, extra * 0.3)),
    strip: Math.round(Math.min(56, extra * 0.1)),
  });
  /** What is left of the extra height lands in the middle area; the mixer's
   * faders grow by it so tall phones get longer throws. */
  const middleGrow = $derived(Math.max(0, extra - 2 * growth.air - growth.screen - growth.strip));
  const noteKeys = 'zsxdcvgbhnjm';
  const seqParam = descriptor('confu.seq').params;
  const patternParam = seqParam.findIndex((p) => p.id === 'pattern');
  const songModeParam = seqParam.findIndex((p) => p.id === 'song');
  const muteParam = seqParam.findIndex((p) => p.id === 'mute');
  const fillParam = seqParam.findIndex((p) => p.id === 'fill');
  const heldKeys = new Map([['KeyF', 'fill'], ['KeyG', 'repeat'], ['KeyH', 'arp']]);
  let workspace = $state.raw<BlocksWorkspace | null>(null);
  let host: EngineHost | null = null;
  let opening: Promise<EngineHost> | null = null;
  let playIntent = false;
  let lastRecovery = -Infinity;
  let transportSongGeneration = 0;
  let disposed = false;
  let snapshotFrame = 0;
  let heldControl: string | null = null;
  let readoutTimer: ReturnType<typeof setTimeout> | undefined;
  let raf = 0;
  let scope = $state<HTMLCanvasElement>();
  let instrumentScope = $state<HTMLCanvasElement>();
  const idleWave = new Float32Array(SCOPE_VALUES);
  let latestWave: { block: number; values: Float32Array } | undefined;
  let capLibrary: { show: () => void };
  let settings: HTMLDialogElement;
  let keyBindings: KeyBindings;
  let disconnectMidi = $state<(() => void) | undefined>();
  let midiConnecting = $state(false);
  let midiStatus = $state('');
  const midiNotes = new MidiNotes(playMidi);

  async function toggleMidi() {
    if (disconnectMidi) {
      disconnectMidi();
      disconnectMidi = undefined;
      midiStatus = '';
      return;
    }
    midiConnecting = true;
    midiStatus = '';
    try {
      if (typeof navigator.requestMIDIAccess !== 'function') throw new Error('MIDI input is unavailable in this browser.');
      // Both requests must start in the button gesture.
      const [midi, audio] = await Promise.allSettled([
        connectMidi(midiNotes, (count, unavailable) => {
          midiStatus = count ? `${count} MIDI input${count === 1 ? '' : 's'} connected.`
            : unavailable ? 'MIDI device could not be opened.' : 'Connect a MIDI controller.';
        }),
        startAudio(),
      ]);
      if (midi.status === 'rejected') throw midi.reason;
      if (disposed || audio.status === 'rejected') midi.value();
      if (audio.status === 'rejected') throw audio.reason;
      if (!disposed) disconnectMidi = midi.value;
    } catch (error) {
      midiStatus = error instanceof DOMException && error.name === 'NotAllowedError'
        ? 'MIDI permission was denied.' : error instanceof Error ? error.message : 'MIDI could not be enabled.';
    } finally { midiConnecting = false; }
  }
  let screensaver = $state(false);
  let tip = $state(0);
  let lastInteraction = 0;
  let nextTip = 0;
  let stick: { release: () => void };
  const knobPreferences = $derived(knobStore.preferences);
  const physicalCaps = $derived.by(() => {
    const caps = new Map([...factoryCaps, ...knobPreferences.imported].map((cap) => [cap.id, cap]));
    return knobPreferences.slots.map((id) => caps.get(id));
  });
  const knobLabels = ['BPM', 'Swing', 'Src 1', 'Src 2', 'Src 3', 'Src 4'];
  function changeCaps(next: KnobPreferences) {
    if (!knobStore.set(next)) status = 'The knob library could not be saved in this browser.';
  }

  let tapTimes: number[] = [];
  /** REPEAT and ARP on the strip. While the song plays (and does not
   * record) they are held: the master's punch repeat, plain or pitched as an
   * arpeggio. Otherwise a tap switches the selected track's note repeat or
   * arpeggiator, which records; they start off whenever the mode changes. */
  const PERFORM_RATES = [
    { label: '1/4', ticks: 960, div: 3 }, { label: '1/8', ticks: 480, div: 2 }, { label: '1/16', ticks: 240, div: 1 },
    { label: '1/16T', ticks: 160, div: 4 }, { label: '1/32', ticks: 120, div: 0 }, { label: '1/32T', ticks: 80, div: 5 },
  ] as const;
  let repeatRate = $state(2);
  let arpRate = $state(2);
  /** Index into ARP_PATTERNS. */
  let arpStyle = $state(0);
  let trackPerform = $state<'off' | 'repeat' | 'arp'>('off');
  let masterHeld = $state<{ repeat: boolean; arp: boolean }>({ repeat: false, arp: false });
  /** Pad and roll keys shared by the sequencer and the piano roll: the
   * scale (picked in the roll, lit on the pads) and chromatic pads stay
   * across tracks; HOLD ends with the track. */
  let chromatic = $state(false);
  let chords = $state(false);
  let hold = $state(false);
  /** Stop's tape stop length in beats (0 off), kept in this browser. */
  const TAPE_STOP_BEATS = [0, 0.5, 1, 2, 4] as const;
  let tapeStopBeats = $state(2);
  let tapeStop: { timer: ReturnType<typeof setTimeout>; block: number } | null = null;
  /** KEEP: the take's length in bars, the running take, and bars done. */
  let keepBars = $state(1);
  let take = $state.raw<{ stop: () => void } | null>(null);
  let takeDone = $state(0);
  let rollScale = $state({ key: 0, name: 'Chromatic' });
  let reduced = $state(false);
  let speakerPulse = $state(0);
  /** Holding the master key throws a party: the Band takes the screen, the
   * speaker flashes and the keys hop on every beat (the tempo's, when stopped). */
  let party = $state(false);
  let partyBeat = $state(0);
  function toggleParty() {
    party = !party;
    speakerMessage = party ? 'PARTY! HOLD MST TO STOP' : 'PARTY OVER';
  }
  $effect(() => {
    if (!party) return;
    const hop = () => untrack(() => { partyBeat++; speakerPulse++; });
    if (playing) { void position.beat; void position.bar; hop(); return; }
    const timer = setInterval(hop, 60000 / (song?.tempo ?? 120));
    return () => clearInterval(timer);
  });
  let speakerMessage = $state('');
  /** The middle of the box shows one of these; the gear tabs choose. The
   * PROJECT tab above them opens the song area ('song'). */
  const areas = [
    { id: 'seq', label: 'Seq' },
    { id: 'mixer', label: 'Mixer' },
    { id: 'roll', label: 'Roll' },
    { id: 'automation', label: 'Automation' },
  ] as const;
  type Area = typeof areas[number]['id'] | 'song';
  let area = $state<Area>('seq');
  /** Narrow windows show the side gear as drawers. */
  let drawer = $state<'left' | 'right' | null>(null);
  let sidesInline = $state(true);
  /** Wide windows: the side panels open on their keys and close again on
   * the key or their X. */
  let panels = $state({ left: false, right: false });
  const leftOpen = $derived(sidesInline ? panels.left : drawer === 'left');
  const rightOpen = $derived(sidesInline ? panels.right : drawer === 'right');
  let drawerTrigger: HTMLElement | null = null;
  let heldStep = $state<number | null>(null);
  /** The pick a held pad starts; it ends with the hold (Escape, another page). */
  let picked = $state.raw<number[]>([]);
  $effect(() => { if (heldStep === null) picked = []; });
  // Another track ends the pick (its steps are another lane's).
  $effect(() => { void selectedTrack; untrack(() => { heldStep = null; }); });
  let seqOffset = $state(0);
  let mixerScroll = $state<HTMLElement>();
  let stripRail = $state<HTMLDivElement>();
  let keysEcho = -1;
  // The mixer strips and the track keys share columns: scrolling either
  // (a swipe, or focus moving onto a hidden strip) scrolls both.
  $effect(() => {
    const mixer = mixerScroll;
    const keys = stripRail;
    if (!mixer || !keys) return;
    mixer.scrollLeft = keys.scrollLeft;
    const follow = () => {
      if (keys.scrollLeft === mixer.scrollLeft) return;
      keys.scrollLeft = mixer.scrollLeft;
      // The keys' scroll event comes back later; that echo must not pull the mixer back.
      keysEcho = keys.scrollLeft;
    };
    mixer.addEventListener('scroll', follow, { passive: true });
    return () => mixer.removeEventListener('scroll', follow);
  });
  let sceneMix = $state(0);
  /** Each lane's playhead: the step it is on and the loops it has played. */
  let heads = $state.raw<Record<number, { pattern: number; step: number; lap: number }>>({});
  /** The selected synth's cutoff as it sounds now (Rust telemetry), or 0. */
  let liveCutoff = $state(0);
  /** Automated params' live positions (0–1) by control id, while playing. */
  let liveValues = $state<Record<string, number>>({});
  let picker = $state<'add' | 'replace' | null>(null);
  let chainTarget = $state<ChainTarget>('voice');
  /** The return channel the effects panel shows when `chainTarget` is 'return'. */
  let returnSend = $state(0);
  /** The returns fold into the master's key and strip: the master key opens
   * and closes them in the mixer; elsewhere they stay folded. */
  let mainsOpen = $state(true);
  const mainsFolded = $derived(area !== 'mixer' || !mainsOpen);
  let pendingGraph = $state(false);
  let linkedControl = $state<string | null>(null);
  let confirming = $state<'delete' | 'replace' | null>(null);
  let pendingMachine: TrackMachine | null = null;
  /** The instrument module a pending replacement installs (the synth when absent). */
  let pendingModule: string | undefined;
  let selectedForConfirm = $state<number | null>(null);
  let deleteNotice = $state(false);
  let deleteUndoRevision = $state(-1);
  let deleteTimer: ReturnType<typeof setTimeout> | undefined;
  /** What the undo toast names: "Track deleted", "Mix reset". */
  let deleteText = $state('Track deleted');
  /** The master bar's clear key: what it acts on (or why not), and whether
   * it waits for confirmation. Any selection change cancels. */
  let clearing = $state(false);
  const punches = new Map<string, Set<string>>();
  let fill = $state(false);
  let performanceValues = $state<Record<string, number>>({});
  /** COPY: the shown bar of every track, or the picked steps of one track
   * (offsets from the first, with all their properties). */
  type Clipboard = { kind: 'bar'; tracks: Map<number, (Step | null)[]> } | { kind: 'steps'; steps: [number, Step | null][] };
  let clipboard = $state.raw<Clipboard | null>(null);
  const performanceActions = new ActionMap([
    { id: 'fill', label: 'Fill', kind: 'hold', run: (value) => { fill = value > 0; applyFill(); } },
    { id: 'repeat', label: 'Repeat', kind: 'hold', run: (value) => perform('repeat', value > 0) },
    { id: 'arp', label: 'Arpeggiator', kind: 'hold', run: (value) => perform('arp', value > 0) },
  ]);

  let song = $state.raw<SongDocument | null>(null);
  // Bad audio (see guard.ts): tripped pedals and those flashing back on.
  const guard = new Guard();
  let tripDue = false;
  let tripped = $state.raw<ReadonlySet<number>>(new Set());
  let recovering = $state.raw<ReadonlySet<number>>(new Set());

  async function settleTrips() {
    if (!song || graphBusy) return;
    tripDue = false;
    const command = guard.pending(song);
    if (command && !(await editGraph(command))) tripDue = true;
    else guard.settled();
    tripped = guard.tripped();
  }

  async function switchOn(block: number) {
    const command = song && guard.switchOn(song, block);
    if (!command || !(await editGraph(command))) return false;
    guard.forget(block);
    tripped = guard.tripped();
    recovering = new Set([...recovering, block]);
    setTimeout(() => { recovering = new Set([...recovering].filter((id) => id !== block)); }, 1000);
    return true;
  }
  let wsState = $state.raw<WorkspaceState | null>(null);
  let library = $state.raw<SongEntry[]>([]);
  /** The screen's slider wheel: banks of four, turned by a sideways swipe. */
  let bankId = $state('main:0');
  let theme = $state<'studio' | 'stage'>('studio');
  let selectedTrack = $state<number | null>(null);
  let lastMelodic: number | null = null;
  let selectedStep = $state(0);
  let pattern = $state(0);
  let position = $state.raw(positionAt(0));
  let hits = $state.raw<ReadonlyMap<number, number>>(new Map());
  let playing = $state(false);
  let starting = $state(false);
  let recording = $state(false);
  /** Runtime metronome: never saved in the song. */
  let click = $state(false);
  let countingIn = $state(false);
  let arrangementMode = $state(false);
  /** Where song mode is playing: section and progress through it. */
  let songAt = $state.raw<{ index: number; progress: number } | undefined>(undefined);
  let shifted = $state(false);
  let hints = $state(false);
  let octave = $state(0);
  let status = $state('');
  let wavProgress = $state<number | null>(null);
  let wavFile = $state<{ blob: Blob; title: string } | null>(null);
  let wavRender: AbortController | undefined;
  let audioStatus = $state('');
  /** Notices pop up over the device: a message goes after a few seconds, an
   * audio problem stays until it clears, and a tap puts either away. */
  const toast = $derived(status || audioStatus);
  let toastHidden = $state('');
  $effect(() => {
    const text = status;
    if (!text) return;
    const timer = setTimeout(() => { if (status === text) status = ''; }, 5000);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    const text = audioStatus;
    if (!/recovered|resynced/i.test(text)) return;
    const timer = setTimeout(() => { if (audioStatus === text) audioStatus = ''; }, 5000);
    return () => clearTimeout(timer);
  });
  let muted = $state.raw<Set<number>>(new Set());
  let solo = $state.raw<Set<number>>(new Set());
  let muteTick = $state(-1);
  const silenced = $derived(new Set((song?.tracks ?? []).filter((lane) => muted.has(lane.id) || (solo.size && !solo.has(lane.id))).map((lane) => lane.id)));
  let meters = $state.raw<Record<string, Meter>>({});
  /** Overs count per meter when its clip light was last cleared. */
  let clipBase = $state.raw<Record<string, number>>({});
  const clips = $derived(new Set(Object.entries(meters)
    .filter(([key, value]) => value.overs > ((clipBase[key] ?? 0) > value.overs ? 0 : clipBase[key] ?? 0))
    .map(([key]) => key)));
  function clearClips() { clipBase = Object.fromEntries(Object.entries(meters).map(([key, value]) => [key, value.overs])); }
  let displaySignals = $state.raw<BlockSignal[]>([]);
  /** Transport ticks, only while a ducker's curve is on screen. */
  let duckTick = $state(0);
  const masterDisplay = $derived(displaySignals.find((frame) => frame.block === masterId));
  const correlation = $derived(Math.round((masterDisplay?.correlation ?? 0) * 20) / 20);
  const limiterReduction = $derived(displaySignals.find((frame) => frame.block === song?.routing.limiter)?.reduction ?? 0);
  /** Spectrum (64 log bands, dB) by block, for the EQ screens. */
  const spectra = $derived(Object.fromEntries(displaySignals.filter((frame) => frame.spectrum).map((frame) => [frame.block, frame.spectrum!])) as Record<number, ArrayLike<number>>);
  /** Gain reduction by block, for the pedals' meters. */
  const reductions = $derived(Object.fromEntries(displaySignals.map((frame) => [frame.block, frame.reduction])) as Record<number, number>);
  const punchReduction = $derived(displaySignals.find((frame) => frame.block === punchBlock)?.reduction ?? 0);
  const toDb = (gain: number) => gain > 0.0001 ? (20 * Math.log10(gain)).toFixed(1) : '−∞';
  let readout = $state<{ id: string; caption: string; value: string } | null>(null);
  /** U19: the screen's details (tempo, click, state, the area's status) show
   * only while asked for and close on their own. */
  let screenInfo = $state(false);
  let screenInfoTimer: ReturnType<typeof setTimeout> | undefined;
  function showInfo(open: boolean) {
    clearTimeout(screenInfoTimer);
    screenInfo = open;
    if (open) screenInfoTimer = setTimeout(() => { screenInfo = false; }, 6000);
  }
  /** U19: the mix page shows one big meter; the rest on a tap. */
  let meterInfo = $state(false);

  const track = $derived(song?.tracks.find((lane) => lane.id === selectedTrack) ?? song?.tracks[0]);
  const clearable = $derived(song ? clearTarget(song, chainTarget, track, returnSend) : 'No song');
  const clearKey = $derived(`${chainTarget}:${track?.id}:${returnSend}`);
  $effect(() => { void clearKey; clearing = false; });
  const lane = $derived(track?.patterns[pattern] ?? []);
  const secondLayer = $derived(shifted);
  const punchBlock = $derived(song?.routing.master.find((effect) => effect.module === 'confu.punch')?.id);
  /** Main opens on the track sound and master filter, with the sends in the next bank. */
  const mainControls = $derived.by(() => {
    if (!workspace || !song || !track) return [];
    const usable = (list: ControlModel[]) => list.filter((control) => !control.disabled);
    const sound = usable(controls(workspace, song, track.kind === 'drum' || ['confu.piano', 'confu.sampler'].includes(trackVoice?.instrument.module ?? '') ? 'sound' : 'filter', track, pattern, selectedStep)).slice(0, 3);
    // The master filter gesture; a song without Punch FX gets the
    // track's volume there instead of an empty knob.
    const volume = usable(controls(workspace, song, 'amp', track, pattern, selectedStep)).filter((control) => control.label.endsWith('Vol') || control.label === 'Volume');
    const filter = punchBlock === undefined ? volume.slice(-1) : [performanceControl('master-filter', 'M.Filt', 'Master Filter', performanceValues[`${punchBlock}:filter`] ?? 0, -1, 1)];
    return [...sound, ...filter];
  });
  /** Every bank the wheel turns through, in order. The held step's banks
   * come first; the mixer tab starts on the channel EQ; the wheel wraps. */
  const banks = $derived(workspace && song && track
    ? screenBanks(workspace, song, track, pattern, selectedStep, { held: heldStep !== null, mixer: area === 'mixer', perform: mainControls })
    : []);
  const bankIndex = $derived(Math.max(0, banks.findIndex((bank) => bank.id === bankId)));
  /** While a step is held, the instrument's controls show that step's locks. */
  function locked(control: ControlModel): ControlModel {
    if (heldStep === null || !track || !control.id.startsWith(`${track.instrument}:`)) return control;
    const param = control.id.slice(String(track.instrument).length + 1);
    const value = param === 'accented' ? Number(!!lane[heldStep]?.accent) : lane[heldStep]?.locks[param];
    const definition = trackVoice ? descriptor(trackVoice.instrument.module).params.find((p) => p.id === param) : undefined;
    if (value === undefined || !definition) return control;
    const text = format(definition, value);
    return { ...control, normal: toNormalized(definition, value), text, segment: `${text}`, label: `${control.label}·L` };
  }
  const bank = $derived(banks[bankIndex]);
  const page = $derived<Page>(bank?.page ?? 'main');
  const screenControls = $derived((bank?.controls ?? []).map(locked).map(withLive(liveValues)));
  const soundOpen = $derived(soundGroups.some((group) => group.id === page));
  const previewKind = $derived.by((): Exclude<SoundPreviewKind, 'chorus'> | null => {
    if (!track) return null;
    if (track.kind === 'drum') {
      // Every drum control shapes the voice the lane plays.
      return (page === 'sound' || page === 'amp' || (page === 'main' && readout?.id.startsWith(`${track.instrument}:`)))
        ? 'voice' : null;
    }
    if (trackVoice?.instrument.module === 'confu.piano') return null;
    if (page === 'filter' || page === 'amp') return page;
    if (page !== 'main' || !readout) return null;
    if (/:(cutoff|resonance|env_amount|filter_decay)$/.test(readout.id)) return 'filter';
    if (/:(attack|decay|sustain|release)$/.test(readout.id)) return 'amp';
    return null;
  });
  const previewControls = $derived(previewKind && workspace && song && track
    ? (previewKind === page ? screenControls
      : controls(workspace, song, previewKind === 'voice' ? 'sound' : previewKind, track, pattern, selectedStep))
    : []);
  const visibleSliders = $derived(screenControls);
  /** The tab below decides what the screen's bottom line reports when no
   * control is being touched, so each tab gets its own status. */
  const areaContext = $derived.by((): string[] => {
    if (!song || !track) return [];
    const trig = lane[selectedStep];
    if (area === 'mixer' && page === 'mix') {
      const values = new Map(workspace?.parameters(song.routing.mixer).map(({ id, value }) => [id, value]) ?? []);
      const channel = song.routing.voices.find((voice) => voice.instrument.id === track.instrument)?.channel ?? 0;
      const percent = (id: string) => `${Math.round((values.get(`ch${channel + 1}_${id}`) ?? 0) * 100)}%`;
      return [...song.routing.returns.slice(0, 2).map((entry) => `${returnName(entry)} ${percent(`send_${SEND_LETTERS[entry.send]}`)}`),
        `Limit ${limiterReduction.toFixed(1)} dB`];
    }
    if (area === 'mixer') {
      return [`Out ${toDb(masterDisplay?.truePeak ?? 0)} dBTP`, `${(masterDisplay?.lufs ?? -70) > -70 ? masterDisplay!.lufs.toFixed(1) : '−∞'} LUFS`,
        `Limit ${limiterReduction.toFixed(1)} dB`];
    }
    if (area === 'roll' && track.kind === 'melodic') {
      return [`Step ${selectedStep + 1}`, trig ? noteName(track, trig.note ?? 0) : 'No note', `Root ${noteName(track, 0)}`];
    }
    if (area === 'automation') {
      const locked = lane.slice(0, track.length).filter((step) => step && Object.keys(step.locks).length).length;
      return [`${locked} locked step${locked === 1 ? '' : 's'}`, `Step ${selectedStep + 1}`];
    }
    if (area === 'song') {
      const rows = song.arrangement.length;
      return [arrangementMode ? 'Song mode' : 'Pattern mode', rows ? `${rows} section${rows === 1 ? '' : 's'}` : 'No sections',
        ...(songAt ? [`Section ${songAt.index + 1}`] : [])];
    }
    const on = lane.slice(0, track.length).filter(Boolean).length;
    return [`${patternLabel(pattern)} · ${on}/${track.length} steps`, `Step ${selectedStep + 1}${trig ? ` · ${Math.round(trig.velocity * 100)}%` : ''}`];
  });
  function turnTo(id: string) {
    const next = banks.find((entry) => entry.id === id);
    if (!next || next.id === bankId) return;
    bankId = next.id;
    readout = null;
    linkedControl = null;
    speakerMessage = next.name.toUpperCase();
  }
  /** Track keys and mixer strips share one fixed column width: ten columns
   * across the box (the scrolling tracks and groups, then the pinned returns
   * and master), so a strip never changes size when the returns fold. */
  const VISIBLE_COLUMNS = 10;
  const COLUMNS = (() => {
    const gap = 6;
    // Inner width of the strip (892) less the add key, pinned divider and gaps.
    return { width: Math.floor((892 - 12 - 12 - 52 - gap * (VISIBLE_COLUMNS - 3)) / VISIBLE_COLUMNS), gap };
  })();
  const mixerChannels = descriptor('confu.mixer').params.filter((param) => /^ch\d+_gain$/.test(param.id)).length;
  const trackHead = $derived(track ? heads[track.id] : undefined);
  const playhead = $derived(playing && trackHead?.pattern === pattern ? trackHead.step : -1);
  const lights = $derived(workspace && song && track ? workspace.stepLights(track.id, pattern, trackHead?.pattern === pattern ? trackHead.lap : 0, fill) : []);
  const trackInfo = $derived(workspace && song && track ? workspace.trackInfo(track.id) : null);
  const trackVoice = $derived(song?.routing.voices.find((voice) => voice.instrument.id === track?.instrument));
  const visiblePedals = $derived.by(() => {
    if (!song || !rightOpen || screensaver) return [];
    if (chainTarget === 'master') return song.routing.master;
    if (chainTarget === 'return') return song.routing.returns.find((entry) => entry.send === returnSend)?.effects ?? [];
    if (chainTarget === 'group') {
      return song.routing.groups?.find((group) => group.strip.id === trackVoice?.group)?.effects ?? [];
    }
    return trackVoice?.effects ?? [];
  });
  const showsDucker = $derived(visiblePedals.some((effect) => effect.module === 'confu.ducker'));
  const channelTap = $derived(trackVoice?.effects.at(-1)?.id ?? track?.instrument);
  const channelDisplay = $derived(displaySignals.find((frame) => frame.block === channelTap));
  const trackLevels = $derived(Object.fromEntries(song?.routing.voices.map((voice) => [
    voice.instrument.id, meters[`track:${voice.instrument.id}`]?.level ?? 0,
  ]).concat(song.routing.groups?.map((group) => [group.strip.id, meters[`group:${group.strip.id}`]?.level ?? 0]) ?? []) ?? []));
  const pitchBase = $derived.by(() => {
    if (!workspace || !song || !track || !trackInfo?.pitchParam) return null;
    return workspace.parameters(track.instrument).find((p) => p.id === trackInfo.pitchParam)?.value ?? null;
  });
  const channelEq = $derived.by(() => {
    if (!workspace || !song || !track) return null;
    const channel = song.routing.voices.find((voice) => voice.instrument.id === track.instrument)?.channel ?? 0;
    const params = workspace.parameters(song.routing.mixer);
    const value = (id: string) => params.find((p) => p.id === `ch${channel + 1}_${id}`)?.value ?? 0;
    return {
      low: value('eq_low'), mid: value('eq_mid'), freq: value('eq_mid_freq') || 1000, high: value('eq_high'),
      lowFreq: value('eq_low_freq') || 120, q: value('eq_mid_q') || 0.8, highFreq: value('eq_high_freq') || 8000,
    };
  });
  const tempoControl = $derived(song ? songTempo(song) : undefined);
  const swing = $derived(song ? swingControl(song) : undefined);
  const liveEdits = $derived([...banks.flatMap((entry) => entry.controls), ...(tempoControl ? [tempoControl] : []), ...(swing ? [swing] : [])]);
  const masterId = $derived(song?.routing.limiter);
  const kickLanes = $derived(song?.tracks.filter((lane) => lane.kind === 'drum' && lane.note === 0).map((lane) => lane.id) ?? []);
  // Graph edits apply live; only an unacknowledged one blocks the next.
  const graphBusy = $derived(starting || pendingGraph);

  function refresh() {
    if (!workspace) return;
    wsState = workspace.state;
    const read = workspace.snapshot();
    if (song !== read.song) {
      const ids = new Set(read.song.tracks.map((lane) => lane.id));
      const hadSolo = solo.size > 0;
      if ([...muted].some((id) => !ids.has(id))) muted = new Set([...muted].filter((id) => ids.has(id)));
      if ([...solo].some((id) => !ids.has(id))) solo = new Set([...solo].filter((id) => ids.has(id)));
      const performanceKeys = Object.keys(performanceValues);
      if (performanceKeys.length) {
        const { routing } = read.song;
        const punchIds = new Set([
          ...routing.master, ...routing.voices.flatMap((voice) => voice.effects),
          ...(routing.groups ?? []).flatMap((group) => group.effects),
        ].filter((effect) => effect.module === 'confu.punch').map((effect) => effect.id));
        for (const key of performanceKeys) {
          if (!punchIds.has(Number(key.split(':', 1)[0]))) delete performanceValues[key];
        }
      }
      song = read.song;
      if (hadSolo && !solo.size) applyMute();
    }
    if (!song.tracks.some((t) => t.id === selectedTrack)) {
      midiNotes.clear();
      selectedTrack = song.tracks[0]?.id ?? null;
    }
    if (track) selectedStep = Math.min(selectedStep, track.length - 1);
    if (area === 'roll' && track?.kind !== 'melodic') showArea('seq');
  }

  function changed() {
    if (!snapshotFrame) snapshotFrame = requestAnimationFrame(() => {
      snapshotFrame = 0;
      refresh();
      const current = liveEdits.find((item) => item.id === readout?.id);
      if (current && readout?.value !== current.segment) readout = { id: current.id, caption: current.label, value: current.segment };
    });
  }

  function report(error: unknown) {
    status = error instanceof Error ? error.message : String(error);
  }

  function uncaught(event: ErrorEvent | PromiseRejectionEvent) {
    const error = 'reason' in event ? event.reason : event.error ?? event.message;
    // The browser reports a layout loop it already handled as an error; it is not one.
    if (!('reason' in event) && /^ResizeObserver loop/.test(event.message)) return;
    report(`Something broke: ${error instanceof Error ? error.message : String(error)}`);
  }

  function showScreensaver() {
    tip = 0;
    nextTip = performance.now() + 8000;
    screensaver = true;
  }

  /** The ember ring where a tap woke the screen. */
  let ripple = $state<{ x: number; y: number; key: number } | null>(null);
  function wakeScreen(restoreFocus = false, member?: number, at?: { x: number; y: number }) {
    lastInteraction = performance.now();
    if (!screensaver) return;
    screensaver = false;
    if (at && !reduced) ripple = { ...at, key: performance.now() };
    if (member !== undefined) {
      selectTrack(member);
      const name = song?.tracks.find((lane) => lane.id === member)?.name;
      if (name) speakerMessage = `${name.toUpperCase()} UP FRONT`;
      restoreFocus = false;
    }
    if (restoreFocus) void tick().then(() => document.querySelector<HTMLElement>('.cx-bank-tab[aria-selected="true"]')?.focus({ preventScroll: true }));
  }

  onMount(() => {
    const motion = matchMedia('(prefers-reduced-motion: reduce)');
    const reduce = () => { reduced = motion.matches; };
    const release = () => {
      shifted = false;
      for (const end of typedNotes.values()) end();
      typedNotes.clear();
      stick?.release();
      performanceActions.releaseSources(() => true);
      releasePunches();
      midiNotes.clear();
      host?.releaseAuditions();
    };
    const releaseKey = (event: KeyboardEvent) => {
      const action = heldKeys.get(event.code);
      if (action) performanceActions.dispatch(action, event.code, 'release');
    };
    const visibility = () => {
      wakeScreen();
      if (document.visibilityState !== 'hidden') return;
      release();
      void workspace?.flush();
    };
    const activity = (event: Event) => {
      if (event.target instanceof Element && event.target.closest('.cx-attract')) {
        if (!(event instanceof KeyboardEvent) || event.key === 'Enter' || event.key === ' ') return;
        if (event.key === 'Escape') event.preventDefault();
        wakeScreen(true);
      } else wakeScreen();
    };
    const motionActivity = (event: PointerEvent) => { if (event.buttons) activity(event); };
    lastInteraction = performance.now();
    const idleTimer = window.setInterval(() => {
      if (document.hidden) return;
      const now = performance.now();
      if (screensaver) {
        if (now >= nextTip) { tip = (tip + 1) % (playing ? playbackTips : idleTips).length; nextTip = now + 8000; }
      } else if (song && now - lastInteraction >= (playing ? 60000 : 30000) && !recording && !drawer && !heldControl
        && !pendingGraph && !document.querySelector('dialog[open]')) showScreensaver();
    }, 1000);
    reduce();
    motion.addEventListener('change', reduce);
    window.addEventListener('blur', release);
    window.addEventListener('keyup', releaseKey);
    // A failure anywhere shows on the notice line, so it can be reported instead of a silent dead key.
    window.addEventListener('error', uncaught);
    window.addEventListener('unhandledrejection', uncaught);
    window.addEventListener('pointerdown', activity, true);
    window.addEventListener('pointermove', motionActivity, true);
    window.addEventListener('keydown', activity, true);
    window.addEventListener('wheel', activity, { capture: true, passive: true });
    document.addEventListener('visibilitychange', visibility);
    try { setTheme(localStorage.getItem('confu.gb1.theme') === 'stage' ? 'stage' : 'studio'); } catch { setTheme('studio'); }
    try {
      const beats = Number(localStorage.getItem('confu.gb1.tapeStop') ?? 2);
      if ((TAPE_STOP_BEATS as readonly number[]).includes(beats)) tapeStopBeats = beats;
    } catch { /* preference */ }
    void initialize().catch(report);
    raf = requestAnimationFrame(draw);
    return () => {
      disposed = true;
      disconnectMidi?.();
      cancelAnimationFrame(raf);
      cancelAnimationFrame(snapshotFrame);
      clearTimeout(readoutTimer);
      clearTimeout(deleteTimer);
      clearInterval(idleTimer);
      motion.removeEventListener('change', reduce);
      window.removeEventListener('blur', release);
      window.removeEventListener('keyup', releaseKey);
      window.removeEventListener('error', uncaught);
      window.removeEventListener('unhandledrejection', uncaught);
      window.removeEventListener('pointerdown', activity, true);
      window.removeEventListener('pointermove', motionActivity, true);
      window.removeEventListener('keydown', activity, true);
      window.removeEventListener('wheel', activity, true);
      document.removeEventListener('visibilitychange', visibility);
      void workspace?.close().catch(report);
      void host?.close().catch(report);
      wavRender?.abort();
    };
  });

  async function initialize() {
    const core = await DocumentCore.load();
    if (disposed) { core.close(); return; }
    workspace = new BlocksWorkspace(core, changed, audioFailure, songStored, () => {
      stick?.release();
      performanceActions.releaseSources(() => true);
      releasePunches();
      midiNotes.clear();
      host?.releaseAuditions();
      performanceValues = {};
      muteTick = -1;
      audioStatus = 'Audio resynced after a burst of edits.';
    }, ({ patch, slots, sequencers }, resync) => {
      const carried = new Set(patch.carry?.map(([, next]) => next));
      const controls = new Encoder();
      const hasSolo = sequencers.some((id) => solo.has(id));
      for (const id of sequencers) {
        const slot = slots[id];
        if (slot === undefined || carried.has(slot)) continue;
        const mutedNow = muted.has(id) || (hasSolo && !solo.has(id));
        controls.setParam(slot, patternParam, pattern)
          .setParam(slot, songModeParam, arrangementMode ? 1 : 0)
          .setParam(slot, muteParam, mutedNow ? 1 : 0)
          .setParam(slot, fillParam, fill && !resync ? 1 : 0);
      }
      return controls.take();
    });
    try { library = await loadLibrary(); } catch { status = 'Song library unavailable'; }
    if (disposed) return;
    const entry = library.find((e) => e.id === lastSongId()) ?? library[0];
    if (entry) {
      try { await workspace.open(entry); rememberSong(entry.id); }
      catch (error) { report(error); }
    } else await createSong('Demo');
    refresh();
  }

  function songStored({ entry, originalId, previous }: SongSave<SongDocument>) {
    if (disposed) return;
    if (entry.id !== originalId) {
      library = library.filter((song) => song.id !== originalId);
      if (previous) library = [previous, ...library];
      if (workspace?.state.song?.id === entry.id) rememberSong(entry.id);
    }
    library = library.some((song) => song.id === entry.id)
      ? library.map((song) => song.id === entry.id ? entry : song)
      : [entry, ...library];
  }

  function setTheme(next: 'studio' | 'stage') {
    theme = next;
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem('confu.gb1.theme', next); } catch { /* preference */ }
  }

  function watchSignals() {
    if (!song || !workspace) return;
    type Tap = Parameters<BlocksWorkspace['monitor']>[0][number];
    const blocks = new Map<number, Tap>();
    // Keep the master and the visible analyzers ahead of the signal tap cap.
    if (masterId !== undefined) blocks.set(masterId, { block: masterId, master: true, gainReduction: true });
    for (const effect of visiblePedals) {
      const { id: block, module, bypass } = effect;
      if (module === 'confu.eq' && !bypass) blocks.set(block, { block, spectrum: true });
      if (module === 'confu.compressor' || module === 'confu.ducker') blocks.set(block, { block, gainReduction: true });
    }
    // One tap each reads every post-fader channel and return meter.
    blocks.set(song.routing.mixer, { block: song.routing.mixer, channels: true });
    blocks.set(song.routing.bus, { block: song.routing.bus, channels: true });
    if (channelTap !== undefined && page === 'mix' && !screensaver) {
      blocks.set(channelTap, { ...blocks.get(channelTap), block: channelTap, spectrum: true });
    }
    if (track && ((scope && !screensaver && drawer !== 'left') || instrumentScope)) {
      const block = track.instrument;
      blocks.set(block, { ...blocks.get(block), block, scope: true });
    }
    // The selected instrument's own telemetry drives the live filter sweep.
    if (track) blocks.set(track.instrument, { ...blocks.get(track.instrument), block: track.instrument, sound: true });
    // Group strips feed their column meters.
    for (const group of song.routing.groups ?? []) blocks.set(group.strip.id, { block: group.strip.id });
    if (punchBlock !== undefined) blocks.set(punchBlock, { ...blocks.get(punchBlock), block: punchBlock, gainReduction: true });
    const taps = [...blocks.values()];
    // Every lane reports note-ons and its playhead (lanes loop on their own length).
    for (const lane of song.tracks) taps.push({ block: lane.id, noteOns: true });
    workspace.monitor(taps);
  }

  $effect(() => {
    // The effect follows selection and graph changes. Runtime signals stay with the host.
    watchSignals();
  });

  function startAudio(recovery?: { previous: EngineHost; tick: number; play: boolean; songGeneration: number }): Promise<EngineHost> {
    if (host) return Promise.resolve(host);
    if (opening) return opening;
    starting = true;
    const boot = recovery ? recovery.previous.rebuild() : EngineHost.start((message) => { audioStatus = message; });
    opening = boot.then(async (audio) => {
      if (!workspace || disposed) { await audio.close(); throw new Error('Song session closed'); }
      try {
        let dropped = 0;
        audio.telemetry = (telemetry) => {
          if (transportSongGeneration !== workspace?.audioSongGeneration) return;
          lastPosition = telemetry.position;
          renderPlaying = telemetry.playing;
          countingIn = telemetry.countingIn ?? false;
          // Overload is rare and audible: say so instead of losing notes quietly.
          const lost = telemetry.controlQueue?.droppedEvents ?? 0;
          if (lost > dropped && !status) status = 'Too many notes in one moment: some were skipped';
          dropped = lost;
          if (telemetry.tripped?.length) {
            guard.trip(telemetry.tripped);
            tripDue = true;
          }
          if (tripDue) void settleTrips();
        };
        audio.onError = (error) => { if (host === audio) audioFailure(error); };
        audio.onWarning = (message) => { if (host === audio) audioStatus = message; };
        audio.onStateChange = (state) => {
          if (host === audio) showAudioState(state);
        };
        watchSignals();
        await workspace.attachAudio(audio);
        host = audio;
        transportSongGeneration = workspace.audioSongGeneration;
        audio.setClick(click);
        sendPattern();
        applyMute();
        applyFill();
        if (recovery?.songGeneration === transportSongGeneration) {
          audio.seek(recovery.tick);
          if (recovery.play) audio.play();
        } else if (recovery) {
          playIntent = false;
        }
        showAudioState(audio.audioState);
        if (recovery && audio.audioState === 'running') audioStatus = 'Audio recovered.';
        return audio;
      } catch (error) {
        workspace.detachAudio();
        await audio.close().catch(report);
        throw error;
      }
    }).finally(() => { starting = false; opening = null; });
    return opening;
  }

  function showAudioState(state: AudioContextState) {
    if (state === 'running') {
      audioStatus = '';
      return;
    }
    if (state === 'closed') {
      audioFailure(new Error('Audio closed. Press Play to restart it.'));
      return;
    }
    stick?.release();
    performanceActions.releaseSources(() => true);
    releasePunches();
    midiNotes.clear();
    host?.releaseAuditions();
    audioStatus = 'Audio interrupted. Tap to resume.';
  }

  function audioFailure(error: unknown) {
    take = null;
    const failed = host;
    const now = performance.now();
    const recovery = failed && error instanceof AudioRecoveryError && !disposed && now - lastRecovery >= 5_000
      ? { previous: failed, tick: lastPosition, play: playIntent, songGeneration: transportSongGeneration }
      : undefined;
    midiNotes.clear();
    host = null;
    workspace?.detachAudio();
    stick?.release();
    performanceActions.releaseSources(() => true);
    releasePunches();
    performanceValues = {};
    renderPlaying = false;
    playing = false;
    heads = {};
    hits = new Map();
    songAt = undefined;
    position = positionAt(recovery?.songGeneration === workspace?.audioSongGeneration ? recovery?.tick ?? 0 : 0);
    meters = {};
    clipBase = {};
    displaySignals = [];
    latestWave = undefined;
    if (recovery) {
      lastRecovery = now;
      audioStatus = 'Recovering audio…';
      void startAudio(recovery).catch((failure) => {
        playIntent = false;
        audioStatus = '';
        report(failure);
      });
    } else {
      playIntent = false;
      void failed?.close().catch(report);
      report(error);
    }
  }

  /** Pause keeps the playhead where it is; Stop also returns to the start. */
  async function playPause() {
    if (!workspace || starting || pendingGraph) return;
    const audio = await startAudio();
    endTapeStop();
    playIntent = !playIntent;
    if (playIntent) { sendPattern(); start(audio); }
    else { midiNotes.clear(); audio.stop(); }
  }

  /** Playing: stop and return to the start. Stopped: play from the start. */
  async function restart() {
    if (playIntent) { await stopAll(); return; }
    if (!workspace || starting || pendingGraph) return;
    const audio = await startAudio();
    endTapeStop();
    audio.seek(0);
    playIntent = true;
    sendPattern();
    start(audio);
  }

  /** Armed record starts after a one-bar count-in; otherwise at once. */
  function start(audio: EngineHost) {
    if (recording) audio.countIn(4);
    else audio.play();
  }

  function toggleClick() {
    click = !click;
    host?.setClick(click);
  }

  /** Stop: the sequencer stops and returns to the start while tails ring
   * out, after a tape stop on the master when Settings has one. Stop again
   * while stopped (or during the tape stop): everything goes silent at
   * once, held and latched notes included. */
  async function stopAll() {
    if (!host) return;
    const stopping = tapeStop !== null;
    endTapeStop();
    if (!playIntent || stopping) {
      stick?.release();
      performanceActions.releaseSources(() => true);
      for (const release of latched.splice(0)) release();
      midiNotes.clear();
      host.silence();
      host.seek(0);
      speakerMessage = 'ALL SOUND OFF';
      return;
    }
    playIntent = false;
    midiNotes.clear();
    const beats = tapeStopBeats;
    const block = punchBlock;
    if (beats > 0 && block !== undefined && playing) {
      setPerformanceParam(block, 'tape_time', [0.5, 1, 2, 4].indexOf(beats));
      punch(block, 'tape', true, 'stop');
      // The tape runs down over `beats`, then the transport stops under it.
      tapeStop = { block, timer: setTimeout(endTapeStop, beats * 60000 / (song?.tempo ?? 120) + 60) };
      return;
    }
    host.stop();
    host.seek(0);
  }

  /** Ends a running tape stop: the transport stops at the start, and the
   * tape lets go once the instruments' short tails are past. */
  function endTapeStop() {
    const stop = tapeStop;
    if (!stop) return;
    tapeStop = null;
    clearTimeout(stop.timer);
    host?.stop();
    host?.seek(0);
    setTimeout(() => {
      punch(stop.block, 'tape', false, 'stop');
      delete performanceValues[`${stop.block}:tape_time`];
    }, playIntent ? 0 : 400);
  }

  function setTapeStop(beats: number) {
    tapeStopBeats = beats;
    try { localStorage.setItem('confu.gb1.tapeStop', String(beats)); } catch { /* preference */ }
  }

  // Paint newly mounted scopes from the last frame for this instrument.
  /** The selected instrument's block: a primitive, so effects keyed on it
   * rerun on selection, not on every edit (each makes a new `track`). */
  const instrumentBlock = $derived(track?.instrument);
  $effect(() => {
    const block = instrumentBlock;
    void theme;
    const canvases = [scope, instrumentScope].filter((canvas) => canvas != null);
    if (!canvases.length) return;
    const repaint = (canvas: HTMLCanvasElement) => {
      measureScope(canvas);
      drawScope(canvas, latestWave?.block === block ? latestWave?.values ?? idleWave : idleWave);
    };
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) repaint(entry.target as HTMLCanvasElement);
    });
    for (const canvas of canvases) {
      repaint(canvas);
      observer.observe(canvas);
    }
    return () => observer.disconnect();
  });

  /** The track spectrum's bars (dB per band, 0 to −96) as one path. */
  function spectrumBars(spectrum: ArrayLike<number>): string {
    let d = '';
    for (let band = 0; band < spectrum.length; band++) {
      const top = Math.max(0, -spectrum[band]!);
      if (top < 96) d += `M${band} 96V${top.toFixed(1)}h.9V96Z`;
    }
    return d;
  }
  /** The peak holds: a 1-unit tick per band. */
  function spectrumHolds(peaks: ArrayLike<number>): string {
    let d = '';
    for (let band = 0; band < peaks.length; band++) d += `M${band} ${Math.max(0, Math.min(95, -peaks[band]!)).toFixed(1)}h.9v1h-.9Z`;
    return d;
  }

  function draw(time: number) {
    const sample = transportSongGeneration === workspace?.audioSongGeneration ? host?.readOutputTelemetry() : undefined;
    if (sample?.noteOns.length || (hits.size && [...hits.values()].some((until) => until <= time))) {
      const recent = new Map([...hits].filter(([, until]) => until > time));
      for (const id of sample?.noteOns ?? []) recent.set(id, time + 115);
      hits = recent;
    }
    if (sample) {
      const isPlaying = sample.playing;
      if (showsDucker && isPlaying) duckTick = sample.position;
      const next = positionAt(sample.position);
      if (next.bar !== position.bar || next.beat !== position.beat) position = next;
      const section = isPlaying && arrangementMode && song ? arrangementAt(song.arrangement, sample.position) : undefined;
      if (section?.index !== songAt?.index || Math.abs((section?.progress ?? 0) - (songAt?.progress ?? 0)) > 0.01) songAt = section;
      if (playing !== isPlaying) {
        playing = isPlaying;
        if (playing) clearClips();
        speakerMessage = `${playing ? 'PLAY' : 'STOP'} ${Math.round(song?.tempo ?? 0)}`;
      }
      if (muteTick >= 0 && (!isPlaying || sample.position >= muteTick)) muteTick = -1;
      if (sample.signals.length) {
        displaySignals = sample.signals;
        const next = song ? readMeters(sample.signals, song.routing) : {};
        if (!sameMeters(next, meters)) meters = next;
        const wave = sample.signals.find((signal) => signal.block === track?.instrument)?.scope;
        if (wave && track) {
          latestWave = { block: track.instrument, values: wave };
          if (scope && !screensaver && drawer !== 'left') drawScope(scope, wave, playing && !reduced ? { track, hitUntil: hits.get(track.id) } : undefined, time);
          if (instrumentScope) drawScope(instrumentScope, wave);
        }
      }
      const sound = sample.sounds?.find((tap) => tap.block === track?.instrument)?.values;
      const cutoff = sound && sound.length >= 1 ? Math.round(sound[0]!) : 0;
      if (cutoff !== liveCutoff) liveCutoff = cutoff;
      readLive(sample.sounds?.find((tap) => tap.block === track?.instrument)?.modulated ?? []);
      if (sample.noteOns.some((id) => kickLanes.includes(id))) speakerPulse++;
      const nextHeads = sample.heads ?? [];
      if (nextHeads.length !== Object.keys(heads).length || nextHeads.some((head) => {
        const previous = heads[head.block];
        return head.pattern !== previous?.pattern || head.step !== previous.step || head.lap !== previous.lap;
      })) heads = Object.fromEntries(nextHeads.map((head) => [head.block, head]));
    }
    raf = requestAnimationFrame(draw);
  }

  /** Engine pairs `[param index, value]` → control positions. Only a change
   * of a hundredth or more re-renders. */
  function readLive(pairs: number[]) {
    const params = track && trackVoice && playing ? descriptor(trackVoice.instrument.module).params : [];
    const next: Record<string, number> = {};
    for (let k = 0; k + 1 < pairs.length; k += 2) {
      const definition = params[pairs[k]!];
      if (definition && track) next[`${track.instrument}:${definition.id}`] = Math.round(toNormalized(definition, pairs[k + 1]!) * 100) / 100;
    }
    const keys = Object.keys(next);
    if (keys.length !== Object.keys(liveValues).length || keys.some((id) => liveValues[id] !== next[id])) liveValues = next;
  }

  function updateStep(index: number, value: Step | null, coalesce = false) {
    if (!workspace || !track) return;
    void workspace.apply({ type: 'setStep', track: track.id, pattern, step: index, value }, { coalesce }).catch(report);
    changed();
  }

  function toggleStep(index: number, velocity?: number, accent = false) {
    selectedStep = index;
    if (!track) return;
    if (secondLayer) {
      const current = lane[index] ?? blankStep(track.kind === 'melodic' ? 0 : undefined);
      updateStep(index, { ...current, accent: !current.accent });
      return;
    }
    if (lane[index]) updateStep(index, null);
    else if (velocity !== undefined) {
      updateStep(index, { ...blankStep(track.kind === 'melodic' ? 0 : undefined), velocity, ...(accent ? { accent: true } : {}) });
    } else editStep(index, { reset: true });
  }

  /** A slide across the pads: each empty step it enters turns on, or with
   * `erase` each filled one turns off. The whole slide is one pattern edit,
   * so one undo takes it back. */
  function paintSteps(steps: { index: number; velocity: number; accent: boolean }[], erase: boolean) {
    if (!workspace || !track || secondLayer) return;
    const next = [...lane];
    for (const { index, velocity, accent } of steps) {
      if (erase) next[index] = null;
      else if (!next[index]) next[index] = { ...blankStep(track.kind === 'melodic' ? 0 : undefined), velocity, ...(accent ? { accent: true } : {}) };
    }
    void workspace.apply({ type: 'setPattern', track: track.id, pattern, steps: next }, { coalesce: true }).catch(report);
    changed();
  }

  /** One property of a step, as Rust's `StepEdit` (reset is the track's
   * root note at normal velocity). */
  function editStep(index: number, edit: StepEdit, coalesce = false) {
    if (!workspace || !track) return;
    selectedStep = index;
    try {
      void workspace.apply({ type: 'editStep', track: track.id, pattern, step: index, edit }, { coalesce }).catch(report);
      changed();
    } catch (error) { report(error); }
  }

  function holdStep(index: number) {
    selectedStep = index;
    heldStep = index;
    changePage('seq');
    speakerMessage = `STEP ${index + 1}`;
  }

  function setLength(length: number, everyTrack: boolean) {
    if (!track || !song) return;
    const value = Math.max(1, Math.min(MAX_STEPS, length));
    const lanes = everyTrack ? song.tracks : [track];
    submit({ type: 'batch', commands: lanes.map((lane) => ({ type: 'setLength', track: lane.id, length: value })) });
    if (selectedStep >= value) selectedStep = value - 1;
    speakerMessage = `${everyTrack ? 'ALL' : track.name} ${value} STEPS`;
    refresh();
  }

  function moveScenes(position: number) {
    sceneMix = position;
    void workspace?.morph({ a: 0, b: 1, position }).catch(report);
  }

  function selectTrack(id: number) {
    const index = song?.tracks.findIndex((lane) => lane.id === id) ?? -1;
    const lane = song?.tracks[index];
    if (!lane) return;
    if (lane.kind === 'melodic') {
      lastMelodic = id;
      const [low, high] = midiNoteRange(lane);
      octave = Math.max(Math.floor((low - octaveBase(lane)) / 12), Math.min(Math.ceil((high - 23 - octaveBase(lane)) / 12), octave));
    }
    if (selectedTrack !== id) {
      stick?.release();
      midiNotes.clear();
      selectedTrack = id;
      document.querySelector<HTMLElement>('.cx-side[data-panel="instrument"]')?.scrollTo(0, 0);
      selectedStep = Math.min(selectedStep, lane.length - 1);
      changePage(area === 'mixer' ? 'mix' : 'main');
      releasePunches();
      speakerMessage = `${String(index + 1).padStart(2, '0')} ${lane.name}`;
      if (area === 'roll' && lane.kind !== 'melodic') showArea('seq');
    }
  }

  function shiftTrack(direction: number) {
    const index = song?.tracks.findIndex((lane) => lane.id === track?.id) ?? -1;
    const lane = song?.tracks[index + direction];
    if (lane) selectTrack(lane.id);
  }

  function toggleMute(lane: Track, immediate = false) {
    const next = new Set(muted);
    if (next.has(lane.id)) next.delete(lane.id);
    else { next.add(lane.id); solo = new Set(); }
    muted = next;
    speakerMessage = `${lane.name} ${next.has(lane.id) ? 'MUTE' : 'ON'}`;
    applyMute(immediate);
  }

  function applyMute(immediate = true) {
    const at = !immediate && renderPlaying ? nextBar(lastPosition) : -1;
    muteTick = at;
    for (const lane of song?.tracks ?? []) {
      const slot = host?.slot(lane.id);
      if (slot === undefined) continue;
      const value = silenced.has(lane.id) ? 1 : 0;
      if (at >= 0) host?.setParamAt(slot, muteParam, value, at);
      else host?.setParam(slot, muteParam, value);
    }
  }

  function applyFill() {
    for (const lane of song?.tracks ?? []) {
      const slot = host?.slot(lane.id);
      if (slot !== undefined) host?.setParam(slot, fillParam, fill ? 1 : 0);
    }
  }

  /** The bar the pads show: COPY and PASTE act on it, on every track. */
  const currentBar = $derived(Math.floor(seqOffset / BAR_STEPS));

  function copyPattern() {
    if (!song) return;
    if (picked.length) {
      const order = [...picked].sort((a, b) => a - b);
      clipboard = { kind: 'steps', steps: order.map((i) => [i - order[0]!, structuredClone(lane[i] ?? null)]) };
      speakerMessage = `${order.length} STEP${order.length > 1 ? 'S' : ''} COPIED`;
      heldStep = null;
      return;
    }
    const from = currentBar * BAR_STEPS;
    clipboard = { kind: 'bar', tracks: new Map(song.tracks.map((lane) => {
      const steps = lane.patterns[pattern] ?? [];
      return [lane.id, Array.from({ length: BAR_STEPS }, (_, i) => structuredClone(steps[from + i] ?? null))];
    })) };
    speakerMessage = `BAR ${currentBar + 1} COPIED`;
  }

  /** Copied steps land from the first picked pad, else where they were in
   *  the shown bar; CLEAR with a pick empties only the picked steps. One
   *  `setPattern`, so one undo. */
  function editSteps(edit: 'paste' | 'clear') {
    if (!track) return;
    const next = [...lane];
    if (edit === 'clear') for (const i of picked) next[i] = null;
    else if (clipboard?.kind === 'steps') {
      const anchor = picked.length ? Math.min(...picked) : currentBar * BAR_STEPS;
      for (const [offset, step] of clipboard.steps) if (anchor + offset < track.length) next[anchor + offset] = structuredClone(step);
    }
    submit({ type: 'setPattern', track: track.id, pattern, steps: next });
    if (edit === 'clear') heldStep = null;
  }

  /** NOTE, VELO, MICRO or COND on every picked step that plays: one batch,
   *  coalesced so a drag is one undo step. A note moves each picked step by
   *  the held step's interval, so a picked phrase keeps its shape. */
  function lockSteps(edit: LockEdit) {
    if (!workspace || !track) return;
    const targets = (picked.length ? picked : heldStep === null ? [] : [heldStep]).filter((i) => lane[i]);
    if (!targets.length) return;
    const shift = 'note' in edit && heldStep !== null ? edit.note - (lane[heldStep]?.note ?? 0) : 0;
    const [low, high] = track.kind === 'melodic' ? midiNoteRange(track) : [0, 0];
    const commands: DocumentCommand[] = targets.map((step) => ({ type: 'editStep', track: track!.id, pattern, step,
      edit: 'note' in edit ? { note: Math.max(low, Math.min(high, (lane[step]!.note ?? 0) + shift)) } : edit }));
    void workspace.apply({ type: 'batch', commands }, { coalesce: true }).catch(report);
    changed();
    speakerMessage = 'note' in edit ? `NOTE ${noteName(track, edit.note)}`
      : 'pitch' in edit ? `PITCH ${edit.pitch > 0 ? '+' : ''}${edit.pitch} ST`
      : 'velocity' in edit ? `VELO ${Math.round(edit.velocity * 100)}%`
      : 'micro' in edit ? `MICRO ${edit.micro > 0 ? '+' : ''}${Math.round(edit.micro * 100)}%`
      : `PLAYS ${(CONDITIONS.find((c) => c.code === edit.condition)?.label ?? 'always').toUpperCase()}`;
    if (targets.length > 1) speakerMessage += ` ON ${targets.length} STEPS`;
  }

  /** One undoable edit. PASTE is Rust's `setBar` on every track, so steps outside the
   *  bar are untouched; CLEAR still empties the whole pattern. */
  function editPattern(edit: 'paste' | 'clear') {
    if (!song || (edit === 'paste' && !clipboard)) return;
    // A copied bar pastes whole even with pads picked; picked steps take copied steps.
    if (edit === 'clear' ? picked.length > 0 : clipboard?.kind === 'steps') { editSteps(edit); return; }
    const commands: DocumentCommand[] = [];
    for (const lane of song.tracks) {
      if (edit === 'clear') {
        commands.push({ type: 'setPattern', track: lane.id, pattern, steps: Array<Step | null>(MAX_STEPS).fill(null) });
        continue;
      }
      const steps = clipboard?.kind === 'bar' ? clipboard.tracks.get(lane.id) : undefined;
      if (steps) commands.push({ type: 'setBar', track: lane.id, pattern, bar: currentBar, steps });
    }
    if (commands.length) submit({ type: 'batch', commands });
  }
  let lastPosition = 0;
  let renderPlaying = false;
  function sendPattern() {
    for (const lane of song?.tracks ?? []) {
      const slot = host?.slot(lane.id);
      if (slot !== undefined) {
        host?.setParam(slot, patternParam, pattern);
        host?.setParam(slot, songModeParam, arrangementMode ? 1 : 0);
      }
    }
  }

  function setArrangementMode(next: boolean) {
    arrangementMode = next;
    sendPattern();
  }

  function choosePattern(next: number) {
    const count = song?.tracks[0]?.patterns.length ?? 16;
    pattern = (next + count) % count;
    sendPattern();
  }

  const bars = (n: number) => `${n} BAR${n === 1 ? '' : 'S'}`;

  /** KEEP: records the next `keepBars` bars from a bar line, then downloads
   * them as a WAV. Pressed again, it stops early and keeps what it has. */
  async function toggleTake() {
    if (take) {
      take.stop();
      return;
    }
    if (!workspace || starting || pendingGraph) return;
    const audio = await startAudio().catch(report);
    if (!audio || take) return;
    const length = keepBars;
    const running = audio.take(length, (n) => { takeDone = n; });
    take = running;
    takeDone = 0;
    speakerMessage = playing ? `KEEPING ${bars(length)} FROM THE NEXT BAR.` : `KEEP IS WAITING. PRESS PLAY.`;
    running.done.then((result) => {
      if (!result) {
        speakerMessage = 'NOTHING TO KEEP YET.';
        return;
      }
      const url = URL.createObjectURL(result.wav);
      const download = document.createElement('a');
      download.href = url;
      download.download = 'CONFUstudio-keep.wav';
      download.click();
      setTimeout(() => URL.revokeObjectURL(url), 60_000);
      speakerMessage = result.dropped > 0.01
        ? `KEPT, BUT ${result.dropped.toFixed(1)} S WENT MISSING: THE PAGE WAS BUSY.`
        : 'KEPT. IT IS IN YOUR DOWNLOADS.';
    }).catch(report).finally(() => { if (take === running) take = null; });
  }

  /** Hold KEEP and drag: up and down step one bar, sideways scales by a quarter. */
  const KEEP_PX = 14;
  const KEEP_SLOP = 6;
  let keepDrag: { pointer: number; x: number; y: number; scale: number; moved: boolean } | null = null;
  let keepDragged = false;
  function keepDown(event: PointerEvent) {
    if (event.button !== 0 || take) return;
    const key = event.currentTarget as HTMLElement;
    try { key.setPointerCapture(event.pointerId); } catch { /* pointer gone */ }
    // The device may be drawn scaled: work in its own pixels.
    const scale = key.getBoundingClientRect().width / (key.offsetWidth || 1) || 1;
    keepDrag = { pointer: event.pointerId, x: event.clientX, y: event.clientY, scale, moved: false };
    keepDragged = false;
  }
  function keepMove(event: PointerEvent) {
    const drag = keepDrag;
    if (!drag || drag.pointer !== event.pointerId) return;
    const { scale } = drag;
    const dx = (event.clientX - drag.x) / scale;
    const dy = (drag.y - event.clientY) / scale;
    if (!drag.moved && Math.hypot(dx, dy) < KEEP_SLOP) return;
    drag.moved = true;
    keepDragged = true;
    let next = keepBars;
    const along = Math.abs(dx) > Math.abs(dy);
    const steps = Math.trunc((along ? dx : dy) / KEEP_PX);
    if (!steps) return;
    if (along) {
      for (let i = 0; i < Math.abs(steps); i++) next = steps > 0 ? Math.max(next + 1, Math.round(next * 1.25)) : Math.min(next - 1, Math.round(next / 1.25));
    } else next += steps;
    keepBars = Math.max(1, Math.min(maxTakeBars(song?.tempo ?? 120), next));
    drag.x += along ? steps * KEEP_PX * scale : 0;
    drag.y -= along ? 0 : steps * KEEP_PX * scale;
    showKeepLength();
  }
  function keepUp(event: PointerEvent) {
    if (keepDrag?.pointer === event.pointerId) keepDrag = null;
  }
  function keepKey(event: KeyboardEvent) {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    event.stopPropagation();
    keepBars = Math.max(1, Math.min(maxTakeBars(song?.tempo ?? 120), keepBars + (event.key === 'ArrowUp' ? 1 : -1)));
    showKeepLength();
  }
  function showKeepLength() {
    const seconds = keepBars * 240 / (song?.tempo ?? 120);
    const time = seconds < 60 ? `${seconds.toFixed(1)} s` : seconds < 3600 ? `${Math.floor(seconds / 60)}:${String(Math.round(seconds % 60)).padStart(2, '0')}` : `${(seconds / 3600).toFixed(2)} h`;
    clearTimeout(readoutTimer);
    readout = { id: 'keep', caption: 'Keep', value: `${bars(keepBars)} · ${time}` };
    readoutTimer = setTimeout(() => { readout = null; }, 1200);
  }

  function tapTempo() {
    if (!tempoControl) return;
    const now = performance.now();
    const previous = tapTimes.at(-1);
    if (previous !== undefined && (now - previous > 1500 || now - previous < 180)) tapTimes = [];
    tapTimes = [...tapTimes.slice(-3), now];
    if (tapTimes.length === 1) {
      activity(tempoControl, false);
      return;
    }
    const bpm = 60_000 * (tapTimes.length - 1) / (now - tapTimes[0]!);
    applyControl(tempoControl, Math.max(0, Math.min(1, (bpm - 40) / 200)));
    speakerMessage = `TEMPO ${Math.round(Math.max(40, Math.min(240, bpm)))}. GOT IT.`;
  }

  function changePage(next: Page) {
    if (next !== 'seq') heldStep = null;
    bankId = `${next}:0`;
    linkedControl = null;
    heldControl = null;
    readout = null;
  }

  function inspectSound(control: ControlModel, group: 'sound' | 'filter' | 'amp') {
    const target = banks.find((entry) => entry.page === group && entry.controls.some((item) => item.id === control.id))
      ?? banks.find((entry) => entry.controls.some((item) => item.id === control.id));
    if (target && target.id !== bankId) {
      changePage(target.page);
      bankId = target.id;
    }
  }

  /** The control a pointer is dragging, and the edit its release commits. */
  let gesture: { id: string; command?: DocumentCommand; lock: { track: number; pattern: number; step: number } | undefined } | null = null;

  function commitControlGesture() {
    const pending = gesture?.command;
    gesture = null;
    if (pending && workspace) {
      try { void workspace.apply(pending, { coalesce: true }).catch(report); changed(); } catch (error) { report(error); }
    }
  }

  function holdControl(control: ControlModel, held: boolean) {
    if (held) {
      const lock = heldStep !== null && track && control.param?.block === track.instrument
        ? { track: track.id, pattern, step: heldStep } : undefined;
      gesture = { id: control.id, lock };
    } else if (gesture?.id === control.id) commitControlGesture();
    if (!liveEdits.some((item) => item.id === control.id)) return;
    linkedControl = control.id;
    heldControl = held ? control.id : null;
    activity(control, held);
  }

  function activity(control: ControlModel, held: boolean) {
    clearTimeout(readoutTimer);
    readout = { id: control.id, caption: control.label, value: control.segment };
    if (!held) readoutTimer = setTimeout(() => { readout = null; }, 1600);
  }

  function applyControl(control: ControlModel, value: number | null) {
    if (control.id === 'master-filter' && punchBlock !== undefined) {
      setPerformanceParam(punchBlock, 'filter', value === null ? 0 : value * 2 - 1);
      activity({ ...control, segment: (value === null ? 0 : value * 2 - 1).toFixed(2) }, heldControl === control.id);
      return;
    }
    let command = control.command?.(value);
    if (!command || !workspace) return;
    if (status) status = '';
    // Holding a step turns sound edits into that step's locks (parameter
    // locks): the change plays only on that step; double-tap removes it.
    const active = gesture?.id === control.id ? gesture : null;
    const lock = active ? active.lock : heldStep !== null && track && control.param?.block === track.instrument
      ? { track: track.id, pattern, step: heldStep } : undefined;
    if (lock && command.type === 'setParam') {
      // A sequence accent belongs to the step flag. The compiler reserves
      // the module's Accent Note parameter for that flag.
      const edit = command.param === 'accented'
        ? { accent: (command.value ?? 0) >= 0.5 }
        : { lock: command.param, value: command.value };
      command = { type: 'editStep', ...lock, edit };
      if (active) {
        active.command = command;
        return;
      }
    }
    // While a drag holds a param, play it live: an engine record a frame,
    // the document untouched until the release commits the last value.
    const param = control.param;
    if (active && param && value !== null && command.type === 'setParam') {
      active.command = command;
      const sound = param.value(value);
      const slot = host?.slot(param.block);
      if (host && slot !== undefined) host.previewParam(slot, param.index, sound);
      if (liveEdits.some((item) => item.id === control.id)) {
        const text = param.display(value);
        linkedControl = control.id;
        activity({ ...control, normal: value, text, segment: text }, true);
      }
      return;
    }
    try {
      void workspace.apply(command, { coalesce: true }).catch(report);
      if (liveEdits.some((item) => item.id === control.id)) {
        linkedControl = control.id;
        activity(control, heldControl === control.id);
      }
      changed();
    } catch (error) { report(error); }
  }

  async function audition(lane: Track, note = 0) {
    if (lane.kind === 'melodic') {
      const [low, high] = midiNoteRange(lane);
      if (note < low || note > high) return;
    }
    const audio = await startAudio();
    const pitch = lane.kind === 'melodic' ? lane.root + note / 12 : lane.note / 12;
    audio.audition(lane.instrument, pitch, 0.8, lane.kind === 'melodic' ? 160 : undefined);
  }

  /** A roll key: sounds while pressed (or HELD), as a chord with CHORDS.
   * Stopped, it also writes the selected step. */
  function playPiano(note: number, time: number): (() => void) | undefined {
    if (track?.kind !== 'melodic') return;
    const [low, high] = midiNoteRange(track);
    if (note < low || note > high) return;
    if (!recording && !playing && selectedStep < track.length) {
      if (chords) {
        const notes = chordOf(note).filter((n) => n >= low && n <= high);
        editStep(selectedStep, { played: { note, chord: notes.slice(1).map((n) => n - note), velocity: 0.8 } }, false);
      } else {
        const current = track.patterns[pattern]?.[selectedStep];
        submit({ type: 'setStep', track: track.id, pattern, step: selectedStep, value: { ...(current ?? blankStep()), note } });
      }
    }
    return playPads([note], 0.8, time, false);
  }

  function recordPlayed(lane: Track, edit: StepEdit, time: number, advance: boolean) {
    if (!recording) return;
    const write = (target: { pattern: number; step: number }) => target.step < lane.length && submit({
      type: 'editStep', track: lane.id, ...target, edit,
    });
    if (!playIntent) {
      const step = selectedStep;
      if (write({ pattern, step }) && advance) selectedStep = (step + 1) % lane.length;
      return;
    }
    const audio = host;
    const generation = workspace?.audioSongGeneration;
    if (!audio || generation !== transportSongGeneration) return;
    // Recording rounds to the nearest step, so a note late in a step may
    // wait for the next one to render; a note leaning into the count-in's
    // downbeat waits for playback (the engine snaps it). Ask again.
    let retries = countingIn ? 12 : 4;
    const resolve = (): Promise<void> => audio.recordTarget(lane.id, time).then((target) => {
      if (host !== audio || workspace?.audioSongGeneration !== generation) return;
      if (target) write(target);
      else if (retries-- > 0) setTimeout(() => void resolve().catch(report), 100);
    });
    void resolve().catch(report);
  }

  /** NOTE REPEAT grid of the pads, in ticks (0 off), on the selected track's
   * instrument, and its arpeggio pattern (0 repeats every held note). */
  const masterKeys = $derived(playing && !recording);
  const padRepeat = $derived(masterKeys || trackPerform === 'off' ? 0 : PERFORM_RATES[trackPerform === 'arp' ? arpRate : repeatRate]!.ticks);
  const padPattern = $derived(trackPerform === 'arp' ? ARP_PATTERNS[arpStyle]!.code : 0);
  // A change of mode lets go of the master and starts the track keys off.
  $effect(() => {
    void masterKeys;
    untrack(() => {
      trackPerform = 'off';
      if (!masterHeld.repeat && !masterHeld.arp) return;
      performanceActions.releaseSources(() => true);
      perform('repeat', false);
      perform('arp', false);
    });
  });
  /** HOLD: releases of pad and roll notes wait here until HOLD turns off. */
  const latched: (() => void)[] = [];
  $effect(() => { if (!hold) for (const release of latched.splice(0)) release(); });
  // Another track ends HOLD (the scale and chromatic pads stay).
  $effect(() => { void track?.id; untrack(() => { hold = false; }); });
  // On the block number, not the track: an edit (a recorded note) makes a
  // new track object, and turning repeat off and on drops the held notes.
  const repeatBlock = $derived(track?.instrument);
  $effect(() => {
    const block = repeatBlock;
    const ticks = padRepeat;
    const pattern = padPattern;
    if (block === undefined || ticks <= 0) return;
    void startAudio().then((audio) => audio.setRepeat(block, ticks, pattern)).catch(report);
    return () => host?.setRepeat(block, 0);
  });
  /** CHORDS: a triad of the roll's scale on `semis` (the major scale of C
   * when the scale has no seven notes), or a power chord off the scale. */
  function chordOf(semis: number): number[] {
    const picked = SCALES[rollScale.name];
    const seven = picked?.length === 7;
    const scale = seven ? picked : SCALES['Major']!;
    const pc = ((semis - (seven ? rollScale.key : 0)) % 12 + 12) % 12;
    const degree = scale.indexOf(pc);
    if (degree < 0) return [semis, semis + 7];
    const up = (steps: number) => scale[(degree + steps) % 7]! - pc + (degree + steps >= 7 ? 12 : 0);
    return [semis, semis + up(2), semis + up(4)];
  }

  /** Pad notes sound while held (or latched). With NOTE REPEAT the engine retriggers them on its
   *  grid, and recording writes the notes it played (`recordRepeats`). */
  function playPads(pressed: number[], velocity: number, time: number, advance = true): (() => void) | undefined {
    const lane = track;
    if (lane?.kind !== 'melodic') return;
    const semitones = chords && pressed.length === 1 ? chordOf(pressed[0]!) : pressed;
    const midiRoot = 60 + lane.root * 12;
    const notes = semitones.filter((note) => note >= -midiRoot && note <= 127 - midiRoot);
    const root = notes[0];
    if (root === undefined || root !== semitones[0]) return;
    const edit: StepEdit = { played: { note: root, chord: notes.slice(1).map((note) => note - root), velocity } };
    recordPlayed(lane, edit, time, advance);
    const repeats = recordRepeats(lane, time);
    let releases: (() => void)[] | null = [];
    let done = false;
    void startAudio().then((audio) => {
      const held = notes.map((note) => audio.holdNote(lane.instrument, lane.root + note / 12, velocity));
      if (done) for (const release of held) release?.();
      else releases = held.filter((release) => release !== undefined);
    }).catch(report);
    // The repeats it played run until the notes stop: the finger's lift, or HOLD's end.
    const end = () => {
      if (done) return;
      done = true;
      for (const release of releases ?? []) release();
      releases = null;
      repeats?.();
    };
    return () => {
      if (hold) latched.push(end);
      else end();
    };
  }

  /** With NOTE REPEAT on, the engine plays held notes again on its grid: all of them, or one at
   *  a time as an arpeggio. While recording, the notes it played are collected as they render (the
   *  sequencer remembers only a few seconds of steps) and written when the press ends, as one undo
   *  step: arp lines single notes, repeat lines the chord that sounded, more hits on a step a
   *  ratchet. The press itself is written by `recordPlayed`. */
  function recordRepeats(lane: Track, pressed: number): (() => void) | undefined {
    const audio = host;
    const generation = transportSongGeneration;
    if (lane.kind !== 'melodic' || padRepeat <= 0 || !recording || !playIntent || !audio || workspace?.audioSongGeneration !== generation) return;
    let since = audio.frameAt(pressed);
    if (since === undefined) return;
    const hits: RepeatHit[] = [];
    const press = audio.recordTarget(lane.id, pressed);
    let polling = Promise.resolve();
    const poll = () => {
      // One answer holds at most 64 hits, whole chords only: a nearly full one asks again.
      const drain = async () => {
        for (;;) {
          const found = await audio.repeatHits(lane.instrument, lane.id, since!) ?? [];
          for (const hit of found) { hits.push(hit); since = hit.frame; }
          if (found.length <= 48) return;
        }
      };
      polling = polling.then(drain).catch(report);
      return polling;
    };
    const timer = setInterval(poll, 250);
    return () => {
      clearInterval(timer);
      // The last lines' steps are decided once a little more has rendered.
      let rounds = 4;
      const finish = () => void poll().then(() => {
        if (--rounds > 0) { setTimeout(finish, 150); return; }
        return press.then((target) => {
          if (host !== audio || workspace?.audioSongGeneration !== generation) return;
          const commands = repeatCommands(lane, hits, target);
          if (commands.length) submit({ type: 'batch', commands });
        });
      });
      setTimeout(finish, 150);
    };
  }

  function repeatCommands(lane: Extract<Track, { kind: 'melodic' }>, hits: RepeatHit[], press: { pattern: number; step: number } | undefined): DocumentCommand[] {
    const steps = new Map<string, { pattern: number; step: number; lap: number; first: number; lines: Set<number>; notes: number[]; velocity: number }>();
    const midiRoot = 60 + lane.root * 12;
    // A held note can outlast the pattern: a later lap overwrites a step, as overdubbing does.
    let lap = 0;
    let previous = press ?? { pattern: -1, step: -1 };
    for (const hit of hits) {
      if (hit.pattern !== previous.pattern ? previous.pattern >= 0 : hit.step < previous.step) lap++;
      previous = hit;
      const note = Math.round((hit.pitch - lane.root) * 12);
      if (note < -midiRoot || note > 127 - midiRoot || hit.step >= lane.length) continue;
      const key = `${hit.pattern}:${hit.step}`;
      let entry = steps.get(key);
      if (!entry || entry.lap !== lap) steps.set(key, entry = { pattern: hit.pattern, step: hit.step, lap, first: hit.frame, lines: new Set(), notes: [], velocity: hit.velocity });
      entry.lines.add(hit.frame);
      if (hit.frame === entry.first && !entry.notes.includes(note)) entry.notes.push(note);
    }
    const commands: DocumentCommand[] = [];
    for (const { pattern, step, lap, lines, notes, velocity } of steps.values()) {
      const onPress = lap === 0 && press?.pattern === pattern && press.step === step;
      const count = lines.size + (onPress ? 1 : 0);
      if (!onPress) {
        const [root, ...rest] = notes.sort((a, b) => a - b);
        commands.push({ type: 'editStep', track: lane.id, pattern, step, edit: { played: { note: root!, chord: rest.map((note) => note - root!), velocity } } });
      }
      if (count > 1) commands.push({ type: 'editStep', track: lane.id, pattern, step, edit: { ratchet: Math.min(count, 4) } });
    }
    return commands;
  }

  function playMidi(midi: number, velocity: number, time: number) {
    const audio = host;
    const lane = track;
    if (!audio || !lane || audio.audioState !== 'running' || graphBusy) return;
    wakeScreen();
    if (lane.kind === 'drum') {
      audio.audition(lane.instrument, lane.note / 12, velocity);
      recordPlayed(lane, { velocity }, time, true);
      return;
    }
    const note = midi - Math.round(60 + lane.root * 12);
    const release = audio.holdNote(lane.instrument, (midi - 60) / 12, velocity);
    const storedMidi = 60 + lane.root * 12 + note;
    if (!release || storedMidi < 0 || storedMidi > 127) return release;
    recordPlayed(lane, { played: { note, chord: [], velocity } }, time, true);
    const repeats = recordRepeats(lane, time);
    return repeats ? () => { release(); repeats(); } : release;
  }

  function placeNote(destination: number, note: number, origin = destination) {
    if (!workspace || track?.kind !== 'melodic' || !Number.isInteger(note) || !Number.isInteger(destination) || destination < 0 || destination >= track.length) return false;
    const command: DocumentCommand = lane[origin] || origin !== destination
      ? { type: 'moveNote', track: track.id, pattern, from: origin, to: destination, note }
      : { type: 'setStep', track: track.id, pattern, step: destination, value: blankStep(note) };
    if (!submit(command)) return false;
    selectedStep = destination;
    refresh();
    return true;
  }

  function setNoteVelocity(index: number, velocity: number) {
    const current = lane[index];
    if (current && Number.isFinite(velocity)) updateStep(index, { ...current, velocity: Math.max(.01, Math.min(1, velocity)) }, true);
  }

  /** A note's own gate (`null`: back to the track's), one Rust step edit. */
  function setNoteLength(index: number, length: number | null) {
    if (!track || !lane[index]) return;
    submit({ type: 'editStep', track: track.id, pattern, step: index, edit: { length } });
    speakerMessage = length === null ? 'TRACK LENGTH' : `LEN ${+length.toFixed(2)}`;
  }

  function submit(command: DocumentCommand) {
    status = '';
    if (!workspace) return false;
    try { void workspace.apply(command).catch(report); return true; }
    catch (error) { report(error); return false; }
  }

  async function editGraph(command: DocumentCommand) {
    if (!workspace || graphBusy) return false;
    const validation = workspace.preview(command);
    if (!validation.valid) { status = validation.reason; return false; }
    pendingGraph = true;
    status = '';
    stick?.release();
    releasePunches();
    try {
      await workspace.apply(command);
      clipboard = null;
      refresh();
      return true;
    } catch (error) {
      report(error);
      return false;
    } finally { pendingGraph = false; }
  }

  async function history(redo = false) {
    if (!workspace || pendingGraph) return;
    status = '';
    try {
      await (redo ? workspace.redo() : workspace.undo());
      refresh();
      deleteNotice = false;
    } catch (error) { report(error); }
  }

  async function openInstrument(trigger?: HTMLElement) {
    releasePunches();
    if (sidesInline) panels.left = true;
    else {
      if (!drawer) drawerTrigger = trigger ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null);
      drawer = 'left';
    }
    await tick();
    const panel = document.querySelector<HTMLElement>('.cx-side[data-panel="instrument"]');
    panel?.scrollTo(0, 0);
    panel?.focus({ preventScroll: true });
  }

  /** Closes a drawer, or on wide windows the given side panel, and hands
   * focus back to the key that opens it. */
  function closeSide(side?: 'left' | 'right') {
    if (sidesInline && side) {
      if (side === 'left') {
        commitControlGesture();
        heldControl = null;
        heldStep = null;
        picker = null;
        confirming = null;
      }
      panels[side] = false;
      void tick().then(() => document.querySelector<HTMLElement>(side === 'left' ? '.cx-transport-key.is-browse' : '.cx-fx-key')?.focus({ preventScroll: true }));
      return;
    }
    const trigger = drawer ? drawerTrigger : null;
    if (drawer === 'left') {
      commitControlGesture();
      heldControl = null;
      heldStep = null;
    }
    drawer = null;
    drawerTrigger = null;
    picker = null;
    confirming = null;
    if (trigger) void tick().then(() => trigger.focus({ preventScroll: true }));
  }

  function showArea(next: Area) {
    if (next === 'roll' && track?.kind !== 'melodic') {
      const melodic = song?.tracks.filter((lane) => lane.kind === 'melodic');
      const target = melodic?.find((lane) => lane.id === lastMelodic) ?? melodic?.[0];
      if (!target) return;
      selectTrack(target.id);
    }
    if (area === next && page === (next === 'mixer' ? 'mix' : 'main')) return;
    area = next;
    // The mixer hands the six screen knobs to the current channel.
    if (area === 'mixer') changePage('mix');
    else changePage('main');
  }

  async function splitKit(instrument: number) {
    if (!song) return;
    const commands = splitCommands(song, instrument, mixerChannels);
    if (!commands) { status = 'Not enough free mixer channels to split the kit'; return; }
    if (song.routing.voices.some((voice) => voice.instrument.id === instrument && voice.effects.length)
      && !window.confirm('The first drum keeps the shared inserts. The other drums get their own channels with empty insert chains. Split this kit?')) return;
    if (await editGraph({ type: 'batch', commands })) speakerMessage = 'KIT SPLIT. EVERY DRUM HAS ITS OWN STRIP.';
  }

  function showEffects(target: ChainTarget, trigger: HTMLButtonElement) {
    chainTarget = target;
    releasePunches();
    if (sidesInline) panels.right = true;
    else {
      drawerTrigger = trigger;
      drawer = 'right';
    }
    void tick().then(() => document.querySelector<HTMLElement>('.cx-side[data-panel="effects"]')?.focus({ preventScroll: true }));
  }

  /** A return's key: its chain becomes current (the FX key opens its
   * pedal) and the mixer shows its fader. */
  async function showReturn(send: number) {
    returnSend = send;
    pickChain('return');
    showArea('mixer');
    await tick();
    document.querySelector<HTMLElement>(`[data-return="${letterOf(send)}"] .cf-fader-body`)?.focus({ preventScroll: true });
  }

  function moveTrack(id: number, index: number) {
    if (!song) return;
    const lane = song.tracks.find((candidate) => candidate.id === id);
    const before = lane ? groupOf(song, lane)?.strip.id ?? null : null;
    const after = groupAfterMove(song, id, index);
    const move: DocumentCommand = { type: 'moveTrack', track: id, index };
    void editGraph(after === before ? move
      : { type: 'batch', commands: [move, { type: 'setTrackGroup', track: id, group: after }] });
  }

  /** Groups folded to their own key: a view setting per song, kept in this
   * browser, never in the song. */
  let folded = $state(new Set<number>());
  const foldKey = $derived(`confu.folded.${wsState?.song?.id ?? ''}`);
  $effect(() => {
    try { folded = new Set(JSON.parse(localStorage.getItem(foldKey) ?? '[]') as number[]); } catch { folded = new Set(); }
  });
  function fold(group: number) {
    const next = new Set(folded);
    if (next.has(group)) next.delete(group); else next.add(group);
    folded = next;
    try { localStorage.setItem(foldKey, JSON.stringify([...next])); } catch { /* private window: this session only */ }
  }

  async function groupTracks(tracks: number[]) {
    if (!song || !tracks.length) return;
    if ((song.routing.groups?.length ?? 0) >= GROUP_LIMITS.groups) { status = `A song has at most ${GROUP_LIMITS.groups} groups`; return; }
    const name = groupName(song);
    const [strip] = freshIds(song, 1);
    if (await editGraph({ type: 'groupTracks', tracks, strip: strip!, name })) speakerMessage = `${name.toUpperCase()} GROUPED`;
  }

  async function ungroup(group: number) {
    if (!song) return false;
    const name = song.routing.groups?.find((candidate) => candidate.strip.id === group)?.name ?? 'Group';
    if (!(await editGraph({ type: 'ungroup', group }))) return false;
    if (chainTarget === 'group') chainTarget = 'voice';
    speakerMessage = `${name.toUpperCase()} UNGROUPED`;
    return true;
  }

  let foldTimer: ReturnType<typeof setTimeout> | undefined;
  function groupKey(group: Group, gesture: 'tap' | 'double', _trigger: HTMLButtonElement, immediate: boolean, toggle = true) {
    if (!song) return;
    const lanes = members(song, group);
    if (gesture === 'double') {
      clearTimeout(foldTimer);
      if (lanes.length) muteLanes(lanes, immediate);
      else void ungroup(group.strip.id).then((done) => { if (done) showUndo('Group deleted'); });
      return;
    }
    if (!lanes.length) { status = `${group.name} is empty: drag a track onto it, or double tap it to delete it`; return; }
    // A tap selects the group; a tap on the selected group folds or opens
    // it, once the double-tap window (mute) has passed.
    const current = chainTarget === 'group' && lanes.some((lane) => lane.id === track?.id);
    if (current && toggle) {
      clearTimeout(foldTimer);
      foldTimer = setTimeout(() => {
        fold(group.strip.id);
        speakerMessage = `${group.name.toUpperCase()} ${folded.has(group.strip.id) ? 'FOLDED' : 'OPEN'}`;
      }, 330);
      return;
    }
    if (!lanes.some((lane) => lane.id === track?.id)) selectTrack(lanes[0]!.id);
    pickChain('group');
    speakerMessage = `${group.name.toUpperCase()} GROUP`;
  }

  /** A tap on a group or master key makes its chain current without opening
   * the effects; the FX key then opens it, or an open rack follows it. */
  function pickChain(target: ChainTarget) {
    if (chainTarget === target && target !== 'return') return;
    chainTarget = target;
    releasePunches();
  }

  function muteLanes(lanes: Track[], immediate: boolean) {
    const allMuted = lanes.every((lane) => muted.has(lane.id));
    const next = new Set(muted);
    for (const lane of lanes) if (allMuted) next.delete(lane.id); else next.add(lane.id);
    muted = next;
    if (!allMuted) solo = new Set();
    speakerMessage = `${lanes.length > 1 ? 'KIT' : lanes[0]!.name} ${allMuted ? 'ON' : 'MUTE'}`;
    applyMute(immediate);
  }

  function soloLanes(lanes: Track[], immediate: boolean) {
    const allSolo = lanes.every((lane) => solo.has(lane.id));
    const next = new Set(solo);
    for (const lane of lanes) if (allSolo) next.delete(lane.id); else next.add(lane.id);
    solo = next;
    if (!allSolo) muted = new Set();
    applyMute(immediate);
  }

  const bendParam = descriptor('confu.synth').params.findIndex((p) => p.id === 'bend');
  const vibratoParam = descriptor('confu.synth').params.findIndex((p) => p.id === 'vibrato');
  /** Joystick: synths bend (vertical) and vibrato (horizontal); drums play
   * the master filter and crush. Runtime only, released to rest. */
  function express(x: number, y: number) {
    const lane = track;
    if (!lane || (!host && !opening && x === 0 && y === 0)) return;
    if (lane.kind === 'drum') {
      if (punchBlock === undefined) return;
      setPerformanceParam(punchBlock, 'filter', y);
      setPerformanceParam(punchBlock, 'crush', x * 0.85);
      return;
    }
    void startAudio().then((audio) => {
      const slot = audio.slot(lane.instrument);
      const module = song?.routing.voices.find((voice) => voice.instrument.id === lane.instrument)?.instrument.module;
      if (slot === undefined || module !== 'confu.synth') return;
      audio.setParam(slot, bendParam, y * 2);
      audio.setParam(slot, vibratoParam, x);
    }).catch(report);
  }

  function renameTrack() {
    picker = null;
    void openInstrument().then(async () => {
      await tick();
      const input = document.querySelector<HTMLInputElement>('[aria-label="Track name"]');
      input?.focus({ preventScroll: true });
      input?.select();
    });
  }

  function deleteTrack() {
    if (!track || (song?.tracks.length ?? 0) < 2 || graphBusy) return;
    picker = null;
    confirming = 'delete';
    selectedForConfirm = track.id;
  }

  function addTrack(trigger?: HTMLButtonElement) {
    if (graphBusy) return;
    picker = 'add';
    confirming = null;
    void openInstrument(trigger);
  }

  function newInstrumentParams(module: string, block: number): DocumentCommand[] {
    if (module === 'confu.acid') return [{ type: 'setParam', block, param: 'voicing', value: 1 }];
    return [];
  }

  /** The picker's Import tile: a track file exported from an instrument
   * panel becomes a new track with that instrument and its sound. */
  async function importTrack(file: File) {
    let read: ReturnType<typeof readTrackFile>;
    try { read = readTrackFile(JSON.parse(await file.text())); } catch { read = undefined; }
    if (!read) { status = 'That file is not a CONFUstudio track'; return; }
    picker = 'add';
    await chooseMachine(read.machine, read.name, read.module, read.params);
  }

  async function chooseMachine(machine: TrackMachine, baseName: string, instrumentModule?: string, imported?: Record<string, number>) {
    if (!song || !workspace) return;
    if (picker === 'replace' && !imported) {
      if (!track) return;
      pendingMachine = machine;
      pendingModule = instrumentModule;
      selectedForConfirm = track.id;
      confirming = 'replace';
      return;
    }
    const ids = freshIds(song, 2);
    const id = ids[0]!;
    const instrument = ids[1]!;
    const module = instrumentModule ?? (machine.kind === 'drum' ? 'confu.drums' : 'confu.synth');
    const channel = freeChannels(song, mixerChannels)[0];
    if (channel === undefined) { status = `All ${mixerChannels} mixer channels are in use`; return; }
    let name = baseName;
    for (let suffix = 2; song.tracks.some((lane) => lane.name === name); suffix++) {
      const ending = ` ${suffix}`;
      name = baseName.slice(0, 8 - ending.length) + ending;
    }
    const command: DocumentCommand = {
      type: 'insertTrack', index: song.tracks.length,
      track: { id, name, instrument, ...machine },
      voice: { channel, instrument: { id: instrument, module }, effects: [] },
    };
    const params = imported
      ? Object.entries(imported).map(([param, value]): DocumentCommand => ({ type: 'setParam', block: instrument, param, value }))
      : newInstrumentParams(module, instrument);
    if (await editGraph(params.length ? { type: 'batch', commands: [command, ...params] } : command)) {
      selectTrack(id);
      if (faceOf(module) || module === 'confu.sampler') {
        picker = null;
        void openInstrument();
      } else renameTrack();
    }
  }

  async function confirmTrackEdit() {
    const action = confirming;
    const id = selectedForConfirm;
    const current = song?.tracks.find((lane) => lane.id === id);
    confirming = null;
    if (!current || !song) return;
    if (action === 'replace' && pendingMachine) {
      const machine = pendingMachine;
      const module = pendingModule;
      pendingMachine = null;
      pendingModule = undefined;
      // A machine with its own instrument: switch the lane's kind, then the
      // voice's module, as one undoable edit.
      const command: DocumentCommand = module
        ? { type: 'batch', commands: [
          ...(current.kind === machine.kind ? [] : [{ type: 'replaceTrackMachine', track: current.id, machine } as DocumentCommand]),
          { type: 'replaceInstrument', block: current.instrument, module },
          ...newInstrumentParams(module, current.instrument),
        ] }
        : { type: 'replaceTrackMachine', track: current.id, machine };
      if (await editGraph(command)) {
        picker = null;
        document.querySelector<HTMLElement>('.cx-side[data-panel="instrument"]')?.scrollTo(0, 0);
        speakerMessage = `${current.name} REPLACED`;
      }
    } else if (action === 'delete' && song.tracks.length > 1) {
      const index = song.tracks.indexOf(current);
      const neighbour = song.tracks[index + 1] ?? song.tracks[index - 1];
      const commands: DocumentCommand[] = [{ type: 'removeTrack', track: current.id }];
      if (song.tracks.filter((lane) => lane.instrument === current.instrument).length === 1) commands.push({ type: 'removeVoice', instrument: current.instrument });
      if (await editGraph({ type: 'batch', commands })) {
        muted = new Set([...muted].filter((id) => id !== current.id));
        solo = new Set([...solo].filter((id) => id !== current.id));
        applyMute();
        if (neighbour) selectTrack(neighbour.id);
        clearTimeout(deleteTimer);
        showUndo('Track deleted');
      }
    }
  }

  function showUndo(text: string) {
    clearTimeout(deleteTimer);
    deleteText = text;
    deleteUndoRevision = workspace?.state.revision ?? -1;
    deleteNotice = true;
    deleteTimer = setTimeout(() => { deleteNotice = false; }, 6000);
  }

  /** Carries out the clear key: one edit, so one undo restores it. */
  async function confirmClear() {
    clearing = false;
    if (!song || typeof clearable === 'string') return;
    const target = clearable;
    const command = clearCommand(song, target);
    if (!command) { speakerMessage = 'THE MIX IS ALREADY FRESH'; return; }
    const gone = new Set('lanes' in target ? target.lanes.map((lane) => lane.id) : []);
    const index = song.tracks.findIndex((lane) => gone.has(lane.id));
    const neighbour = song.tracks.slice(index).find((lane) => !gone.has(lane.id)) ?? song.tracks.slice(0, index).reverse().find((lane) => !gone.has(lane.id));
    if (!(await editGraph(command))) return;
    if (target.kind === 'reset') {
      muted = new Set();
      solo = new Set();
    } else {
      muted = new Set([...muted].filter((id) => !gone.has(id)));
      solo = new Set([...solo].filter((id) => !gone.has(id)));
      if (neighbour && gone.size) selectTrack(neighbour.id);
      pickChain('voice');
    }
    applyMute();
    speakerMessage = target.kind === 'reset' ? 'FRESH MIX' : `${target.name.toUpperCase()} DELETED`;
    showUndo(target.kind === 'reset' ? 'Mix reset' : `${target.kind === 'group' ? 'Group' : target.kind === 'return' ? 'Return' : 'Track'} deleted`);
  }

  function punch(block: number, param: 'repeat' | 'tape', pressed: boolean, source: string) {
    const id = `${block}:${param}`;
    const sources = punches.get(id) ?? new Set<string>();
    const wasPressed = sources.size > 0;
    if (pressed) sources.add(source);
    else sources.delete(source);
    if (sources.size) punches.set(id, sources);
    else punches.delete(id);
    if (wasPressed === (sources.size > 0)) return;
    const index = descriptor('confu.punch').params.findIndex((definition) => definition.id === param);
    const write = (audio: EngineHost) => {
      const slot = audio.slot(block);
      if (slot !== undefined) audio.setParam(slot, index, punches.has(id) ? 1 : 0);
    };
    if (host) write(host);
    else if (pressed) void startAudio().then(write).catch(report);
  }

  function releasePunches() {
    for (const [id, sources] of punches) {
      const [block, param] = id.split(':');
      for (const source of sources) punch(Number(block), param as 'repeat' | 'tape', false, source);
    }
  }

  /** REPEAT or ARP pressed or let go (the strip keys, G and H): held on
   * the master while the song plays, a switch for the track otherwise. */
  function perform(key: 'repeat' | 'arp', pressed: boolean) {
    // A held master key always lets go, whatever the mode is by now.
    if (!masterKeys && !(masterHeld[key] && !pressed)) {
      if (pressed) togglePerform(key);
      return;
    }
    const block = punchBlock;
    if (block === undefined || masterHeld[key] === pressed) return;
    masterHeld = { ...masterHeld, [key]: pressed };
    if (pressed || masterHeld.repeat || masterHeld.arp) masterRate(block);
    if (key === 'arp') setPerformanceParam(block, 'arp', pressed ? Math.min(4, ARP_PATTERNS[arpStyle]!.code) : 0);
    punch(block, 'repeat', pressed, key);
    if (!masterHeld.repeat && !masterHeld.arp) {
      for (const param of ['repeat_div', 'arp']) {
        const saved = song?.params[block]?.[param] ?? descriptor('confu.punch').params.find((p) => p.id === param)!.default;
        setPerformanceParam(block, param as 'repeat_div' | 'arp', saved);
        delete performanceValues[`${block}:${param}`];
      }
    }
  }

  /** The held master key's rate (ARP's while both are held). */
  function masterRate(block: number) {
    setPerformanceParam(block, 'repeat_div', PERFORM_RATES[masterHeld.arp ? arpRate : repeatRate]!.div);
  }

  function togglePerform(key: 'repeat' | 'arp') {
    if (track?.kind !== 'melodic') { speakerMessage = 'REPEAT AND ARP PLAY MELODIC TRACKS'; return; }
    trackPerform = trackPerform === key ? 'off' : key;
    showPerform(key, trackPerform === key ? undefined : 'OFF');
  }

  /** A drag or arrow on REPEAT or ARP: `y` steps the rate (up faster), `x`
   * ARP's style. */
  function stepPerform(key: 'repeat' | 'arp', axis: 'x' | 'y', delta: number) {
    const last = PERFORM_RATES.length - 1;
    if (axis === 'x') arpStyle = ((arpStyle + delta) % ARP_PATTERNS.length + ARP_PATTERNS.length) % ARP_PATTERNS.length;
    else if (key === 'arp') arpRate = Math.max(0, Math.min(last, arpRate + delta));
    else repeatRate = Math.max(0, Math.min(last, repeatRate + delta));
    const block = punchBlock;
    if (masterKeys && block !== undefined && masterHeld[key]) {
      masterRate(block);
      if (key === 'arp') setPerformanceParam(block, 'arp', Math.min(4, ARP_PATTERNS[arpStyle]!.code));
    }
    showPerform(key);
  }

  function showPerform(key: 'repeat' | 'arp', value?: string) {
    clearTimeout(readoutTimer);
    readout = { id: key, caption: key === 'arp' ? 'Arp' : 'Repeat',
      value: value ?? (key === 'arp' ? `${ARP_PATTERNS[arpStyle]!.label} ${PERFORM_RATES[arpRate]!.label}` : PERFORM_RATES[repeatRate]!.label) };
    readoutTimer = setTimeout(() => { readout = null; }, 1200);
  }

  function setPerformanceParam(block: number, param: 'filter' | 'crush' | 'repeat_div' | 'cut' | 'arp' | 'tape_time', value: number) {
    const definition = descriptor('confu.punch').params.find((entry) => entry.id === param)!;
    if (!Number.isFinite(value)) return;
    const key = `${block}:${param}`;
    performanceValues[key] = Math.max(definition.min, Math.min(definition.max, value));
    const index = descriptor('confu.punch').params.indexOf(definition);
    void startAudio().then((audio) => {
      const slot = audio.slot(block);
      const current = performanceValues[key];
      if (slot !== undefined && current !== undefined) audio.setParam(slot, index, current);
    }).catch(report);
  }

  /** Commands a held key repeats. */
  const repeatable = new Set(['step.previous', 'step.next', 'track.previous', 'track.next', 'undo', 'redo']);

  /** Runs a keyboard command (see keys.ts for the list and default keys). */
  function runCommand(command: string) {
    const number = /^track\.(\d+)$/.exec(command);
    if (number) {
      const lane = song?.tracks[Number(number[1]) - 1];
      if (lane) { pickChain('voice'); selectTrack(lane.id); }
      return;
    }
    const views: Record<string, Area> = { 'view.seq': 'seq', 'view.mixer': 'mixer', 'view.roll': 'roll', 'view.automation': 'automation', 'view.project': 'song' };
    if (views[command]) { showArea(views[command]); return; }
    const length = track?.length ?? 16;
    switch (command) {
      case 'play': void playPause().catch(report); break;
      case 'restart': void restart().catch(report); break;
      case 'record': recording = !recording; break;
      case 'click': toggleClick(); break;
      case 'view.fx': {
        const key = document.querySelector<HTMLButtonElement>('.cx-fx-key');
        if (rightOpen) closeSide('right');
        else if (key) showEffects(chainTarget, key);
        break;
      }
      case 'view.settings': settings.showModal(); break;
      case 'view.instrument': if (leftOpen) closeSide('left'); else void openInstrument(); break;
      case 'hints': hints = !hints; break;
      case 'track.master': pickChain('master'); speakerMessage = 'MASTER'; break;
      case 'track.previous': shiftTrack(-1); break;
      case 'track.next': shiftTrack(1); break;
      case 'track.mute': if (track) toggleMute(track, true); break;
      case 'track.solo': if (track) { soloLanes([track], true); speakerMessage = `${track.name} ${solo.has(track.id) ? 'SOLO' : 'ON'}`; } break;
      case 'track.add': addTrack(); break;
      case 'track.rename': renameTrack(); break;
      case 'track.delete':
        if (typeof clearable !== 'object') break;
        if (area !== 'mixer') showArea('mixer');
        clearing = true;
        speakerMessage = '<< SLIDE HERE TO UNDO';
        break;
      case 'undo': void history(false); break;
      case 'redo': void history(true); break;
      case 'save': void workspace?.flush().then(() => { speakerMessage = 'SAVED'; }).catch(report); break;
      case 'export': void exportSong().catch(report); break;
      case 'step.previous': selectedStep = (selectedStep + length - 1) % length; break;
      case 'step.next': selectedStep = (selectedStep + 1) % length; break;
      case 'step.toggle': if (area === 'seq' && track && selectedStep < track.length) toggleStep(selectedStep); break;
      case 'pattern.previous': choosePattern(pattern - 1); break;
      case 'pattern.next': choosePattern(pattern + 1); break;
      case 'octave.down': case 'octave.up': {
        const [low, high] = track ? midiNoteRange(track) : [-24, 36] as const;
        octave = Math.max(Math.floor((low - octaveBase(track)) / 12), Math.min(Math.ceil((high - 23 - octaveBase(track)) / 12), octave + (command === 'octave.down' ? -1 : 1)));
        break;
      }
    }
  }

  function keyboard(event: KeyboardEvent) {
    if (!workspace || event.defaultPrevented || document.querySelector(':popover-open')) return;
    const key = event.key.toLowerCase();
    if (key === 'escape' && (confirming || drawer || area !== 'seq' || heldStep !== null || soundOpen)) {
      event.preventDefault();
      if (confirming) confirming = null;
      else if (drawer) closeSide();
      else if (heldStep !== null || soundOpen) changePage(area === 'mixer' ? 'mix' : 'main');
      else showArea('seq');
      return;
    }
    if (event.target instanceof HTMLSelectElement || event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement) return;
    if (key === 'shift') { shifted = true; return; }
    const command = keyStore.table.get(comboOf(event));
    // Space and Return on a focused key press that key.
    const pressesFocus = !event.shiftKey && (event.code === 'Space' || event.code === 'Enter') && event.target instanceof HTMLButtonElement;
    if (command && !pressesFocus) {
      event.preventDefault();
      if (!event.repeat || repeatable.has(command)) runCommand(command);
      return;
    }
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const action = heldKeys.get(event.code);
    if (action && !event.shiftKey) {
      event.preventDefault();
      if (!event.repeat) performanceActions.dispatch(action, event.code, 'press');
      return;
    }
    if (event.repeat) return;
    if (key === 'escape') { hints = false; return; }
    if (key.length === 1 && track?.kind === 'drum' && 'zxcvb'.includes(key)) {
      const lane = song?.tracks.find((lane) => lane.kind === 'drum' && lane.note === 'zxcvb'.indexOf(key));
      if (lane) {
        selectTrack(lane.id);
        void audition(lane).catch(report);
      }
    } else if (key.length === 1 && noteKeys.includes(key) && track?.kind === 'melodic') {
      const release = playPiano(noteKeys.indexOf(key) + octave * 12 + octaveBase(track), event.timeStamp);
      typedNotes.get(key)?.();
      if (release) typedNotes.set(key, release);
    }
  }

  /** Roll notes played on the computer keyboard, until their key comes up. */
  const typedNotes = new Map<string, () => void>();
  function keyUp(event: KeyboardEvent) {
    if (event.key === 'Shift') shifted = false;
    const key = event.key.toLowerCase();
    typedNotes.get(key)?.();
    typedNotes.delete(key);
  }

  async function createSong(name: string) {
    if (!workspace || graphBusy) return;
    pendingGraph = true;
    stick?.release();
    performanceActions.releaseSources(() => true);
    releasePunches();
    const identity = { id: newId(), name, updated: Date.now() };
    try {
      const opened = workspace.create(identity);
      const current = workspace.state.song ?? identity;
      if (!library.some((song) => song.id === current.id)) {
        library = [{ ...current, song: workspace.snapshot().song }, ...library];
      }
      rememberSong(current.id);
      resetTransport();
      await opened;
      transportSongGeneration = workspace.audioSongGeneration;
    } finally { pendingGraph = false; }
  }

  async function switchSong(id: string) {
    const entry = library.find((candidate) => candidate.id === id);
    if (!entry || !workspace || graphBusy || id === wsState?.song?.id) return;
    pendingGraph = true;
    stick?.release();
    performanceActions.releaseSources(() => true);
    releasePunches();
    try {
      const opened = workspace.open(entry);
      rememberSong(workspace.state.song?.id ?? id);
      resetTransport();
      await opened;
      transportSongGeneration = workspace.audioSongGeneration;
    } finally { pendingGraph = false; }
  }

  async function importSong(file: File) {
    if (!workspace || graphBusy) return;
    pendingGraph = true;
    status = '';
    try {
      const { readProject } = await import('../sample-project');
      const document = await readProject(file, async (value) => {
        const validation = await DocumentCore.load();
        try { validation.open(value); return validation.snapshot().song; }
        finally { validation.close(); }
      });
      const name = file.name.replace(/(?:\.confu-song)?\.json$|\.confu-project$/i, '').trim() || 'Imported song';
      const identity = { id: newId(), name, updated: Date.now() };
      const opened = workspace.open({ ...identity, song: document }, true);
      library = [{ ...identity, song: workspace.snapshot().song }, ...library];
      rememberSong(identity.id);
      resetTransport();
      await Promise.all([opened, workspace.flush()]);
      transportSongGeneration = workspace.audioSongGeneration;
    } finally { pendingGraph = false; }
  }

  async function exportSong() {
    if (!workspace || !wsState?.song) return;
    const snapshot = workspace.snapshot().song;
    const name = wsState.song.name;
    if (snapshot.samples?.length) {
      const { packProject } = await import('../sample-project');
      downloadProjectFile(await packProject(snapshot), name, 'confu-project');
    } else downloadProjectFile(new Blob([JSON.stringify(snapshot)], { type: 'application/json' }), name, 'confu-song.json');
  }

  async function loadSample(file: File) {
    if (!workspace || !track || graphBusy) return;
    const block = track.instrument;
    const generation = workspace.audioSongGeneration;
    pendingGraph = true;
    status = '';
    try {
      const { importWave } = await import('../wave-import');
      const sample = await importWave(file);
      if (disposed || generation !== workspace.audioSongGeneration) return;
      await workspace.apply({ type: 'setSample', block, sample });
      refresh();
    } finally { pendingGraph = false; }
  }

  function downloadProjectFile(file: Blob, title: string, extension: string) {
    const url = URL.createObjectURL(file);
    const link = document.createElement('a');
    const name = title.replace(/[\\/:*?"<>|\u0000-\u001f]/g, '-').trim() || 'CONFUstudio';
    link.href = url;
    link.download = `${name}.${extension}`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 5000);
  }

  async function exportWav() {
    if (wavRender) { wavRender.abort(); return; }
    if (wavFile) {
      downloadProjectFile(wavFile.blob, wavFile.title, 'wav');
      wavFile = null;
      return;
    }
    if (!workspace || !wsState?.song || graphBusy) return;
    const current = workspace.snapshot().song;
    const bars = current.arrangement.reduce((total, row) => total + row.bars, 0);
    if (!bars) return;
    const seconds = bars * 4 * 60 / current.tempo;
    if (seconds + SONG_WAV_TAIL_SECONDS > MAX_SONG_WAV_SECONDS) {
      throw new Error('WAV export supports up to ten minutes including the effect tail');
    }
    const title = wsState.song.name;
    const { patch, slots } = workspace.renderPatch();
    const controls = new Encoder();
    for (const lane of current.tracks) {
      const slot = slots[lane.id];
      if (slot !== undefined) controls.setParam(slot, songModeParam, 1);
    }
    const controller = new AbortController();
    wavRender = controller;
    wavProgress = 0;
    status = '';
    try {
      const [{ renderSong }, { assetsFor, sampleSizes }] = await Promise.all([
        import('../song-render'), import('../sample-project'),
      ]);
      const blob = await renderSong({
        engineUrl: new URL(engineWasmUrl, document.baseURI).href,
        patch, assets: await assetsFor(sampleSizes(current)), controls: controls.play().take(), musicalFrames: Math.ceil(seconds * SONG_WAV_RATE),
      }, controller.signal, (percent) => wavProgress = percent);
      wavFile = { blob, title };
    } catch (error) {
      if (!controller.signal.aborted) throw error;
    } finally {
      wavProgress = null;
      wavRender = undefined;
    }
  }

  function resetTransport() {
    midiNotes.clear();
    performanceActions.releaseSources(() => true);
    releasePunches();
    performanceValues = {};
    sceneMix = 0;
    recording = false;
    songAt = undefined;
    selectedTrack = null;
    heads = {};
    hits = new Map();
    changePage(area === 'mixer' ? 'mix' : 'main');
    clipboard = null;
    tapTimes = [];
    lastMelodic = null;
    pattern = 0;
    arrangementMode = false;
    position = positionAt(0);
    playing = false;
    playIntent = false;
    renderPlaying = false;
    muted = new Set();
    solo = new Set();
    muteTick = -1;
    selectedStep = 0;
    deleteNotice = false;
    meters = {};
    clipBase = {};
    displaySignals = [];
    latestWave = undefined;
    lastPosition = 0;
    status = '';
    refresh();
  }
</script>

{#snippet transport()}
  <div class="cx-transport" role="group" aria-label="Transport" inert={screensaver}>
    <button type="button" class="cx-transport-key is-play" aria-label={playing ? 'Pause' : 'Play'} aria-pressed={playing}
      onpointerdown={(event) => { if (event.button === 0) void playPause().catch(report); }}
      onclick={(event) => { if (event.detail === 0) void playPause().catch(report); }}>
      <img src={playing ? pauseIcon : playIcon} width={playing ? 11 : 17} height={playing ? 14 : 18} alt="" />
      <kbd class="cf-keyhint value-11" aria-hidden="true">Space</kbd>
    </button>
    <button type="button" class="cx-transport-key is-stop" aria-label="Stop" title="Stop; again to silence everything"
      onpointerdown={(event) => { if (event.button === 0) void stopAll().catch(report); }}
      onclick={(event) => { if (event.detail === 0) void stopAll().catch(report); }}>
      <img src={stopIcon} width="12" height="12" alt="" />
    </button>
    <button type="button" class="cx-transport-key is-rec" aria-label="Record" aria-pressed={recording} onclick={() => { recording = !recording; }}>
      <img src={recording ? recordOnIcon : recordIcon} width="13" height="13" alt="" />
      <kbd class="cf-keyhint value-11" aria-hidden="true">⇧R</kbd>
    </button>
    <button type="button" class="cx-transport-key is-browse" aria-pressed={leftOpen} aria-label="Instrument controls"
      onclick={(event) => { if (leftOpen) closeSide('left'); else { picker = null; void openInstrument(event.currentTarget); } }}>
      <img src={instrumentIcon} width="54" height="36" alt="" />
    </button>
  </div>
{/snippet}

{#snippet screenPage()}
  {#if track && song}
    {#if page === 'main'}
      <div class="cx-performance-graphic" class:has-preview={!!previewKind}>
        {#if previewKind && workspace && track}<SoundPreview {workspace} block={track.instrument} kind={previewKind}
          voice={track.kind === 'drum' ? track.note : 0} live={liveCutoff} controls={previewControls}
          member={memberOf(track)} light={light(toneOf(track))} calm={reduced} />{/if}
        <MainDisplay {track} tracks={song.tracks} {lane} {selectedStep} {playing} {hits} bind:scope />
      </div>
    {:else if page === 'seq'}
      {@const trig = lane[selectedStep]}
      <div class="cx-step-screen">
        <span class="cf-doto cf-doto--13">STEP {String(selectedStep + 1).padStart(2, '0')} / {String(track.length).padStart(2, '0')}</span>
        <Segments value={trig ? (track.kind === 'melodic' ? noteName(track, trig.note ?? 0) : String(Math.round(trig.velocity * 100))) : 'OFF'} kind={14} height={58} digits={4} align="left" />
        <span class="cf-doto cf-doto--13">{trig ? `${trig.chord?.length ? `${chordLabel(trig.chord)} · ` : ''}${(CONDITIONS.find((c) => c.code === trig.condition)?.label ?? 'always').toUpperCase()}${trig.chance < 1 ? ` · ${Math.round(trig.chance * 100)}%` : ''}${trig.ratchet > 1 ? ` · ${trig.ratchet}X` : ''}` : 'TAP THE PAD TO ADD'}</span>
        <div class="cx-step-keys">
          <button type="button" class="cx-screen-key" aria-pressed={!!trig?.accent} onclick={() => editStep(selectedStep, { accent: !trig?.accent })}>Accent</button>
          {#if track.kind === 'melodic'}
            <select class="cx-screen-key cx-chord" aria-label="Chord" disabled={!trig} value={chordId(trig?.chord)}
              onchange={(event) => {
                const id = event.currentTarget.value;
                editStep(selectedStep, { chord: [...(CHORDS.find((c) => c.id === id)?.intervals ?? [])] });
              }}>
              <option value="none">No chord</option>
              {#each CHORDS as chord (chord.id)}<option value={chord.id}>{chord.label}</option>{/each}
              {#if chordId(trig?.chord) === 'custom'}<option value="custom" disabled>Custom</option>{/if}
            </select>
          {/if}
          <button type="button" class="cx-screen-key" disabled={!trig} onclick={() => editStep(selectedStep, { reset: true })}>Reset</button>
          <button type="button" class="cx-screen-key" disabled={!trig} onclick={() => updateStep(selectedStep, null)}>Clear</button>
        </div>
        {#if trig && trackVoice?.instrument.module === 'confu.acid'}
          <span class="cx-acid-slide-hint">Slide: extend Length to overlap the next note.</span>
        {/if}
        <PatternMap steps={lane.slice(0, track.length)} {selectedStep} {playhead} compact />
        <div class="gb-scr-wave cx-main-wave"><canvas bind:this={scope} aria-label="Instrument output waveform"></canvas></div>
      </div>
    {:else if page === 'mix' && channelEq && workspace}
      <div class="cx-eq-screen">
        <div class="cx-spectrum-graph">
          {#if channelDisplay?.spectrum && channelDisplay.spectrumPeak}
            <!-- Bars and peak holds as two paths: two attributes change a frame, not 128 rects. -->
            <svg class="cx-spectrum" viewBox="0 0 64 96" preserveAspectRatio="none" role="img" aria-label="Track spectrum">
              <path d={spectrumBars(channelDisplay.spectrum)} />
              <path class="cx-spectrum-hold" d={spectrumHolds(channelDisplay.spectrumPeak)} />
            </svg>
          {/if}
          <EqCurve {workspace} settings={channelEq} />
        </div>
        <span class="cx-eq-axis cf-doto" aria-hidden="true"><i>20</i><i>100</i><i>1K</i><i>10K</i><i>20K</i></span>
        <div class="cx-display-meters" role="group" aria-label="Mix meters">
          <button type="button" class="cx-meter-main" aria-expanded={meterInfo} title="Show all meters" onclick={() => { meterInfo = !meterInfo; }}>
            <span>Peak</span><strong>{toDb(channelDisplay?.hold ?? 0)}</strong><span>dBFS</span>
          </button>
          {#if meterInfo}
            <div class="cx-meter-more">
              <span>RMS {toDb(channelDisplay?.rms ?? 0)} dBFS</span>
              <span>Master {toDb(masterDisplay?.truePeak ?? 0)} dBTP</span>
              <span>{(masterDisplay?.lufs ?? -70) > -70 ? masterDisplay!.lufs.toFixed(1) : '−∞'} LUFS</span>
              <span>Limit {limiterReduction.toFixed(1)} dB GR</span>
              <span>Punch {punchReduction.toFixed(1)} dB GR</span>
            </div>
          {/if}
        </div>
      </div>
    {:else}
      <div class="cx-performance-graphic" class:has-preview={!!previewKind}>
        {#if previewKind && workspace && track}<SoundPreview {workspace} block={track.instrument} kind={previewKind}
          voice={track.kind === 'drum' ? track.note : 0} live={liveCutoff} controls={previewControls}
          member={memberOf(track)} light={light(toneOf(track))} calm={reduced} />{/if}
        <div class="gb-scr-wave cx-main-wave">
          <canvas bind:this={scope} aria-label="Instrument output waveform"></canvas>
        </div>
      </div>
    {/if}
  {/if}
{/snippet}

{#snippet screen()}
  <div class="cx-screen cf-screen">
    {@render transport()}
    <div class="cx-screen-content" role="region" aria-label="Screen" inert={screensaver}>
      <div class="cx-screen-panel">
        <div class="cx-screen-detail">
          <!-- U19: one wide zone of big text. The track name opens the
               details (tempo, click, state and the area's status line). -->
          <div class="cx-scr-head">
            <button type="button" class="cx-scr-name" aria-expanded={screenInfo} aria-controls="cx-scr-info" title="Show screen details"
              style:color={track ? light(toneOf(track)) : undefined} onclick={() => showInfo(!screenInfo)}>
              {track?.name.toUpperCase() ?? 'NO TRACK'}{track && silenced.has(track.id) ? ' ·M' : ''}
            </button>
            <span class="cx-position" role="group" aria-label="Transport position">
              <span class="cx-scr-glyph" class:is-rec={recording || countingIn} aria-hidden="true">{countingIn ? '◔' : recording ? (playing ? '●' : '○') : playing ? '▶' : '■'}</span>
              <strong>{position.bar}.{position.beat}</strong>
            </span>
            <div class="gb-live-pattern" role="group" aria-label="Pattern being edited">
              <button type="button" aria-label="Previous pattern" onclick={() => choosePattern(pattern - 1)}>‹</button>
              <span aria-label={`Pattern ${pattern + 1}`}>{patternLabel(pattern)}</span>
              <button type="button" aria-label="Next pattern" onclick={() => choosePattern(pattern + 1)}>›</button>
            </div>
          </div>
          <div class="cx-screen-body" style:--screen-track={track ? light(toneOf(track)) : 'var(--led)'}>
            {#if clearing && typeof clearable === 'object'}
              <div class="cx-scr-warn" class:is-reset={clearable.kind === 'reset'} role="alert">
                <strong>{clearable.kind === 'reset' ? 'RESET THE MIX?' : `DELETE ${clearable.name.toUpperCase()}?`}</strong>
                <span>{clearWarning(clearable)}</span>
                <span class="cx-scr-tip">Changed your mind later? Slide the speaker grille left to undo.</span>
              </div>
            {:else}
              {@render screenPage()}
            {/if}
            <div id="cx-scr-info" class="cx-scr-info" hidden={!screenInfo}>
              <div class="gb-scr-status">
                <span>{Math.round(song?.tempo ?? 0)} BPM</span>
                <button type="button" class="gb-scr-click" aria-pressed={click} title="Metronome (Shift+K)" onclick={toggleClick}>CLICK</button>
                <span class="gb-scr-state" class:is-rec={recording || countingIn}>{countingIn ? '◔ COUNT' : recording ? (playing ? '● REC' : '○ REC') : playing ? '▶ PLAY' : '■ STOP'}</span>
              </div>
              <div class="cx-scr-context">{#each areaContext as item, i (i)}<span>{item}</span>{/each}</div>
            </div>
          </div>
          <div class="cx-context-readout">
            {#if readout}
              <span>{readout.caption}</span>
              <strong class="cx-focus-value">{readout.value}{readout.id === 'bpm' ? ' BPM' : ''}</strong>
            {:else}
              <div class="cx-main-playback" role="group" aria-label="Playback">
                {#if playing}
                  {#if songAt}<span>Section {songAt.index + 1}</span>{/if}
                  {#if trackHead}
                    <span>Playing {patternLabel(trackHead.pattern)}</span>
                    {#if !songAt && trackHead.pattern !== pattern}<span class="is-queued">Queued {patternLabel(pattern)}</span>{/if}
                  {/if}
                {/if}
              </div>
            {/if}
          </div>
        </div>
        <ScreenWheel {banks} index={bankIndex} controls={visibleSliders} {linkedControl} onTurn={turnTo}
          onChange={applyControl} onActive={holdControl} />
      </div>
    </div>
    {#if (screensaver || party) && song}
      <BandDisplay tracks={song.tracks} {hits} {silenced} {playing} {party} beat={party ? (partyBeat % 4) + 1 : position.beat} calm={reduced}
        section={songAt ? `S${songAt.index + 1} · ${patternLabel(song.arrangement[songAt.index]?.pattern ?? 0)}` : patternLabel(trackHead?.pattern ?? pattern)}
        tip={party ? 'Party! Hold MST again, or tap here, to stop.' : (playing ? playbackTips : idleTips).at(tip % (playing ? playbackTips : idleTips).length)!}
        onWake={(member, at) => { if (party) { party = false; if (!screensaver) return; } wakeScreen(true, member, at); }} />
    {/if}
    {#if ripple}
      {#key ripple.key}<span class="cx-wake-ripple" aria-hidden="true" style:left={`${ripple.x}px`} style:top={`${ripple.y}px`}
        onanimationend={() => { ripple = null; }}></span>{/key}
    {/if}
  </div>
{/snippet}

{#snippet under()}
  <div class="cx-under" role="group" aria-label="Performance">
    <Joystick bind:this={stick} disabled={!track || (track.kind === 'drum' && punchBlock === undefined)} onMove={express}
      vertical={track?.kind === 'drum' ? 'Filter' : 'Pitch'} horizontal={track?.kind === 'drum' ? 'Crush' : 'Vibrato'} />
    <div class="cx-tempo">
      {#if tempoControl}
        <Control control={tempoControl} phone={false} compact bare skin={physicalCaps[0]} active={linkedControl === tempoControl.id}
          onChange={(value) => { if (tempoControl) applyControl(tempoControl, value); }}
          onActive={(held) => { if (tempoControl) holdControl(tempoControl, held); }} onPress={tapTempo} />
        <button type="button" class="cx-tap" aria-label="Tap tempo" onclick={tapTempo}>BPM · TAP</button>
      {/if}
    </div>
    {#if swing}<Control control={swing} phone={false} compact hideValue skin={physicalCaps[1]} active={linkedControl === swing.id}
      onChange={(value) => { if (swing) applyControl(swing, value); }} onActive={(held) => { if (swing) holdControl(swing, held); }} />{/if}
    <HoldButton label="Fill" pressed={fill} hint="Hold to play Fill trigs (F)"
      onHold={(pressed, source) => performanceActions.dispatch('fill', source, pressed ? 'press' : 'release')} />
    {#each ['repeat', 'arp'] as const as key (key)}
      <PerformKey label={key === 'arp' ? 'Arp' : 'Repeat'} top={key === 'arp' ? ARP_PATTERNS[arpStyle]!.label : undefined}
        caption={PERFORM_RATES[key === 'arp' ? arpRate : repeatRate]!.label} latching={!masterKeys} split={key === 'arp'}
        lit={masterKeys ? masterHeld[key] : trackPerform === key} disabled={masterKeys && punchBlock === undefined}
        hint={masterKeys
          ? `Hold to ${key === 'arp' ? 'arpeggiate' : 'repeat'} the master (${key === 'arp' ? 'H' : 'G'}). Drag ${key === 'arp' ? 'up or down for the rate, sideways for the style' : 'any way for the rate'}`
          : `Tap to ${key === 'arp' ? 'arpeggiate' : 'repeat'} the notes you play on this track, and record them (${key === 'arp' ? 'H' : 'G'}). Drag ${key === 'arp' ? 'up or down for the rate, sideways for the style' : 'any way for the rate'}`}
        onHold={(pressed, source) => performanceActions.dispatch(key, source, pressed ? 'press' : 'release')}
        onToggle={() => togglePerform(key)} onStep={(axis, delta) => stepPerform(key, axis, delta)} />
    {/each}
    <button type="button" class="gb-text-key cx-keep" class:is-taking={take} aria-pressed={take !== null} disabled={!take && graphBusy}
      aria-label={take ? `Keep: bar ${takeDone} of ${keepBars}` : `Keep ${bars(keepBars).toLowerCase()}`}
      title="Record the next bars to a WAV from the next bar line. Hold and drag up or down for one bar, sideways for big jumps. Press again to stop early"
      data-wheel-keys onpointerdown={keepDown} onpointermove={keepMove} onpointerup={keepUp} onpointercancel={keepUp} onkeydown={keepKey}
      onclick={() => { if (keepDragged) keepDragged = false; else void toggleTake(); }}>Keep<i class="cx-keep-bars">{take ? `${takeDone}/${keepBars}` : keepBars}</i></button>
    <Crossfader position={sceneMix} storedA={Object.keys(song?.scenes[0]?.params ?? {}).length > 0} storedB={Object.keys(song?.scenes[1]?.params ?? {}).length > 0}
      onMove={moveScenes} onStore={(index) => { void workspace?.captureScene(index).catch(report); speakerMessage = `SCENE ${index ? 'B' : 'A'} STORED. HOLD ON TO THAT ONE.`; }} />
  </div>
{/snippet}

{#snippet middle()}
  {#if workspace && song && track}
    <div class="cx-middle" data-area={area} data-stage-scroll={area !== 'seq' ? '' : undefined}>
      {#if area === 'seq'}
        {#snippet padActions()}
          <div class="cx-pattern-keys" role="group" aria-label="Pattern edit">
            <button type="button" class="cx-len-step is-word" onclick={copyPattern}>Copy</button>
            <button type="button" class="cx-len-step is-word" disabled={!clipboard} onclick={() => editPattern('paste')}>Paste</button>
            <button type="button" class="cx-len-step is-word" onclick={() => editPattern('clear')}>Clear</button>
          </div>
        {/snippet}
        <PadGrid actions={padActions} {track} {lane} length={track.length} selected={selectedStep} held={heldStep} {picked} {playhead}
          {lights} pitchParam={trackInfo?.pitchParam ?? null} {pitchBase} keyHints=''
          onPage={(first) => { seqOffset = first; }}
          onToggle={toggleStep} onPaint={paintSteps} onNotes={playPads} bind:chromatic bind:chords bind:hold scale={rollScale} onReset={(index) => editStep(index, { reset: true })} onEdit={editStep} onHold={holdStep}
          onPick={(steps) => { picked = steps; if (!steps.length) heldStep = null; else if (heldStep === null || !steps.includes(heldStep)) holdStep(steps[steps.length - 1]!); }} onLocks={lockSteps}
          onLength={setLength} onReadout={(caption, value) => { clearTimeout(readoutTimer); readout = { id: 'pad', caption, value }; readoutTimer = setTimeout(() => { readout = null; }, 1200); }} />
      {:else if area === 'mixer'}
        <MixerArea {workspace} {song} {track} {meters} {clips} onClearClips={clearClips} {correlation} {muted} {solo} columns={COLUMNS} bind:scroller={mixerScroll}
          canSplit={(instrument) => !!splitCommands(song!, instrument, mixerChannels)} onSplit={(instrument) => void splitKit(instrument)}
          onSelect={(id) => { pickChain('voice'); selectTrack(id); changePage('mix'); }} onMute={muteLanes} onSolo={soloLanes} onChange={applyControl} onActive={holdControl}
          onGroupEffects={(group, trigger) => { groupKey(group, 'tap', trigger, false, false); if (members(song!, group).length) showEffects('group', trigger); }} onUngroup={(group) => void ungroup(group)} {folded} {mainsFolded}
          onReturnEffects={(send, trigger) => { returnSend = send; showEffects('return', trigger); }}
          onAddReturn={(send, trigger) => { returnSend = send; showEffects('return', trigger); }}
          clear={clearable} {clearing} onClear={() => { clearing = true; speakerMessage = '<< SLIDE HERE TO UNDO'; }}
          onConfirmClear={() => void confirmClear()} onCancelClear={() => { clearing = false; }} />
      {:else if area === 'roll'}
        <section class="cx-roll-area" aria-label="Piano roll">
        <PianoRoll {track} {pattern} selected={selectedStep} {playhead} {octave} bind:scale={rollScale}
          onSelect={(index) => { selectedStep = index; }} onPlace={placeNote} onRemove={(index) => updateStep(index, null)}
          onVelocity={setNoteVelocity} onLength={setNoteLength} onPlay={playPiano} onOctave={(value) => { octave = value; }} />
        </section>
      {:else if area === 'automation' && trackVoice}
        {#key track.id}
          <Automation trackName={track.name} automation={track.automation ?? { lanes: [], lfos: [] }} length={track.length}
            parameters={descriptor(trackVoice.instrument.module).params} values={workspace.parameters(track.instrument)} {playhead}
            onCommit={(automation) => { if (track) submit({ type: 'setAutomation', track: track.id, automation }); }} />
        {/key}
      {:else}
        <SongArea {song} {pattern} columns={COLUMNS} {playing} {arrangementMode} at={songAt} {library} songId={wsState?.song?.id ?? ''}
          saveStatus={wsState?.saveStatus ?? ''} canRetrySave={!!wsState?.canRetrySave} canUndo={!!wsState?.canUndo} canRedo={!!wsState?.canRedo} busy={graphBusy} {theme} {hints}
          onArrangement={(rows) => submit({ type: 'setArrangement', rows })} onArrangementMode={setArrangementMode}
          onSwitchSong={(id) => void switchSong(id).catch(report)} onNewSong={() => void createSong(`Song ${library.length + 1}`).catch(report)}
          onImportSong={(file) => void importSong(file).catch(report)} onExportSong={() => void exportSong().catch(report)}
          onRetrySave={() => void workspace?.retrySave()}
          {wavProgress} wavReady={wavFile !== null} onWav={() => void exportWav().catch(report)}
          onHistory={(redo) => void history(redo)} onTheme={() => setTheme(theme === 'studio' ? 'stage' : 'studio')}
          onHints={() => { hints = !hints; }} onSettings={() => settings.showModal()} onSelectTrack={selectTrack} {folded} bind:scroller={mixerScroll} />
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet tabs()}
  <nav class="cx-tabs" aria-label="Gear">
    <button type="button" class="cx-tab label-11 is-project" aria-pressed={area === 'song'}
      title="Song mode, the song library and export" onpointerdown={(event) => { if (event.button === 0) showArea('song'); }} onclick={() => showArea('song')}><span class="cx-tab-label">Project</span></button>
    <div class="cx-view-tabs">
      {#each areas as item (item.id)}
        <button type="button" class="cx-tab label-11" aria-pressed={area === item.id}
          aria-label={item.id === 'seq' ? 'Seq' : item.label}
          title={item.id === 'roll' ? 'Piano roll' : undefined}
          disabled={item.id === 'roll' && !song?.tracks.some((lane) => lane.kind === 'melodic')}
          onpointerdown={(event) => { if (event.button === 0 && !(item.id === 'roll' && !song?.tracks.some((lane) => lane.kind === 'melodic'))) showArea(item.id); }}
          onclick={() => showArea(item.id)}><span class="cx-tab-label">{item.id === 'seq' ? 'Sequencer' : item.label}</span></button>
      {/each}
      <!-- The effects key: red like the instrument key, the last of the side keys. -->
      <button type="button" class="cx-fx-key" aria-label="FX" title="Effects" aria-pressed={rightOpen}
        onclick={(event) => { if (rightOpen) closeSide('right'); else showEffects(chainTarget, event.currentTarget); }}><span class="cx-fx-letters" aria-hidden="true"><b>F</b><b>X</b></span></button>
    </div>
  </nav>
{/snippet}

{#snippet device()}
  {#if song && workspace}
    <div class="gb-device cf-device has-grain cx-unit" style:width={`${DEVICE.width}px`} style:height={`${DEVICE.height + extra}px`}
      style:--cx-air={`${growth.air}px`} style:--cx-screen-grow={`${growth.screen}px`} style:--cx-strip-grow={`${growth.strip}px`} style:--cx-middle-grow={`${middleGrow}px`}>
      {#each [{ corner: 'tl', angle: 18 }, { corner: 'tr', angle: 72 }, { corner: 'bl', angle: 105 }, { corner: 'br', angle: 40 }] as screw (screw.corner)}
        <i class={`cf-screw is-${screw.corner}`} style:--cf-a={`${screw.angle}deg`} aria-hidden="true"></i>
      {/each}
      <!-- Settings: a bright-yellow satin nut, half of it tucked behind the
           chassis edge like the side labels; its hole is cut through. -->
      <button type="button" class="cx-settings-nut" aria-label="Settings" title="Settings" aria-haspopup="dialog" aria-controls="gb-settings"
        onclick={() => settings.showModal()}>
        <svg viewBox="0 0 64 64" aria-hidden="true">
          <defs>
            <filter id="cx-nut-satin" x="0" y="0" width="100%" height="100%">
              <feTurbulence type="fractalNoise" baseFrequency="2.4" numOctaves="2" seed="7" result="grain" />
              <feColorMatrix in="grain" type="matrix" values="0 0 0 0 .8  0 0 0 0 .62  0 0 0 0 0  0 0 0 -1.4 .78" result="specks" />
              <feComposite in="specks" in2="SourceAlpha" operator="in" result="texture" />
              <feBlend in="SourceGraphic" in2="texture" mode="multiply" />
            </filter>
            <linearGradient id="cx-nut-sheen" x1="0" y1="0" x2=".35" y2="1">
              <stop offset="0" stop-color="#fff" stop-opacity=".34" />
              <stop offset=".45" stop-color="#fff" stop-opacity="0" />
              <stop offset="1" stop-color="#000" stop-opacity=".1" />
            </linearGradient>
          </defs>
          <!-- One evenodd shape: the hexagon with its hole cut out. -->
          <path class="cx-nut-body" fill-rule="evenodd" filter="url(#cx-nut-satin)"
            d="M62 32 47 58H17L2 32 17 6h30ZM32 21a11 11 0 1 0 0 22a11 11 0 1 0 0-22Z" />
          <path class="cx-nut-sheen" fill-rule="evenodd" fill="url(#cx-nut-sheen)"
            d="M62 32 47 58H17L2 32 17 6h30ZM32 21a11 11 0 1 0 0 22a11 11 0 1 0 0-22Z" />
          <path class="cx-nut-chamfer" fill="none" d="M57 32 44.5 53.5h-25L7 32 19.5 10.5h25Z" />
        </svg>
      </button>
      <header class="gb-head cx-head">
        <h1 class="cx-brand" aria-label="CONFUstudio"><span class="cx-brand-confu">CONFU</span><span class="cx-brand-studio">studio</span></h1>
        <Speaker message={speakerMessage} pulse={speakerPulse} {party} idle={!playing && !starting && !recording && !readout} {reduced} phone={false} wide {theme} disabled={!track}
          onAudition={() => { if (track) void audition(track, track.patterns[pattern]?.[selectedStep]?.note ?? 0).catch(report); }}
          onUndo={() => void history()} onRedo={() => void history(true)} />
      </header>
      {@render screen()}
      {@render under()}
      {@render middle()}
      <TrackStrip {song} {track} {muted} {solo} levels={trackLevels} busy={graphBusy} columns={COLUMNS} bind:rail={stripRail}
        onScroll={(left) => { if (left !== keysEcho && mixerScroll && mixerScroll.scrollLeft !== left) mixerScroll.scrollLeft = left; }}
        chain={chainTarget} {mainsFolded} foldable={area === 'mixer'} onParty={toggleParty} onSelect={(id) => { pickChain('voice'); selectTrack(id); }} onMute={(row, immediate) => toggleMute(row, immediate)} onMove={moveTrack} onAdd={addTrack}
        onGroup={(tracks) => void groupTracks(tracks)} onGroupKey={groupKey} {folded}
        onMoveGroup={(group, steps) => void editGraph({ type: 'batch', commands: Array.from({ length: Math.abs(steps) }, () => ({ type: 'moveGroup' as const, group, step: Math.sign(steps) })) })}
        {returnSend} onReturns={(send) => { void showReturn(send); speakerMessage = `RETURN ${letterOf(send)}`; }} onMaster={() => { pickChain('master'); if (area === 'mixer') mainsOpen = !mainsOpen; speakerMessage = 'MASTER'; }} />
      {@render tabs()}
      {#if muteTick >= 0}<span class="gb-mute-queued label-11" role="status">Mute or solo queued for next bar</span>{/if}
      {#if toast && toast !== toastHidden}<output class="gb-live-status" aria-live="polite"><button type="button" class="cx-toast" title="Tap to put away"
        onclick={() => { if (status === toast) status = ''; else toastHidden = toast; }}>{toast}</button></output>{/if}
    </div>
  {/if}
{/snippet}

<!-- One header for both side panels: the track's chip (its cap auditions
     the track), the panel's kind, and the X. A master or group chain shows
     its name in place of the chip. -->
{#snippet sideHead(kind: string, closeLabel: string, close: () => void, bus?: string)}
  <header class="cf-encl-head cx-side-head">
    {#if bus || !track || !song}<strong class="cx-side-bus">{bus ?? ''}</strong>
    {:else}<TrackChip {track} {song} onAudition={() => { if (track) void audition(track, lane[selectedStep]?.note ?? 0).catch(report); }} />{/if}
    <strong class="cf-label label-11 cx-side-kind">{kind}</strong>
    <button type="button" class="cf-chip-nav" aria-label={closeLabel} onclick={close}><img src={closeIcon} width="16" height="16" alt="" /></button>
  </header>
{/snippet}

{#snippet left()}
  {#if workspace && song}
    {@const module = trackVoice?.instrument.module}
    {@const face = module ? faceOf(module) : undefined}
    {@const groupPage = chainTarget === 'group' && track ? groupOf(song, track) : undefined}
    <section class="cf-encl has-grain gb-enclosure cx-side cx-rack" data-panel="instrument" data-stage-scroll aria-label="Instrument" tabindex="-1">
      {#each ['tl', 'tr', 'bl', 'br'] as corner (corner)}<i class={`cf-screw is-${corner}`} aria-hidden="true"></i>{/each}
      {@render sideHead(groupPage ? 'Group' : 'Instrument', 'Close panel', () => closeSide('left'), groupPage?.name)}
      {#if groupPage}
        <GroupPanel {song} group={groupPage} busy={graphBusy} folded={folded.has(groupPage.strip.id)}
          onRename={(name) => submit({ type: 'renameGroup', group: groupPage.strip.id, name })}
          onSelect={(lane) => { pickChain('voice'); selectTrack(lane.id); }}
          onFold={() => fold(groupPage.strip.id)} onEffects={(trigger) => showEffects('group', trigger)}
          onDelete={() => void ungroup(groupPage.strip.id).then((done) => { if (done) showUndo('Group deleted'); })} />
      {:else}
          {#if track && !picker && confirming !== 'replace'}
            <button type="button" class="gb-text-key cx-replace" disabled={graphBusy} onclick={(event) => {
              picker = 'replace';
              const panel = event.currentTarget.closest<HTMLElement>('.cx-side');
              panel?.scrollTo(0, 0);
              panel?.focus({ preventScroll: true });
            }}>Replace instrument</button>
          {/if}
      {#if confirming === 'replace'}
        <div class="cx-delete-actions" role="group" aria-label={`Replace the machine on ${song.tracks.find((row) => row.id === selectedForConfirm)?.name ?? 'this track'}`}>
          <button type="button" class="gb-text-key is-red" onclick={() => void confirmTrackEdit()}>Confirm replace</button>
          <button type="button" class="gb-text-key" onclick={() => { confirming = null; }}>Cancel</button>
        </div>
      {/if}
      {#snippet instrumentFace()}
        {#if face && module && workspace && track}
          {#key `${track.instrument}:${module}`}
            <InstrumentFace {face} {workspace} {track} {module} revision={wsState?.revision ?? 0}
              phone={!sidesInline} busy={graphBusy} live={liveValues} {liveCutoff} held={heldStep} lockStep={heldStep === null ? null : lane[heldStep]} {locked}
              onDone={() => changePage('main')}
              onChange={applyControl} onActive={holdControl} onCommand={submit} />
          {/key}
        {/if}
      {/snippet}
      <InstrumentPanel {workspace} {song} {track} live={liveValues} phone={!sidesInline} {picker} busy={graphBusy}
        face={face ? instrumentFace : undefined} bind:scope={instrumentScope} sourceCaps={physicalCaps.slice(2)}
        onPicker={(value) => {
          picker = value;
          confirming = null;
          document.querySelector<HTMLElement>('.cx-side[data-panel="instrument"]')?.scrollTo(0, 0);
        }}
        onMachine={(machine, name, module) => void chooseMachine(machine, name, module)}
        onImport={(file) => void importTrack(file)}
        onSample={(file) => void loadSample(file).catch(report)}
        onAuditionSample={() => { if (track) void audition(track).catch(report); }}
        onRename={(name) => { if (track) submit({ type: 'setTrackName', track: track.id, name }); }}
        onColour={(colour) => { if (track) submit({ type: 'setTrackColour', track: track.id, colour }); }} onDelete={deleteTrack} confirmingDelete={confirming === 'delete' && selectedForConfirm === track?.id}
        onConfirmDelete={() => void confirmTrackEdit()} onCancelDelete={() => { confirming = null; }}
        onCommand={(command) => { if (command.type === 'replaceTrackMachine') void editGraph(command); else submit(command); }}
        onChange={(control, value, group) => { inspectSound(control, group); applyControl(control, value); }}
        onActive={(control, held, group) => { if (held) inspectSound(control, group); holdControl(control, held); }} />
      {/if}
    </section>
  {/if}
{/snippet}

{#snippet right()}
  {#if workspace && song}
    <section class="cf-encl has-grain gb-enclosure cx-side cx-rack" data-panel="effects" data-stage-scroll aria-label="Effects rack" tabindex="-1">
      {#each ['tl', 'tr', 'bl', 'br'] as corner (corner)}<i class={`cf-screw is-${corner}`} aria-hidden="true"></i>{/each}
      {@render sideHead('Effect', 'Close effects', () => closeSide('right'), chainTarget === 'master' ? 'Master' : chainTarget === 'group' ? 'Group' : chainTarget === 'return' ? `Return ${letterOf(returnSend)}` : undefined)}
      <Pedalboard {workspace} {song} {track} phone={!sidesInline} target={chainTarget} send={returnSend} busy={graphBusy} onTarget={(value) => { chainTarget = value; releasePunches(); }}
        onUngroup={(group) => void ungroup(group)} {reductions} {spectra} tick={duckTick} {playing}
        onGraph={editGraph} onChange={applyControl} onActive={holdControl} onPunch={punch} {performanceValues} onPerformanceParam={setPerformanceParam} onCommand={submit}
        {tripped} {recovering} onSwitchOn={switchOn} />
    </section>
  {/if}
{/snippet}

{#if song && workspace}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (Studio shortcuts run when the instrument has focus.) -->
  <div class="gb gb-studio cx-studio" class:cf-show-keys={hints} class:is-party={party && !reduced} data-party={partyBeat % 2} class:is-shift={secondLayer}
    role="application" aria-label="CONFUstudio" tabindex="0" onkeydown={keyboard} onkeyup={keyUp}>
    <Stage width={DEVICE.width} height={DEVICE.height} grow={GROW} bind:extra sideWidth={SIDE_WIDTH} {left} {right} showLeft={panels.left} showRight={panels.right} {device} onCloseDrawer={() => closeSide()} bind:drawer bind:sidesInline />
    {#if deleteNotice && wsState?.revision === deleteUndoRevision}
      <div class="gb-delete-toast" role="status">{deleteText} <button type="button" class="gb-text-key" onclick={() => void history()}>Undo</button></div>
    {/if}
  </div>
{:else}
  <p role="status">{status || 'Loading CONFUstudio…'}</p>
{/if}

<dialog id="gb-settings" class="cx-settings" bind:this={settings} aria-labelledby="gb-settings-title">
  <header>
    <h2 id="gb-settings-title">Settings</h2>
    <form method="dialog"><button class="gb-text-key" aria-label="Close settings">Close</button></form>
  </header>
  <button type="button" class="gb-text-key" aria-haspopup="dialog" onclick={() => capLibrary.show()}>Swap knobs</button>
  <button type="button" class="gb-text-key" aria-haspopup="dialog" onclick={() => keyBindings.show()}>Keyboard</button>
  <button type="button" class="gb-text-key" title="Stop runs the tape down over this length first; a second Stop cuts it short"
    onclick={() => setTapeStop(TAPE_STOP_BEATS[(TAPE_STOP_BEATS.indexOf(tapeStopBeats as 0) + 1) % TAPE_STOP_BEATS.length]!)}>
    Tape stop: {tapeStopBeats ? `${tapeStopBeats === 0.5 ? '1/2' : tapeStopBeats} beat${tapeStopBeats > 1 ? 's' : ''}` : 'off'}</button>
  <button type="button" class="gb-text-key" disabled={midiConnecting} onclick={() => void toggleMidi()}>
    {disconnectMidi ? 'Disable MIDI input' : 'Enable MIDI input'}
  </button>
  {#if midiStatus}<p role="status">{midiStatus}</p>{/if}
  <button type="button" class="gb-text-key" disabled={recording} onclick={() => {
    settings.close();
    showScreensaver();
    void tick().then(() => document.querySelector<HTMLElement>('.cx-attract')?.focus({ preventScroll: true }));
  }}>Preview screensaver</button>
</dialog>
<KeyBindings bind:this={keyBindings} />
<KnobLibrary bind:this={capLibrary} preferences={knobPreferences} labels={knobLabels} onChange={changeCaps} />
