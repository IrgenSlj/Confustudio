<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { ActionMap } from '../actions';
  import { BlocksWorkspace, type WorkspaceState } from '../blocks/workspace';
  import { DocumentCore, type DocumentCommand, type SongDocument, type Step, type TrackMachine } from '../document';
  import { arrangementPattern, nextBar, stepAt } from '../clock';
  import { EngineHost } from '../engine';
  import { descriptor } from '../params';
  import { loadLibrary, newId, rememberSong, lastSongId, type SongEntry } from '../store';
  import Advanced from './Advanced.svelte';
  import Control from './Control.svelte';
  import InstrumentPanel from './InstrumentPanel.svelte';
  import HoldButton from './HoldButton.svelte';
  import Pedalboard from './Pedalboard.svelte';
  import PianoRoll from './PianoRoll.svelte';
  import Segments from './Segments.svelte';
  import Speaker from './Speaker.svelte';
  import TrackBay from './TrackBay.svelte';
  import TrackChip from './TrackChip.svelte';
  import { freshIds } from './studio-document';
  import { blankStep, cap, controls, light, noteName, paramControl, toneOf, type ControlModel, type Page, type Track } from './controls';
  import playIcon from './design/icons/play.svg';
  import stopIcon from './design/icons/stop.svg';
  import recordIcon from './design/icons/record.svg';
  import shiftIcon from './design/icons/shift.svg';
  import instrumentIcon from './design/icons/sliders.svg';
  import fxIcon from './design/icons/pedal.svg';
  import rollIcon from './design/icons/roll.svg';
  import previousIcon from './design/icons/chevron-left.svg';
  import nextIcon from './design/icons/chevron-right.svg';
  import closeIcon from './design/icons/close.svg';

  const pages: { id: Page; label: string; pending?: boolean }[] = [
    { id: 'seq', label: 'Trig' }, { id: 'sound', label: 'Src' }, { id: 'filter', label: 'Fltr' },
    { id: 'amp', label: 'Amp' }, { id: 'fx', label: 'FX' }, { id: 'mix', label: 'Mix' },
    { id: 'lfo', label: 'LFO' }, { id: 'mod', label: 'Mod', pending: true }, { id: 'song', label: 'Song' },
  ];
  const stepKeys = '12345678qwertyui';
  const noteKeys = 'zsxdcvgbhnjm';
  const letters = 'ABCDEFGH';
  const shortName: Record<string, string> = { Kick: 'KIK', Snare: 'SNR', Clap: 'CLP', Hat: 'HAT', Open: 'OPN', Bass: 'BAS', Lead: 'LED' };
  const seqParam = descriptor('confu.seq').params;
  const patternParam = seqParam.findIndex((p) => p.id === 'pattern');
  const songModeParam = seqParam.findIndex((p) => p.id === 'song');
  const muteParam = seqParam.findIndex((p) => p.id === 'mute');
  const fillParam = seqParam.findIndex((p) => p.id === 'fill');
  const heldKeys = new Map([['KeyF', 'fill'], ['KeyG', 'repeat'], ['KeyH', 'tape']]);
  let workspace = $state.raw<BlocksWorkspace | null>(null);
  let host: EngineHost | null = null;
  let opening: Promise<EngineHost> | null = null;
  let disposed = false;
  let snapshotFrame = 0;
  let heldControl: string | null = null;
  let readoutTimer: ReturnType<typeof setTimeout> | undefined;
  let raf = 0;
  let scope = $state<HTMLCanvasElement>();
  let instrumentScope = $state<HTMLCanvasElement>();
  let reduced = $state(false);
  let speakerPulse = $state(0);
  let speakerMessage = $state('GB-1');
  let modes = $state<HTMLDivElement>();
  let modesBefore = $state(false);
  let modesAfter = $state(false);
  const panels = [
    { id: 'instrument', label: 'Instrument', icon: instrumentIcon },
    { id: 'effects', label: 'Pedalboard', icon: fxIcon },
    { id: 'roll', label: 'Piano roll', icon: rollIcon },
    { id: 'mixer', label: 'Mixer', icon: instrumentIcon },
    { id: 'controls', label: 'Step and sound controls', icon: rollIcon },
    { id: 'project', label: 'Project', icon: null },
  ] as const;
  type Panel = typeof panels[number]['id'];
  let sheet = $state<Panel | null>(null);
  let toolsOpen = $state(false);
  let toolsKey = $state<HTMLButtonElement>();
  let expanded = $state(false);
  let sheetElement = $state<HTMLElement>();
  let sheetReturn: HTMLElement | null = null;
  let advancedOpen = $state(false);
  let sheetDrag: number | null = null;
  let picker = $state<'add' | 'replace' | null>(null);
  let chainTarget = $state<'voice' | 'master'>('voice');
  let pendingGraph = $state(false);
  let linkedControl = $state<string | null>(null);
  let confirming = $state<'delete' | 'replace' | null>(null);
  let pendingMachine: TrackMachine | null = null;
  let selectedForConfirm: number | null = null;
  let deleteNotice = $state(false);
  let deleteUndoRevision = $state(-1);
  let deleteTimer: ReturnType<typeof setTimeout> | undefined;
  const punches = new Map<string, Set<string>>();
  let fill = $state(false);
  let performanceValues = $state<Record<string, number>>({});
  let clipboard = $state.raw<Map<number, (Step | null)[]> | null>(null);
  const performanceActions = new ActionMap([
    { id: 'fill', label: 'Fill', kind: 'hold', run: (value) => { fill = value > 0; applyFill(); } },
    { id: 'repeat', label: 'Repeat', kind: 'hold', run: (value) => masterPunch('repeat', value > 0) },
    { id: 'tape', label: 'Tape stop', kind: 'hold', run: (value) => masterPunch('tape', value > 0) },
  ]);

  let song = $state.raw<SongDocument | null>(null);
  let wsState = $state.raw<WorkspaceState | null>(null);
  let library = $state.raw<SongEntry[]>([]);
  let page = $state<Page>('seq');
  let phone = $state(false);
  let theme = $state<'studio' | 'stage'>('studio');
  let selectedTrack = $state<number | null>(null);
  let selectedStep = $state(0);
  let pattern = $state(0);
  let heardPattern = $state(0);
  let pendingPatternTick = -1;
  let playhead = $state(-1);
  let playing = $state(false);
  let starting = $state(false);
  let recording = $state(false);
  let arrangementMode = $state(false);
  let func = $state(false);
  let shifted = $state(false);
  let hints = $state(false);
  let octave = $state(0);
  let status = $state('');
  let audioStatus = $state('');
  let muted = $state.raw<Set<number>>(new Set());
  let solo = $state.raw<Set<number>>(new Set());
  let muteTick = $state(-1);
  const silenced = $derived(new Set((song?.tracks ?? []).filter((lane) => muted.has(lane.id) || (solo.size && !solo.has(lane.id))).map((lane) => lane.id)));
  let levels = $state.raw<Record<number, number>>({});
  let readout = $state<{ id: string; caption: string; value: string } | null>(null);

  const track = $derived(song?.tracks.find((lane) => lane.id === selectedTrack) ?? song?.tracks[0]);
  const lane = $derived(track?.patterns[pattern] ?? []);
  const secondLayer = $derived(func || shifted);
  const edits = $derived(workspace && song && track ? controls(workspace, song, page, track, pattern, selectedStep) : []);
  const liveEdits = $derived.by(() => {
    if (!workspace || !song || !track) return [];
    const mix = controls(workspace, song, 'mix', track, pattern, selectedStep);
    const sound = controls(workspace, song, track.kind === 'drum' ? 'sound' : 'filter', track, pattern, selectedStep);
    const level = mix[0];
    const liveLevel = phone && level?.label === 'Kit Level' ? { ...level, label: 'Kit lvl' } : level;
    return [sound.find((control) => !control.disabled), liveLevel, mix.find((control) => control.id === 'bpm')]
      .filter((control): control is ControlModel => !!control);
  });
  const masterId = $derived(song?.routing.master.at(-1)?.id ?? song?.routing.limiter);
  const kickLanes = $derived(song?.tracks.filter((lane) => lane.kind === 'drum' && lane.note === 0).map((lane) => lane.id) ?? []);
  // Graph edits apply live; only an unacknowledged one blocks the next.
  const graphBusy = $derived(starting || pendingGraph);

  function refresh() {
    if (!workspace) return;
    wsState = workspace.state;
    const read = workspace.snapshot();
    song = read.song;
    if (!song.tracks.some((t) => t.id === selectedTrack)) selectedTrack = song.tracks[0]?.id ?? null;
  }

  function changed() {
    if (!snapshotFrame) snapshotFrame = requestAnimationFrame(() => {
      snapshotFrame = 0;
      refresh();
      const current = [...liveEdits, ...edits].find((item) => item.id === readout?.id);
      if (current && readout?.value !== current.segment) readout = { id: current.id, caption: current.label, value: current.segment };
    });
  }

  function report(error: unknown) {
    status = error instanceof Error ? error.message : String(error);
  }

  onMount(() => {
    const mobile = matchMedia('(max-width: 989px)');
    const motion = matchMedia('(prefers-reduced-motion: reduce)');
    const size = () => { phone = mobile.matches; };
    const reduce = () => { reduced = motion.matches; };
    const release = () => {
      shifted = false;
      performanceActions.releaseSources(() => true);
      releasePunches();
    };
    const releaseKey = (event: KeyboardEvent) => {
      const action = heldKeys.get(event.code);
      if (action) performanceActions.dispatch(action, event.code, 'release');
    };
    const dismissTools = (event: PointerEvent) => {
      if (toolsOpen && event.target instanceof Element && !event.target.closest('.gb-tools-anchor')) toolsOpen = false;
    };
    const visibility = () => {
      if (document.visibilityState !== 'hidden') return;
      release();
      void workspace?.flush();
    };
    size();
    reduce();
    mobile.addEventListener('change', size);
    motion.addEventListener('change', reduce);
    window.addEventListener('blur', release);
    window.addEventListener('keyup', releaseKey);
    window.addEventListener('pointerdown', dismissTools, true);
    document.addEventListener('visibilitychange', visibility);
    try { setTheme(localStorage.getItem('confu.gb1.theme') === 'stage' ? 'stage' : 'studio'); } catch { setTheme('studio'); }
    void initialize().catch(report);
    raf = requestAnimationFrame(draw);
    return () => {
      disposed = true;
      cancelAnimationFrame(raf);
      cancelAnimationFrame(snapshotFrame);
      clearTimeout(readoutTimer);
      clearTimeout(deleteTimer);
      mobile.removeEventListener('change', size);
      motion.removeEventListener('change', reduce);
      window.removeEventListener('blur', release);
      window.removeEventListener('keyup', releaseKey);
      window.removeEventListener('pointerdown', dismissTools, true);
      document.removeEventListener('visibilitychange', visibility);
      void workspace?.close().catch(report);
      void host?.close().catch(report);
    };
  });

  async function initialize() {
    const core = await DocumentCore.load();
    if (disposed) { core.close(); return; }
    workspace = new BlocksWorkspace(core, changed, audioFailure);
    try { library = await loadLibrary(); } catch { status = 'Song library unavailable'; }
    if (disposed) return;
    const entry = library.find((e) => e.id === lastSongId()) ?? library[0];
    if (entry) {
      try { await workspace.open(entry); rememberSong(entry.id); }
      catch (error) { report(error); }
    } else await createSong('Demo');
    refresh();
  }

  function setTheme(next: 'studio' | 'stage') {
    theme = next;
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem('confu.gb1.theme', next); } catch { /* preference */ }
  }

  function watchSignals() {
    if (!song || !workspace) return;
    const blocks = new Map<number, boolean>(song.routing.voices.map((voice) => [voice.instrument.id, voice.instrument.id === track?.instrument]));
    if (masterId !== undefined) blocks.set(masterId, false);
    const taps: Parameters<BlocksWorkspace['monitor']>[0] = Array.from(blocks, ([block, scope]) => ({ block, scope }));
    for (const kick of kickLanes) taps.push({ block: kick, noteOns: true });
    workspace.monitor(taps);
  }

  $effect(() => {
    // The effect follows selection and graph changes. Runtime signals stay with the host.
    watchSignals();
  });

  function startAudio(): Promise<EngineHost> {
    if (host) return Promise.resolve(host);
    if (opening) return opening;
    starting = true;
    opening = EngineHost.start((message) => { audioStatus = message; }).then(async (audio) => {
      if (!workspace || disposed) { await audio.close(); throw new Error('Song session closed'); }
      try {
        audio.telemetry = (telemetry) => {
          lastPosition = telemetry.position;
          renderPlaying = telemetry.playing;
        };
        audio.onError = (error) => { if (host === audio) audioFailure(error); };
        watchSignals();
        await workspace.attachAudio(audio);
        host = audio;
        sendPattern();
        applyMute();
        applyFill();
        audioStatus = '';
        return audio;
      } catch (error) {
        workspace.detachAudio();
        await audio.close().catch(report);
        throw error;
      }
    }).finally(() => { starting = false; opening = null; });
    return opening;
  }

  function audioFailure(error: unknown) {
    const failed = host;
    host = null;
    workspace?.detachAudio();
    renderPlaying = false;
    playing = false;
    playhead = -1;
    levels = {};
    void failed?.close().catch(report);
    report(error);
  }

  async function togglePlay() {
    if (!workspace || starting || pendingGraph) return;
    const audio = await startAudio();
    if (playing) {
      audio.stop();
      audio.seek(0);
      pendingPatternTick = -1;
    } else {
      sendPattern();
      audio.play();
    }
  }

  function draw() {
    const sample = host?.readOutputTelemetry();
    if (sample) {
      const isPlaying = sample.playing;
      const column = isPlaying ? stepAt(sample.position) : -1;
      if (!isPlaying && playing) {
        heardPattern = pattern;
        pendingPatternTick = -1;
      } else if (pendingPatternTick >= 0 && sample.position >= pendingPatternTick) {
        heardPattern = pattern;
        pendingPatternTick = -1;
      }
      const arranged = isPlaying && arrangementMode && song ? arrangementPattern(song.arrangement, sample.position) : undefined;
      if (arranged !== undefined) heardPattern = arranged;
      if (column !== playhead) playhead = column;
      if (playing !== isPlaying) {
        playing = isPlaying;
        speakerMessage = `${playing ? 'PLAY' : 'STOP'} ${Math.round(song?.tempo ?? 0)}`;
      }
      if (muteTick >= 0 && (!isPlaying || sample.position >= muteTick)) muteTick = -1;
      if (sample.signals.length) {
        const next: Record<number, number> = {};
        for (const signal of sample.signals) next[signal.block] = Math.round(Math.max(0, Math.min(1, (20 * Math.log10(Math.max(0.00001, signal.rms)) + 48) / 48)) * 20) / 20;
        if (Object.entries(next).some(([id, value]) => levels[Number(id)] !== value)) levels = next;
        const wave = sample.signals.find((signal) => signal.block === track?.instrument)?.scope;
        if (wave) {
          if (scope) drawScope(scope, wave);
          if (instrumentScope) drawScope(instrumentScope, wave);
        }
      }
      if (sample.noteOns.some((id) => kickLanes.includes(id))) speakerPulse++;
    }
    raf = requestAnimationFrame(draw);
  }

  function drawScope(canvas: HTMLCanvasElement, wave: Float32Array) {
    const context = canvas.getContext('2d');
    if (!context) return;
    const width = canvas.clientWidth, height = canvas.clientHeight, dpr = devicePixelRatio;
    if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
    }
    context.setTransform(dpr, 0, 0, dpr, 0, 0);
    context.clearRect(0, 0, width, height);
    context.fillStyle = getComputedStyle(canvas).color;
    for (let x = 0; x < wave.length; x++) {
      context.beginPath();
      context.arc((x + 0.5) * width / wave.length, height * (0.5 - Math.max(-1, Math.min(1, wave[x]!)) * 0.45), 1.5, 0, 2 * Math.PI);
      context.fill();
    }
  }

  function updateStep(index: number, value: Step | null, coalesce = false) {
    if (!workspace || !track) return;
    void workspace.apply({ type: 'setStep', track: track.id, pattern, step: index, value }, { coalesce }).catch(report);
    changed();
  }

  function toggleStep(index: number) {
    selectedStep = index;
    if (!track) return;
    if (secondLayer) {
      func = false;
      const current = lane[index] ?? blankStep(track.kind === 'melodic' ? 0 : undefined);
      updateStep(index, { ...current, accent: !current.accent });
      return;
    }
    const current = lane[index];
    updateStep(index, current ? null : blankStep(track.kind === 'melodic' ? 0 : undefined));
  }

  let drag: { pointer: number; index: number; y: number; velocity: number; moved: boolean } | null = null;
  function startStep(event: PointerEvent, index: number) {
    if (event.button !== 0) return;
    selectedStep = index;
    const current = lane[index];
    if (!current) return;
    (event.currentTarget as HTMLButtonElement).setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, index, y: event.clientY, velocity: current.velocity, moved: false };
  }

  function moveStep(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId || !drag) return;
    const delta = drag.y - event.clientY;
    if (Math.abs(delta) <= 6 && !drag.moved) return;
    drag.moved = true;
    const current = lane[drag.index];
    if (current) updateStep(drag.index, { ...current, velocity: Math.max(0.1, Math.min(1, Math.round((drag.velocity + delta / 120) * 20) / 20)) }, true);
  }

  function clickStep(event: MouseEvent, index: number) {
    const moved = drag?.index === index && drag.moved;
    drag = null;
    if (!moved || event.detail === 0) toggleStep(index);
  }

  function selectTrack(id: number) {
    const index = song?.tracks.findIndex((lane) => lane.id === id) ?? -1;
    const lane = song?.tracks[index];
    if (!lane) return;
    if (selectedTrack !== id) {
      selectedTrack = id;
      linkedControl = null;
      releasePunches();
      speakerMessage = `${String(index + 1).padStart(2, '0')} ${lane.name}`;
      if (sheet === 'roll' && lane.kind !== 'melodic') closePanel();
    }
  }

  function triggerTrack(id: number) {
    const lane = song?.tracks.find((candidate) => candidate.id === id);
    if (lane && secondLayer) {
      toggleMute(lane, true);
      func = false;
    } else selectTrack(id);
  }

  function shiftTrack(direction: number) {
    const index = song?.tracks.findIndex((lane) => lane.id === track?.id) ?? -1;
    const lane = song?.tracks[index + direction];
    if (lane) selectTrack(lane.id);
  }

  function toggleMute(lane: Track, immediate = false) {
    const next = new Set(muted);
    if (next.has(lane.id)) next.delete(lane.id);
    else next.add(lane.id);
    muted = next;
    speakerMessage = `${lane.name} ${next.has(lane.id) ? 'MUTE' : 'ON'}`;
    applyMute(immediate);
  }

  function toggleSolo(lane: Track, immediate = false) {
    const next = new Set(solo);
    if (next.has(lane.id)) next.delete(lane.id);
    else next.add(lane.id);
    solo = next;
    speakerMessage = `${lane.name} ${next.has(lane.id) ? 'SOLO' : 'ON'}`;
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

  function copyPattern() {
    if (song) clipboard = new Map(song.tracks.map((lane) => [lane.id, structuredClone(lane.patterns[pattern] ?? [])]));
  }

  function editPattern(edit: 'paste' | 'clear') {
    if (!song || (edit === 'paste' && !clipboard)) return;
    const commands: DocumentCommand[] = [];
    for (const lane of song.tracks) {
      const steps = edit === 'paste' ? clipboard?.get(lane.id) : Array<Step | null>(16).fill(null);
      if (steps) commands.push({ type: 'setPattern', track: lane.id, pattern, steps });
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
    if (renderPlaying) pendingPatternTick = nextBar(lastPosition);
    else heardPattern = pattern;
  }

  /** Runtime sequencer params after a graph edit. Surviving lanes already
   * hold them; new lanes need them, without queueing a pattern change. */
  function restoreRuntime() {
    for (const lane of song?.tracks ?? []) {
      const slot = host?.slot(lane.id);
      if (slot === undefined) continue;
      host?.setParam(slot, patternParam, pattern);
      host?.setParam(slot, songModeParam, arrangementMode ? 1 : 0);
    }
    applyMute();
    applyFill();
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

  function newPattern() {
    const count = song?.tracks[0]?.patterns.length ?? 16;
    for (let offset = 1; offset <= count; offset++) {
      const candidate = (pattern + offset) % count;
      if (song?.tracks.every((lane) => lane.patterns[candidate]?.every((step) => !step))) {
        choosePattern(candidate);
        return;
      }
    }
    status = 'All pattern slots contain steps';
  }

  function modeEdges() {
    if (!modes) return;
    modesBefore = modes.scrollLeft > 2;
    modesAfter = modes.scrollLeft + modes.clientWidth < modes.scrollWidth - 2;
  }

  $effect(() => {
    const element = modes;
    const active = page;
    if (!element) return;
    const observer = new ResizeObserver(modeEdges);
    observer.observe(element);
    const button = element.querySelector<HTMLElement>(`[data-mode="${active}"]`);
    if (button && (button.offsetLeft < element.scrollLeft || button.offsetLeft + button.offsetWidth > element.scrollLeft + element.clientWidth)) {
      element.scrollTo({ left: Math.max(0, button.offsetLeft - 8), behavior: reduced ? 'instant' : 'smooth' });
    }
    return () => observer.disconnect();
  });

  function changePage(next: Page) {
    if (next === 'mod') {
      speakerMessage = 'MOD SOON';
      return;
    }
    page = next;
    linkedControl = null;
    readout = null;
  }

  function stepPage(direction: number, focus = false) {
    const available = pages.filter((mode) => !mode.pending);
    const index = available.findIndex((mode) => mode.id === page);
    const next = available[(index + direction + available.length) % available.length]!.id;
    changePage(next);
    if (focus) modes?.querySelector<HTMLElement>(`[data-mode="${next}"]`)?.focus({ preventScroll: true });
  }

  function holdControl(control: ControlModel, held: boolean) {
    if (![...liveEdits, ...edits].some((item) => item.id === control.id)) return;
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
    const command = control.command?.(value);
    if (!command || !workspace) return;
    try {
      void workspace.apply(command, { coalesce: true }).catch(report);
      if ([...liveEdits, ...edits].some((item) => item.id === control.id)) {
        linkedControl = control.id;
        activity(control, heldControl === control.id);
      }
      changed();
    } catch (error) { report(error); }
  }

  async function audition(lane: Track, row = 0, write = false) {
    const patternAtPress = pattern;
    if (lane.kind === 'melodic' && !(row in lane.rows)) return;
    if (write && lane.id === track?.id && lane.kind === 'melodic' && (!playing || recording)) {
      const destination = recording && playing ? Math.max(0, playhead) : selectedStep;
      updateStep(destination, { ...(lane.patterns[patternAtPress]?.[destination] ?? blankStep()), row });
    }
    const audio = await startAudio();
    const slot = audio.slot(lane.instrument);
    if (slot === undefined) return;
    const pitch = lane.kind === 'melodic' ? lane.root + lane.rows[row]! / 12 : lane.note / 12;
    audio.note(slot, true, pitch);
    if (lane.kind === 'melodic') setTimeout(() => {
      if (host === audio && audio.slot(lane.instrument) === slot) audio.note(slot, false, pitch);
    }, 160);
  }

  function playPiano(row: number) {
    if (track) void audition(track, row, true).catch(report);
  }

  function placeNote(destination: number, row: number, origin = destination) {
    if (!workspace || track?.kind !== 'melodic' || !(row in track.rows) || !Number.isInteger(destination) || destination < 0 || destination >= 16) return false;
    const command: DocumentCommand = lane[origin] || origin !== destination
      ? { type: 'moveNote', track: track.id, pattern, from: origin, to: destination, row }
      : { type: 'setStep', track: track.id, pattern, step: destination, value: blankStep(row) };
    if (!submit(command)) return false;
    selectedStep = destination;
    refresh();
    return true;
  }

  function setNoteVelocity(index: number, velocity: number) {
    const current = lane[index];
    if (current && Number.isFinite(velocity)) updateStep(index, { ...current, velocity: Math.max(.01, Math.min(1, velocity)) }, true);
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
    releasePunches();
    try {
      await workspace.apply(command);
      clipboard = null;
      performanceValues = {};
      refresh();
      restoreRuntime();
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
      restoreRuntime();
      deleteNotice = false;
    } catch (error) { report(error); }
  }

  async function openPanel(panel: Panel) {
    if (!sheet) sheetReturn = toolsOpen ? toolsKey ?? null : document.activeElement as HTMLElement | null;
    toolsOpen = false;
    if (sheet === panel) return;
    releasePunches();
    sheet = panel;
    expanded = panel === 'roll';
    await tick();
    sheetElement?.focus({ preventScroll: true });
  }

  function closePanel() {
    releasePunches();
    toolsOpen = false;
    sheet = null;
    picker = null;
    confirming = null;
    const target = sheetReturn?.isConnected ? sheetReturn : toolsKey;
    target?.focus({ preventScroll: true });
    sheetReturn = null;
  }

  function renameTrack() {
    picker = null;
    void openPanel('instrument').then(async () => {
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
    void openPanel('instrument');
  }

  function addTrack() {
    if (graphBusy) return;
    picker = 'add';
    confirming = null;
    void openPanel('instrument');
  }

  function showMaster() {
    chainTarget = 'master';
    void openPanel('effects');
  }

  async function chooseMachine(machine: TrackMachine, baseName: string) {
    if (!song || !workspace) return;
    if (picker === 'replace') {
      if (!track) return;
      pendingMachine = machine;
      selectedForConfirm = track.id;
      confirming = 'replace';
      return;
    }
    const ids = freshIds(song, 2);
    const id = ids[0]!;
    const instrument = ids[1]!;
    const module = machine.kind === 'drum' ? 'confu.drums' : 'confu.synth';
    const channels = descriptor('confu.mixer').params.filter((param) => /^ch\d+_gain$/.test(param.id)).length;
    const channel = Array.from({ length: channels }, (_, i) => i).find((i) => !song?.routing.voices.some((voice) => voice.channel === i));
    const shared = channel === undefined && machine.kind === 'drum'
      ? song.routing.voices.find((voice) => voice.instrument.module === module)?.instrument.id : undefined;
    if (channel === undefined && shared === undefined) { status = 'All mixer channels are in use'; return; }
    let name = baseName;
    for (let suffix = 2; song.tracks.some((lane) => lane.name === name); suffix++) {
      const ending = ` ${suffix}`;
      name = baseName.slice(0, 8 - ending.length) + ending;
    }
    const command: DocumentCommand = {
      type: 'insertTrack', index: song.tracks.length,
      track: { id, name, instrument: shared ?? instrument, ...machine },
      ...(channel === undefined ? {} : { voice: { channel, instrument: { id: instrument, module }, effects: [] } }),
    };
    if (await editGraph(command)) {
      selectTrack(id);
      renameTrack();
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
      pendingMachine = null;
      if (await editGraph({ type: 'replaceTrackMachine', track: current.id, machine })) {
        picker = null;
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
        deleteUndoRevision = workspace?.state.revision ?? -1;
        deleteNotice = true;
        deleteTimer = setTimeout(() => { deleteNotice = false; }, 6000);
      }
    }
  }

  function masterPunch(param: 'repeat' | 'tape', pressed: boolean) {
    const block = song?.routing.master.find((effect) => effect.module === 'confu.punch');
    if (block) punch(block.id, param, pressed, 'shortcut');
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

  function setPerformanceParam(block: number, param: 'filter' | 'crush', value: number) {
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

  function keyboard(event: KeyboardEvent) {
    if (!workspace || event.defaultPrevented) return;
    const key = event.key.toLowerCase();
    if (key === 'escape' && (confirming || toolsOpen || sheet)) {
      event.preventDefault();
      if (confirming) confirming = null;
      else if (toolsOpen) { toolsOpen = false; toolsKey?.focus(); }
      else closePanel();
      return;
    }
    if (event.altKey || event.target instanceof HTMLSelectElement || event.target instanceof HTMLInputElement) return;
    if ((event.ctrlKey || event.metaKey) && key === 'z') {
      event.preventDefault();
      void history(event.shiftKey);
      return;
    }
    if (event.ctrlKey || event.metaKey) return;
    if (key === 'shift') { shifted = true; return; }
    const action = heldKeys.get(event.code);
    if (action && !event.shiftKey) {
      event.preventDefault();
      if (!event.repeat) performanceActions.dispatch(action, event.code, 'press');
      return;
    }
    if (event.repeat) return;
    if (key === '?') { hints = !hints; return; }
    if (key === 'escape') { hints = false; func = false; return; }
    if (key === 'insert') { event.preventDefault(); addTrack(); return; }
    if (key === 'f2') { event.preventDefault(); renameTrack(); return; }
    if (key === ' ' && !(event.target instanceof HTMLButtonElement)) { event.preventDefault(); void togglePlay().catch(report); return; }
    if (event.shiftKey && key === 'r') { recording = !recording; return; }
    if (event.shiftKey && key === 'm' && track) { toggleMute(track, true); return; }
    const physicalStep = event.code.startsWith('Digit') ? event.code.slice(5) : event.code.startsWith('Key') ? event.code.slice(3).toLowerCase() : '';
    if (physicalStep.length === 1 && stepKeys.includes(physicalStep)) { event.preventDefault(); toggleStep(stepKeys.indexOf(physicalStep)); return; }
    if (key === '[' || key === ']') { choosePattern(pattern + (key === '[' ? -1 : 1)); return; }
    if (key === '-' || key === '=') { octave = Math.max(-2, Math.min(2, octave + (key === '-' ? -1 : 1))); return; }
    if (key === 'arrowleft' || key === 'arrowright') {
      event.preventDefault();
      selectedStep = (selectedStep + (key === 'arrowleft' ? 15 : 1)) % 16;
      return;
    }
    if ((key === 'arrowup' || key === 'arrowdown') && song) {
      event.preventDefault();
      shiftTrack(key === 'arrowup' ? -1 : 1);
      return;
    }
    if (key.length === 1 && track?.kind === 'drum' && 'zxcvb'.includes(key)) {
      const lane = song?.tracks.find((lane) => lane.kind === 'drum' && lane.note === 'zxcvb'.indexOf(key));
      if (lane) {
        selectTrack(lane.id);
        void audition(lane).catch(report);
      }
    } else if (key.length === 1 && noteKeys.includes(key) && track?.kind === 'melodic') {
      const row = track.rows.indexOf(noteKeys.indexOf(key) + octave * 12);
      if (row >= 0) playPiano(row);
    }
  }

  async function createSong(name: string) {
    if (!workspace) return;
    performanceActions.releaseSources(() => true);
    releasePunches();
    const identity = { id: newId(), name, updated: Date.now() };
    await workspace.create(identity);
    const snapshot = workspace.snapshot().song;
    library = [{ ...identity, song: snapshot }, ...library];
    rememberSong(identity.id);
    resetTransport();
  }

  async function switchSong(id: string) {
    const entry = library.find((candidate) => candidate.id === id);
    if (!entry || !workspace) return;
    performanceActions.releaseSources(() => true);
    releasePunches();
    await workspace.open(entry);
    rememberSong(id);
    resetTransport();
  }

  function resetTransport() {
    performanceActions.releaseSources(() => true);
    releasePunches();
    performanceValues = {};
    clipboard = null;
    pattern = 0;
    arrangementMode = false;
    heardPattern = 0;
    pendingPatternTick = -1;
    playhead = -1;
    playing = false;
    renderPlaying = false;
    muted = new Set();
    solo = new Set();
    muteTick = -1;
    selectedStep = 0;
    deleteNotice = false;
    levels = {};
    refresh();
  }
</script>

{#snippet keyButton(label: string, action: () => void, options: { icon?: string; text?: string; round?: boolean; lit?: boolean; accent?: boolean; large?: boolean; hint?: string; accessible?: string } = {})}
  <div class="cf-button-wrap">
    <button type="button" class={`cf-button cf-button--${options.round ? 'round' : 'square'} cf-button--${options.large ? 'lg' : 'md'} cf-cap--${options.round ? 'ink' : 'milk'}`}
      class:is-lit={options.lit} aria-label={options.accessible ?? label} aria-pressed={options.lit === undefined ? undefined : options.lit}
      style:--cf-cap={options.round ? 'var(--ink-900)' : 'var(--raised)'}
      style:--cf-led={options.accent ? 'var(--accent-led)' : 'var(--track-drums-led)'} onclick={action}>
      {#if !options.round}<span class="cf-button-led" aria-hidden="true"></span>{/if}
      {#if options.icon}<img src={options.icon} class="cf-icon" width={options.large ? 30 : 22} height={options.large ? 30 : 22} alt="" />{/if}
      {#if options.text}<span class="cf-button-text is-symbol" aria-hidden="true">{options.text}</span>{/if}
      {#if options.hint}<kbd class="cf-keyhint value-11" aria-hidden="true">{options.hint}</kbd>{/if}
    </button>
    <span class="label-11 cf-label cf-legend" aria-hidden="true">{label}</span>
  </div>
{/snippet}

{#snippet transport()}
  {@render keyButton(playing ? 'Stop' : 'Play', () => void togglePlay().catch(report), { icon: playing ? stopIcon : playIcon, round: true, large: true, lit: playing, hint: 'Space' })}
  {@render keyButton('Rec', () => { recording = !recording; }, { icon: recordIcon, round: true, accent: true, lit: recording, hint: '⇧R', accessible: 'Record' })}
{/snippet}

{#snippet functionKey()}
  {@render keyButton('Func', () => { func = !func; }, { icon: shiftIcon, accent: true, lit: secondLayer, hint: 'Shift' })}
{/snippet}

{#snippet trigs()}
  {#if song && track}
    {@const tone = toneOf(track)}
    <div class="gb-well st-trigwell" class:is-muted={silenced.has(track.id)}>
      <div class="gb-keys" role="group" aria-label={track.name + ' steps'}>
        {#each lane as trig, index (index)}
          <div class="gb-keycell">
            <button type="button" class="cf-step" class:is-on={!!trig} class:is-accent={!!trig?.accent} class:is-selected={index === selectedStep}
              class:is-now={playing && pattern === heardPattern && playhead === index} class:is-beat={index % 4 === 0} class:is-end={index === 15}
              style:--vel={trig?.velocity ?? 0.8} style:--cf-cap={cap(tone)} style:--cf-led={light(tone)} style:--cf-text={tone === 'lead' ? 'var(--ink-900)' : 'var(--milk-50)'}
              aria-pressed={!!trig} aria-label={`Step ${index + 1}${trig ? `, on, velocity ${Math.round(trig.velocity * 100)}%${trig.accent ? ', accent' : ''}` : ', off'}`}
              onpointerdown={(event) => startStep(event, index)} onpointermove={moveStep} onpointercancel={() => { drag = null; }} onclick={(event) => clickStep(event, index)}>
              {#if index % 4 === 0 || index === 15}<span class="cf-step-mark" aria-hidden="true"></span>{/if}
              <span class="cf-step-glow" aria-hidden="true"></span>
              <span class="cf-step-vel" aria-hidden="true">
                {#each Array(4) as _, i (i)}<i class:is-on={!!trig && trig.velocity > i / 4 + 0.01}></i>{/each}
              </span>
              {#if trig && track.kind === 'melodic'}<span class="cf-step-note value-13" aria-hidden="true">{noteName(track, trig.row ?? 0)}</span>{/if}
              {#if trig && (trig.chance < 1 || trig.condition || trig.ratchet > 1 || trig.micro || Object.keys(trig.locks).length)}
                <span class="gb-step-extra" aria-hidden="true">•</span>
              {/if}
              <kbd class="cf-keyhint value-11" aria-hidden="true">{stepKeys[index]?.toUpperCase()}</kbd>
            </button>
            <span class="gb-keynum value-11" class:is-beat={index % 4 === 0} class:is-end={index === 15} aria-hidden="true">{String(index + 1).padStart(2, '0')}</span>
          </div>
        {/each}
      </div>
      <div class="gb-fog" aria-hidden="true"></div>
    </div>
  {/if}
{/snippet}

{#snippet tabs()}
  <div class="cf-modes" class:fade-l={modesBefore} class:fade-r={modesAfter}>
    <div class="cf-modes-scroll" bind:this={modes} role="tablist" aria-label="Screen mode" onscroll={modeEdges}>
      {#each pages as mode (mode.id)}
        <button type="button" class="cf-mode" data-mode={mode.id} role="tab" aria-selected={page === mode.id}
          aria-controls="gb-screen-panel" tabindex={page === mode.id ? 0 : -1} aria-disabled={mode.pending || undefined}
          class:is-lit={page === mode.id} class:is-pending={mode.pending} onclick={() => changePage(mode.id)}
          onkeydown={(event) => {
            if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
              event.preventDefault();
              event.stopPropagation();
              stepPage(event.key === 'ArrowLeft' ? -1 : 1, true);
            }
          }}>
          <span class="cf-button-led" aria-hidden="true"></span>
          <span class="cf-label label-11">{mode.label}</span>
          {#if mode.pending}<span class="cf-mode-soon value-11">SOON</span>{/if}
        </button>
      {/each}
    </div>
    {#if modesBefore}<button type="button" class="cf-modes-edge is-left" aria-label="Scroll modes left" onclick={() => modes?.scrollBy({ left: -modes.clientWidth * .8, behavior: reduced ? 'instant' : 'smooth' })}>‹</button>{/if}
    {#if modesAfter}<button type="button" class="cf-modes-edge is-right" aria-label="Scroll modes right" onclick={() => modes?.scrollBy({ left: modes.clientWidth * .8, behavior: reduced ? 'instant' : 'smooth' })}>›</button>{/if}
  </div>
{/snippet}

{#snippet encoders(list: ControlModel[], label = 'Encoders A to H')}
  <div class="gb-encoders" role="group" aria-label={label}>
    {#each list as control, index (index)}
      <Control {control} {phone} hint={letters[index] ?? ''} active={linkedControl === control.id}
        onChange={(value) => applyControl(control, value)} onActive={(held) => holdControl(control, held)} />
    {/each}
  </div>
{/snippet}

{#snippet liveScreen()}
  <div class="cf-screen gb-live-screen" aria-label="Performance display">
    <div class="gb-live-heading cf-doto cf-doto--13">
      <span>{track?.name.toUpperCase() ?? 'NO TRACK'}{track && silenced.has(track.id) ? ' · MUTED' : ''}</span>
      <span>{recording ? 'REC' : playing ? 'PLAY' : 'STOP'}</span>
    </div>
    <div class="gb-live-display">
      <div class="gb-live-value">
        <Segments value={readout?.value ?? String(Math.round(song?.tempo ?? 0))} kind={readout ? 14 : 7} height={phone ? 26 : 34} align="left" />
        <span class="cf-doto cf-doto--13">{readout ? readout.caption.toUpperCase() : 'BPM'}</span>
      </div>
      <div class="gb-live-pattern" role="group" aria-label="Pattern">
        <button type="button" aria-label="Previous pattern" onclick={() => choosePattern(pattern - 1)}>‹</button>
        <span class="value-13" aria-label={`Pattern ${pattern + 1}`}>A{String(pattern + 1).padStart(2, '0')}{playing && heardPattern !== pattern ? ' ·' : ''}</span>
        <button type="button" aria-label="Next pattern" onclick={() => choosePattern(pattern + 1)}>›</button>
      </div>
    </div>
  </div>
{/snippet}

{#snippet tools()}
  <div class="gb-tools-anchor">
    <button class="gb-text-key gb-tools-key" type="button" bind:this={toolsKey} aria-expanded={toolsOpen}
      onclick={() => { toolsOpen = !toolsOpen; }}>Tools</button>
    {#if toolsOpen}
      <div class="gb-tools-popover" role="group" aria-label="Tools">
        {#each panels as panel (panel.id)}
          {#if panel.id !== 'roll' || track?.kind === 'melodic'}
            <button type="button" class="gb-text-key" aria-pressed={sheet === panel.id}
              onclick={() => {
                if (sheet === panel.id) { toolsOpen = false; closePanel(); }
                else {
                  if (panel.id === 'effects') chainTarget = 'voice';
                  void openPanel(panel.id);
                }
              }}>
              {#if panel.icon}<img src={panel.icon} width="16" height="16" alt="" />{/if}{panel.label}
            </button>
          {/if}
        {/each}
      </div>
    {/if}
  </div>
{/snippet}

{#snippet screen()}
  {#if song}
    <div class="gb-screen st-screen cf-screen" id="gb-screen-panel" role="tabpanel" aria-label="GB-1 screen">
      <div class="cf-screen-inner">
        <div class="gb-scr-status">
          <span class="cf-doto cf-doto--13">{pages.find((mode) => mode.id === page)?.label.toUpperCase()} · {track?.name.toUpperCase() ?? 'NO TRACK'}{track && silenced.has(track.id) ? ' · MUTED' : ''}</span>
          <span class="cf-doto cf-doto--13 gb-scr-state" class:is-rec={recording}>{recording ? (playing ? '● REC' : '○ REC') : playing ? '▶ PLAY' : '■ STOP'}</span>
        </div>
        <div class="gb-v5-screen-top">
          {#if readout}
            <div class="gb-scr-active"><span class="cf-doto cf-doto--13">{readout.caption.toUpperCase()}</span><Segments value={readout.value} kind={14} height={phone ? 34 : 46} digits={5} align="left" /></div>
          {:else if page === 'seq'}
            {@const selectedIndex = song.tracks.findIndex((lane) => lane.id === track?.id)}
            {@const first = Math.max(0, Math.min(selectedIndex - 3, song.tracks.length - 7))}
            {@const visible = song.tracks.slice(first, first + 7)}
            <div class="gb-v5-seq">
              <div class="gb-v5-screen-lanes" style:--rows={visible.length || 1}>
                {#each visible as row (row.id)}
                  <button type="button" class="cf-doto cf-doto--13" class:is-dim={row.id !== track?.id} aria-label={`Select ${row.name} from screen`}
                    onclick={() => selectTrack(row.id)}>{phone ? shortName[row.name] ?? row.name.slice(0, 3) : row.name.toUpperCase()}</button>
                {/each}
              </div>
              <div class="gb-dot-grid" style:--rows={visible.length || 1} role="img" aria-label={`Pattern ${pattern + 1}`}>
                <div class="gb-screen-landmarks" aria-hidden="true">{#each [0, 4, 8, 12] as beat (beat)}<i style:left={`${beat * 6.25 + 3.125}%`}></i>{/each}</div>
                {#each visible as row (row.id)}
                  {#each row.patterns[pattern] ?? [] as dot, index (index)}
                    <i class:is-on={!!dot} class:is-now={playhead === index && pattern === heardPattern}
                      class:is-cursor={row.id === track?.id && index === selectedStep} class:is-muted={silenced.has(row.id)}
                      class:is-beat={index % 4 === 0} style:--cf-led={light(toneOf(row))} style:--vel={dot?.velocity ?? 0}></i>
                  {/each}
                {/each}
              </div>
            </div>
          {:else if page === 'mix'}
            <div class="gb-scr-mix">
              {#each song.routing.voices.slice(0, 7) as voice (voice.instrument.id)}
                {@const owner = song.tracks.find((lane) => lane.instrument === voice.instrument.id)}
                {#if owner}
                  <div class="gb-scr-bar" style:--cf-led={light(toneOf(owner))}>
                    <span class="cf-doto cf-doto--13">{owner.name.toUpperCase().slice(0, 4)}</span>
                    <span class="gb-scr-dots" aria-hidden="true">{#each Array(20) as _, i (i)}<i class:is-on={i < (levels[voice.instrument.id] ?? 0) * 20}></i>{/each}</span>
                  </div>
                {/if}
              {/each}
            </div>
          {:else if page === 'song'}
            <div class="gb-song-screen">
              <button type="button" class="gb-text-key" aria-pressed={arrangementMode} onclick={() => setArrangementMode(!arrangementMode)}>Play arrangement</button>
              <span class="cf-doto cf-doto--13">{song.arrangement.length ? `${song.arrangement.length} ROWS` : 'NO ARRANGEMENT'}</span>
              <button type="button" class="gb-text-key" onclick={() => { advancedOpen = true; void openPanel('project'); }}>Edit rows</button>
            </div>
          {:else if page === 'lfo'}
            <div class="st-scr-pending"><span class="cf-badge cf-badge--proposed">LFO proposed</span></div>
          {:else if page === 'fx'}
            <div class="gb-song-screen">
              <button type="button" class="gb-text-key" onclick={() => { chainTarget = 'voice'; void openPanel('effects'); }}>Open track pedalboard</button>
            </div>
          {:else if track}
            <div class="gb-scr-wave" style:color={light(toneOf(track))}>
              <canvas bind:this={scope} aria-label="Instrument output waveform"></canvas>
              {#if page === 'sound' && track.kind === 'melodic' && edits[0]}
                <span class="gb-wave-label"><Segments value={edits[0].segment} kind={14} height={26} digits={5} /></span>
              {/if}
            </div>
          {/if}
        </div>
        {#if edits.length}
          <div class="gb-v5-cells">
            {#each edits as control, index (index)}
              <Control {control} {phone} cell hint={letters[index] ?? ''} active={linkedControl === control.id}
                onChange={(value) => applyControl(control, value)} onActive={(held) => holdControl(control, held)} />
            {/each}
          </div>
        {/if}
      </div>
    </div>
  {/if}
{/snippet}

{#snippet enclosure(panel: typeof panels[number])}
  <section class="cf-encl has-grain gb-enclosure" data-panel={panel.id} aria-label={panel.label} tabindex="-1" bind:this={sheetElement}>
    {#each ['tl', 'tr', 'bl', 'br'] as corner (corner)}<i class={`cf-screw is-${corner}`} aria-hidden="true"></i>{/each}
    <header class="cf-encl-head">
      <strong class="cf-label label-11">{panel.label}</strong>
      <button type="button" class="cf-chip-nav" aria-label="Close panel" onclick={closePanel}><img src={closeIcon} width="16" height="16" alt="" /></button>
    </header>
    {@render panelContent(panel.id)}
  </section>
{/snippet}

{#snippet panelContent(panel: Panel)}
  {#if workspace && song}
    {#if panel === 'instrument'}
      {#if confirming}
        <div class="gb-confirmation" role="group" aria-label="Confirm track edit">
          <span>{confirming === 'delete' ? 'Delete' : 'Replace the machine on'} {song.tracks.find((lane) => lane.id === selectedForConfirm)?.name}?</span>
          <button type="button" class="gb-text-key" onclick={() => void confirmTrackEdit()}>{confirming === 'delete' ? 'Confirm delete' : 'Confirm replace'}</button>
          <button type="button" class="gb-text-key" onclick={() => { confirming = null; }}>Cancel</button>
        </div>
      {/if}
      <InstrumentPanel {workspace} {song} {track} {phone} {picker} busy={graphBusy} bind:scope={instrumentScope}
        onPicker={(value) => { picker = value; confirming = null; }}
        onMachine={(machine, name) => void chooseMachine(machine, name)}
        onRename={(name) => { if (track) submit({ type: 'setTrackName', track: track.id, name }); }} onDelete={deleteTrack}
        onCommand={(command) => { if (command.type === 'replaceTrackMachine') void editGraph(command); else submit(command); }}
        onChange={applyControl} onActive={holdControl} />
    {:else if panel === 'effects'}
      <Pedalboard {workspace} {song} {track} {phone} target={chainTarget} busy={graphBusy} onTarget={(value) => { chainTarget = value; releasePunches(); }}
        onGraph={editGraph} onChange={applyControl} onActive={holdControl} onPunch={punch} {performanceValues} onPerformanceParam={setPerformanceParam} />
    {:else if panel === 'roll'}
      <PianoRoll {track} {pattern} selected={selectedStep} playhead={pattern === heardPattern ? playhead : -1} {octave} {phone}
        onSelect={(index) => { selectedStep = index; }} onPlace={placeNote} onRemove={(index) => updateStep(index, null)}
        onVelocity={setNoteVelocity} onPlay={playPiano} onOctave={(value) => { octave = value; }} />
    {:else if panel === 'mixer'}
      <TrackBay {workspace} {song} {track} {phone} {levels} {muted} {solo} {reduced}
        onSelect={selectTrack} onMute={toggleMute} onSolo={toggleSolo} onAdd={addTrack} onRename={renameTrack} onDelete={deleteTrack}
        onMaster={showMaster} onChange={applyControl} onActive={holdControl} />
      <details class="gb-advanced">
        <summary>Send returns</summary>
        <div class="st-knobs">
          {#each [
            paramControl(workspace, song.routing.returns[0], 'confu.delay', 'time', 'Time', 'ink', 'Return Delay Time'),
            paramControl(workspace, song.routing.returns[0], 'confu.delay', 'feedback', 'Feedback', 'ink', 'Return Feedback'),
            paramControl(workspace, song.routing.returns[1], 'confu.reverb', 'size', 'Room', 'ink', 'Return Room Size'),
            paramControl(workspace, song.routing.returns[1], 'confu.reverb', 'decay', 'Decay', 'ink', 'Return Reverb Decay'),
          ] as control (control.id)}
            <Control {control} {phone} compact onChange={(value) => applyControl(control, value)} onActive={(held) => holdControl(control, held)} />
          {/each}
        </div>
      </details>
    {:else if panel === 'controls'}
      {@render screen()}
      {@render tabs()}
      {@render encoders(edits)}
      <div class="gb-panel-actions">
        <HoldButton label="Fill" pressed={fill} hint="Hold F to play Fill trigs"
          onHold={(pressed, source) => performanceActions.dispatch('fill', source, pressed ? 'press' : 'release')} />
        <button type="button" class="gb-text-key" onclick={copyPattern}>Copy pattern</button>
        <button type="button" class="gb-text-key" disabled={!clipboard} onclick={() => editPattern('paste')}>Paste pattern</button>
        <button type="button" class="gb-text-key" onclick={() => editPattern('clear')}>Clear pattern</button>
      </div>
    {:else}
      <div class="gb-tools">
        <label>Song <select value={wsState?.song?.id ?? ''} onchange={(e) => void switchSong(e.currentTarget.value).catch(report)}>
          {#each library as entry (entry.id)}<option value={entry.id}>{entry.name}</option>{/each}
        </select></label>
        <button type="button" onclick={() => void createSong(`Song ${library.length + 1}`).catch(report)}>New Song</button>
        <button type="button" disabled={!wsState?.canUndo || pendingGraph} onclick={() => void history()}>Undo</button>
        <button type="button" disabled={!wsState?.canRedo || pendingGraph} onclick={() => void history(true)}>Redo</button>
        <button type="button" onclick={() => setTheme(theme === 'studio' ? 'stage' : 'studio')} aria-pressed={theme === 'stage'}>Stage</button>
        <button type="button" onclick={() => { hints = !hints; }} aria-pressed={hints}>Keys</button>
        <button type="button" onclick={newPattern}>Empty pattern</button>
        <output aria-live="polite">{wsState?.saveStatus ?? ''}</output>
      </div>
      <Advanced {workspace} {song} {track} {pattern} index={selectedStep} bind:open={advancedOpen}
        {arrangementMode} onArrangementMode={setArrangementMode} onError={report} />
    {/if}
  {/if}
{/snippet}

{#if song && workspace}
  {@const open = panels.find((panel) => panel.id === sheet)}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (Studio shortcuts run when the instrument has focus.) -->
  <div class="gb gb-studio" class:gb-studio-phone={phone} class:gb-studio-desktop={!phone} class:cf-show-keys={hints} class:is-shift={secondLayer}
    role="application" aria-label="CONFUstudio GB-1" tabindex="0" onkeydown={keyboard} onkeyup={(event) => { if (event.key === 'Shift') shifted = false; }}>
    <div class="gb-studio-grid" data-open={!phone ? sheet ?? undefined : undefined}>
      {#if !phone && open?.id === 'instrument'}{@render enclosure(open)}{/if}
      <div class="gb-device cf-device has-grain">
        {#each [{ corner: 'tl', angle: 18 }, { corner: 'tr', angle: 62 }, { corner: 'bl', angle: 105 }, { corner: 'br', angle: 40 }] as screw (screw.corner)}
          <i class={`cf-screw is-${screw.corner}`} style:--cf-a={`${screw.angle}deg`} aria-hidden="true"></i>
        {/each}
        <header class="gb-head">
          <span class="cf-device-brand"><span class="cf-device-name">CONFUstudio</span><span class="cf-device-model value-11">GB-1</span></span>
          <Speaker message={speakerMessage} pulse={speakerPulse} {reduced} {phone} {theme} disabled={!track}
            onAudition={() => { if (track) void audition(track, track.patterns[pattern]?.[selectedStep]?.row ?? 0).catch(report); }} />
        </header>
        <div class="gb-live-face">
          {@render liveScreen()}
          <div class="gb-live-controls">{@render encoders(liveEdits, 'Performance controls')}</div>
        </div>
        {#if muteTick >= 0}<span class="gb-mute-queued label-11" role="status">Mute or solo queued for next bar</span>{/if}
        <TrackBay {workspace} {song} {track} {phone} {levels} {muted} {solo} {reduced} keysOnly
          onSelect={selectTrack} onTrigger={triggerTrack} onMute={toggleMute} onSolo={toggleSolo} onAdd={addTrack} onRename={renameTrack} onDelete={deleteTrack}
          onMaster={showMaster} onChange={applyControl} onActive={holdControl} />
        {@render trigs()}
        {#if !phone}
          <div class="gb-live-transport" role="group" aria-label="Transport">
            {@render transport()}
            {@render functionKey()}
            {@render tools()}
          </div>
        {/if}
        {#if status || audioStatus}<output class="gb-live-status" aria-live="polite">{status || audioStatus}</output>{/if}
      </div>
      {#if !phone && open && open.id !== 'instrument'}{@render enclosure(open)}{/if}
    </div>

    {#if phone}
      {#if sheet}
        {@const panel = panels.find((item) => item.id === sheet)!}
        <div class="cf-sheet gb-studio-sheet" class:is-full={expanded} role="dialog" aria-modal="false"
          aria-label={panel.label} tabindex="-1" bind:this={sheetElement}>
          <div class="gb-sheet-top">
            <button type="button" class="gb-sheet-handle" aria-label="Change sheet height" aria-expanded={expanded}
              onpointerdown={(event) => {
                if (event.button !== 0) return;
                event.currentTarget.setPointerCapture(event.pointerId);
                sheetDrag = event.clientY;
              }}
              onpointercancel={() => { sheetDrag = null; }}
              onpointerup={(event) => {
                if (sheetDrag === null) return;
                const change = event.clientY - sheetDrag;
                sheetDrag = null;
                if (change < -32) expanded = true;
                else if (change > 32) { if (expanded) expanded = false; else closePanel(); }
                else expanded = !expanded;
              }}
              onclick={(event) => { if (event.detail === 0) expanded = !expanded; }}><i></i></button>
            <header class="gb-sheet-bar">
              <strong class="cf-label label-11">{panel.label}</strong>
              {#if track && (panel.id === 'instrument' || panel.id === 'effects' || panel.id === 'roll')}
                <button type="button" class="cf-chip-nav" aria-label="Previous track" disabled={song.tracks[0]?.id === track.id} onclick={() => shiftTrack(-1)}><img src={previousIcon} width="16" height="16" alt="" /></button>
                <TrackChip {track} {song} />
                <button type="button" class="cf-chip-nav" aria-label="Next track" disabled={song.tracks.at(-1)?.id === track.id} onclick={() => shiftTrack(1)}><img src={nextIcon} width="16" height="16" alt="" /></button>
              {/if}
              <button type="button" class="cf-chip-nav" aria-label="Close panel" onclick={closePanel}><img src={closeIcon} width="16" height="16" alt="" /></button>
            </header>
          </div>
          <div class="gb-sheet-content">{@render panelContent(panel.id)}</div>
        </div>
      {/if}
      <div class="gb-studio-dock" role="group" aria-label="Transport and panels">
        {@render transport()}
        {@render functionKey()}
        {@render tools()}
      </div>
    {/if}

    {#if deleteNotice && wsState?.revision === deleteUndoRevision}
      <div class="gb-delete-toast" role="status">Track deleted <button type="button" class="gb-text-key" onclick={() => void history()}>Undo delete</button></div>
    {/if}
  </div>
{:else}
  <p role="status">{status || 'Loading GB-1…'}</p>
{/if}
