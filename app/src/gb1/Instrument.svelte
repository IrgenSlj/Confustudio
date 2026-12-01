<script lang="ts">
  import { onMount } from 'svelte';
  import { BlocksWorkspace, type WorkspaceState } from '../blocks/workspace';
  import { DocumentCore, type SongDocument, type Step } from '../document';
  import { EngineHost } from '../engine';
  import { descriptor } from '../params';
  import { loadLibrary, newId, rememberSong, lastSongId, type SongEntry } from '../store';
  import Advanced from './Advanced.svelte';
  import Control from './Control.svelte';
  import Segments from './Segments.svelte';
  import Speaker from './Speaker.svelte';
  import { blankStep, cap, controls, light, mixerControl, noteName, paramControl, toneOf, type ControlModel, type Page, type Tone, type Track } from './controls';
  import playIcon from './design/icons/play.svg';
  import stopIcon from './design/icons/stop.svg';
  import recordIcon from './design/icons/record.svg';
  import shiftIcon from './design/icons/shift.svg';

  const pages = [{ id: 'seq', label: 'Seq', alt: 'Ptn−' }, { id: 'sound', label: 'Sound', alt: 'Ptn+' }, { id: 'mix', label: 'Mix', alt: 'New' }] as const;
  const stepKeys = '12345678qwertyui';
  const noteKeys = 'zsxdcvgbhnjm';
  const letters = 'ABCDEFGH';
  const shortName: Record<string, string> = { Kick: 'KIK', Snare: 'SNR', Clap: 'CLP', Hat: 'HAT', Open: 'OPN', Bass: 'BAS', Lead: 'LED' };
  const semitones = ['z', 's', 'x', 'd', 'c', 'v', 'g', 'b', 'h', 'n', 'j', 'm'];
  const seqParam = descriptor('confu.seq').params;
  const patternParam = seqParam.findIndex((p) => p.id === 'pattern');
  const songModeParam = seqParam.findIndex((p) => p.id === 'song');
  const muteParam = seqParam.findIndex((p) => p.id === 'mute');
  let workspace = $state.raw<BlocksWorkspace | null>(null);
  let host: EngineHost | null = null;
  let opening: Promise<EngineHost> | null = null;
  let disposed = false;
  let snapshotFrame = 0;
  let heldControl: string | null = null;
  let readoutTimer: ReturnType<typeof setTimeout> | undefined;
  let raf = 0;
  let scope = $state<HTMLCanvasElement>();
  let reduced = $state(false);
  let speakerPulse = $state(0);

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
  let levels = $state.raw<Record<number, number>>({});
  let readout = $state<{ id: string; caption: string; value: string } | null>(null);

  const track = $derived(song?.tracks.find((lane) => lane.id === selectedTrack) ?? song?.tracks[0]);
  const lane = $derived(track?.patterns[pattern] ?? []);
  const step = $derived(lane[selectedStep]);
  const secondLayer = $derived(func || shifted);
  const edits = $derived(workspace && song && track ? controls(workspace, song, page, track, pattern, selectedStep) : []);
  const masterId = $derived(song?.routing.master.at(-1)?.id ?? song?.routing.limiter);
  const kickLane = $derived(song?.tracks.find((lane) => lane.kind === 'drum' && lane.note === 0)?.id);
  const strips = $derived.by(() => {
    if (!workspace || !song) return [];
    const ws = workspace;
    const doc = song;
    const voices = doc.routing.voices.slice(0, 3).map((voice) => {
      const tracks = doc.tracks.filter((track) => track.instrument === voice.instrument.id);
      const tone = tracks[0] ? toneOf(tracks[0], doc) : 'ink';
      const name = tone === 'drums' ? 'Drums' : tracks[0]?.name ?? voice.instrument.module;
      return { id: voice.instrument.id, tracks, tone, name, control: mixerControl(ws, doc, voice.channel, 'gain', name, tone, name + ' Fader') };
    });
    return [...voices, {
      id: doc.routing.limiter, tracks: [] as Track[], tone: 'ink' as Tone, name: 'Master',
      control: paramControl(ws, doc.routing.limiter, 'confu.master', 'gain', 'Master', 'ink', 'Master Fader'),
    }];
  });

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
      const current = [...edits, ...strips.map((strip) => strip.control)].find((item) => item.id === readout?.id);
      if (current && readout?.value !== current.segment) readout = { id: current.id, caption: current.label, value: current.segment };
    });
  }

  function report(error: unknown) {
    status = error instanceof Error ? error.message : String(error);
  }

  onMount(() => {
    const mobile = matchMedia('(max-width: 1179px)');
    const motion = matchMedia('(prefers-reduced-motion: reduce)');
    const size = () => { phone = mobile.matches; };
    const reduce = () => { reduced = motion.matches; };
    const release = () => { shifted = false; };
    const visibility = () => { if (document.visibilityState === 'hidden') void workspace?.flush(); };
    size();
    reduce();
    mobile.addEventListener('change', size);
    motion.addEventListener('change', reduce);
    window.addEventListener('blur', release);
    document.addEventListener('visibilitychange', visibility);
    try { setTheme(localStorage.getItem('confu.gb1.theme') === 'stage' ? 'stage' : 'studio'); } catch { setTheme('studio'); }
    void initialize().catch(report);
    raf = requestAnimationFrame(draw);
    return () => {
      disposed = true;
      cancelAnimationFrame(raf);
      cancelAnimationFrame(snapshotFrame);
      clearTimeout(readoutTimer);
      mobile.removeEventListener('change', size);
      motion.removeEventListener('change', reduce);
      window.removeEventListener('blur', release);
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
    if (kickLane !== undefined) taps.push({ block: kickLane, noteOns: true });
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
        audio.readOutputTelemetry();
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
    if (!workspace || starting) return;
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
      const column = isPlaying ? Math.floor(sample.position / 240) % 16 : -1;
      if (!isPlaying && playing) {
        heardPattern = pattern;
        pendingPatternTick = -1;
      } else if (pendingPatternTick >= 0 && sample.position >= pendingPatternTick) {
        heardPattern = pattern;
        pendingPatternTick = -1;
      }
      if (isPlaying && arrangementMode && song?.arrangement.length) {
        const bars = song.arrangement.reduce((total, row) => total + row.bars, 0);
        let bar = Math.floor(sample.position / 3840) % bars;
        for (const row of song.arrangement) {
          if (bar < row.bars) { heardPattern = row.pattern; break; }
          bar -= row.bars;
        }
      }
      if (column !== playhead) playhead = column;
      if (playing !== isPlaying) playing = isPlaying;
      if (sample.signals.length) {
        const next: Record<number, number> = {};
        for (const signal of sample.signals) next[signal.block] = Math.round(Math.max(0, Math.min(1, (20 * Math.log10(Math.max(0.00001, signal.rms)) + 48) / 48)) * 20) / 20;
        if (Object.entries(next).some(([id, value]) => levels[Number(id)] !== value)) levels = next;
        const wave = sample.signals.find((signal) => signal.block === track?.instrument)?.scope;
        if (scope && wave) drawScope(wave);
      }
      if (kickLane !== undefined && sample.noteOns.includes(kickLane)) speakerPulse++;
    }
    raf = requestAnimationFrame(draw);
  }

  function drawScope(wave: Float32Array) {
    if (!scope) return;
    const context = scope.getContext('2d');
    if (!context) return;
    const width = scope.clientWidth, height = scope.clientHeight, dpr = devicePixelRatio;
    if (scope.width !== Math.round(width * dpr) || scope.height !== Math.round(height * dpr)) {
      scope.width = Math.round(width * dpr);
      scope.height = Math.round(height * dpr);
    }
    context.setTransform(dpr, 0, 0, dpr, 0, 0);
    context.clearRect(0, 0, width, height);
    context.fillStyle = getComputedStyle(scope).color;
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

  let roomDrag: { pointer: number; y: number; value: number } | null = null;
  function setRoom(normal: number) {
    if (!workspace || !song) return;
    applyControl(paramControl(workspace, song.routing.returns[1], 'confu.reverb', 'size', 'Room', 'ink'), normal);
  }

  function startRoomDrag(event: PointerEvent, value: number) {
    if (event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    roomDrag = { pointer: event.pointerId, y: event.clientY, value };
  }

  function moveRoomDrag(event: PointerEvent) {
    if (!roomDrag || roomDrag.pointer !== event.pointerId) return;
    setRoom(Math.max(0, Math.min(1, roomDrag.value + (roomDrag.y - event.clientY) / 200)));
  }

  function roomKey(event: KeyboardEvent, value: number) {
    const delta = event.key === 'ArrowUp' || event.key === 'ArrowRight' ? 0.02
      : event.key === 'ArrowDown' || event.key === 'ArrowLeft' ? -0.02 : 0;
    if (!delta) return;
    event.preventDefault();
    event.stopPropagation();
    setRoom(Math.max(0, Math.min(1, value + delta)));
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

  function select(lane: Track) {
    if (secondLayer) {
      toggleMute([lane]);
      func = false;
    } else selectedTrack = lane.id;
  }

  function toggleMute(tracks: Track[]) {
    const next = new Set(muted);
    const turningOn = tracks.some((track) => !next.has(track.id));
    for (const lane of tracks) {
      if (turningOn) next.add(lane.id);
      else next.delete(lane.id);
    }
    muted = next;
    applyMute();
  }

  function applyMute() {
    for (const lane of song?.tracks ?? []) {
      const slot = host?.slot(lane.id);
      if (slot !== undefined) host?.setParam(slot, muteParam, muted.has(lane.id) ? 1 : 0);
    }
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
    if (renderPlaying) pendingPatternTick = (Math.floor(lastPosition / 3840) + 1) * 3840;
    else heardPattern = pattern;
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

  function changePage(next: Page) {
    if (secondLayer && phone) {
      if (next === 'mix') newPattern();
      else choosePattern(pattern + (next === 'seq' ? -1 : 1));
      func = false;
    } else page = next;
  }

  function holdControl(control: ControlModel, held: boolean) {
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
      activity(control, heldControl === control.id);
      changed();
    } catch (error) { report(error); }
  }

  async function playNote(index: number) {
    if (!track) return;
    const lane = track;
    const row = lane.kind === 'melodic' ? Math.max(0, Math.min(lane.rows.length - 1, index + octave * 7)) : 0;
    const pitch = lane.kind === 'melodic' ? lane.root + (lane.rows[row] ?? 0) / 12 : lane.note / 12;
    if (lane.kind === 'melodic' || recording) {
      const target = recording && playing ? Math.max(0, playhead) : selectedStep;
      updateStep(target, { ...(lane.patterns[pattern]?.[target] ?? blankStep()), ...(lane.kind === 'melodic' ? { row } : {}) });
    }
    const audio = await startAudio();
    const slot = audio.slot(lane.instrument);
    if (slot !== undefined) {
      audio.note(slot, true, pitch);
      if (lane.kind === 'melodic') setTimeout(() => { if (host === audio) audio.note(slot, false, pitch); }, 160);
    }
  }

  function keyboard(event: KeyboardEvent) {
    if (!workspace || event.altKey || event.target instanceof HTMLSelectElement || event.target instanceof HTMLInputElement) return;
    const key = event.key.toLowerCase();
    if ((event.ctrlKey || event.metaKey) && key === 'z') {
      event.preventDefault();
      void (event.shiftKey ? workspace.redo() : workspace.undo()).catch(report);
      return;
    }
    if (event.ctrlKey || event.metaKey) return;
    if (key === 'shift') { shifted = true; return; }
    if (event.repeat) return;
    if (key === '?') { hints = !hints; return; }
    if (key === 'escape') { hints = false; func = false; return; }
    if (key === ' ' && !(event.target instanceof HTMLButtonElement)) { event.preventDefault(); void togglePlay().catch(report); return; }
    if (key === 'tab' && event.target === event.currentTarget && !event.shiftKey) {
      event.preventDefault();
      page = pages[(pages.findIndex((item) => item.id === page) + 1) % pages.length]!.id;
      return;
    }
    if (event.shiftKey && key === 'r') { recording = !recording; return; }
    if (event.shiftKey && key === 'm' && track) { toggleMute([track]); return; }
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
      const index = song.tracks.findIndex((lane) => lane.id === track?.id);
      selectedTrack = song.tracks[Math.max(0, Math.min(song.tracks.length - 1, index + (key === 'arrowup' ? -1 : 1)))]?.id ?? null;
      return;
    }
    if (key.length === 1 && track?.kind === 'drum' && 'zxcvb'.includes(key)) {
      const lane = song?.tracks.find((lane) => lane.kind === 'drum' && lane.note === 'zxcvb'.indexOf(key));
      if (lane) {
        selectedTrack = lane.id;
        void startAudio().then((audio) => {
          const slot = audio.slot(lane.instrument);
          if (slot !== undefined && lane.kind === 'drum') audio.note(slot, true, lane.note / 12);
        }).catch(report);
      }
    } else if (key.length === 1 && noteKeys.includes(key)) {
      void playNote(semitones.indexOf(key)).catch(report);
    }
  }

  async function createSong(name: string) {
    if (!workspace) return;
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
    await workspace.open(entry);
    rememberSong(id);
    resetTransport();
  }

  function resetTransport() {
    pattern = 0;
    arrangementMode = false;
    heardPattern = 0;
    pendingPatternTick = -1;
    playhead = -1;
    playing = false;
    renderPlaying = false;
    muted = new Set();
    selectedStep = 0;
    levels = {};
    refresh();
  }
</script>

{#snippet keyButton(label: string, action: () => void, options: { icon?: string; text?: string; round?: boolean; lit?: boolean; accent?: boolean; large?: boolean; hint?: string; accessible?: string } = {})}
  <div class="cf-button-wrap">
    <button type="button" class={`cf-button cf-button--${options.round ? 'round' : 'square'} cf-button--${options.large ? 'lg' : 'md'} cf-cap--${options.round ? 'ink' : 'milk'}`}
      class:is-lit={options.lit} aria-label={options.accessible ?? label} aria-pressed={options.lit === undefined ? undefined : options.lit}
      style:--cf-cap={options.round ? 'var(--ink-900)' : 'var(--milk-100)'}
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

{#snippet tabs()}
  <div class="cf-tabs" role="group" aria-label="Pages">
    {#each pages as option (option.id)}
      <div class="cf-button-wrap">
        <button type="button" class="cf-button cf-button--square cf-button--md cf-cap--milk cf-tab" class:is-lit={option.id === page}
          style:--cf-cap="var(--milk-100)" style:--cf-led="var(--led)"
          aria-pressed={option.id === page} aria-label={secondLayer && phone ? option.alt : option.label} onclick={() => changePage(option.id)}>
          <span class="cf-button-led" aria-hidden="true"></span>
          {#if option.id === page}<kbd class="cf-keyhint value-11" aria-hidden="true">Tab</kbd>{/if}
        </button>
        <span class="cf-legend2" aria-hidden="true">
          <span class="label-11 cf-label cf-legend">{option.label}</span>
          {#if phone}<span class="label-11 cf-label cf-legend-alt">{option.alt}</span>{/if}
        </span>
      </div>
    {/each}
  </div>
{/snippet}

{#snippet encoders()}
  <div class="gb-encoders" role="group" aria-label="Encoders A to H">
    {#each edits as control, index (`${page}-${index}-${track?.id}`)}
      <Control {control} {phone} hint={letters[index] ?? ''} active={readout?.id === control.id}
        onChange={(value) => applyControl(control, value)} onActive={(held) => holdControl(control, held)} />
    {/each}
  </div>
{/snippet}

{#snippet lanes()}
  {#if song}
    <div class="gb-lanes" role="group" aria-label="Tracks">
      {#each song.tracks as lane (lane.id)}
        {@const tone = toneOf(lane, song)}
        <div class="cf-tkey-wrap" class:is-muted={muted.has(lane.id)} style:--cf-cap={cap(tone)} style:--cf-led={light(tone)}>
          <button type="button" class="cf-tkey" class:is-selected={lane.id === track?.id} class:is-active={lane.instrument === track?.instrument}
            aria-label={lane.name + (muted.has(lane.id) ? ', muted' : '')} aria-pressed={lane.id === track?.id}
            onclick={() => select(lane)} ondblclick={() => toggleMute([lane])}>
            <span class="cf-tkey-led" aria-hidden="true"></span><span class="cf-tkey-fog" aria-hidden="true"></span>
          </button>
          <span class="label-11 cf-label cf-legend" aria-hidden="true">{lane.name}</span>
        </div>
      {/each}
    </div>
  {/if}
{/snippet}

{#snippet trigs()}
  {#if song && track}
    {@const tone = toneOf(track, song)}
    {@const room = song.params[song.routing.returns[1]]?.size ?? 0.7}
    {@const decay = song.params[song.routing.returns[1]]?.decay ?? 2.5}
    <div class={`gb-well ${phone ? '' : 'gb-well--row'}`} class:is-muted={muted.has(track.id)} style:--room={room}>
      <div class="gb-room" aria-hidden="true">
        {#each Array(Math.round(room * 5)) as _, index (index)}
          <div class="gb-frame" style:inset={`${index * 4}px`} style:opacity={Math.max(0.12, (1 - index * 0.17) * Math.min(1, decay / 2))}></div>
        {/each}
      </div>
      <div class="gb-keys" role="group" aria-label={track.name + ' steps'}>
        {#each lane as trig, index (index)}
          <div class="gb-keycell" style:transform={index % 2 ? `translateX(${song.swing * (phone ? 4 : 7)}px)` : undefined}>
            <button type="button" class="cf-step" class:is-on={!!trig} class:is-accent={!!trig?.accent} class:is-selected={index === selectedStep}
              class:is-now={playing && pattern === heardPattern && playhead === index} class:is-beat={index % 4 === 0} class:is-end={index === 15}
              style:--vel={trig?.velocity ?? 0.8} style:--cf-cap={cap(tone)} style:--cf-led={light(tone)} style:--cf-text={tone === 'lead' ? 'var(--ink-900)' : 'var(--milk-50)'}
              aria-pressed={!!trig} aria-label={`Step ${index + 1}${trig ? `, on, velocity ${Math.round(trig.velocity * 100)}%${trig.accent ? ', accent' : ''}` : ', off'}`}
              onpointerdown={(event) => startStep(event, index)} onpointermove={moveStep} onpointercancel={() => { drag = null; }} onclick={(event) => clickStep(event, index)}>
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
      <div role="slider" class="gb-room-handle" tabindex="0" aria-label="Room edge"
        aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(room * 100)}
        onpointerdown={(event) => startRoomDrag(event, room)} onpointermove={moveRoomDrag}
        onpointerup={() => { roomDrag = null; }} onpointercancel={() => { roomDrag = null; }}
        onkeydown={(event) => roomKey(event, room)}></div>
    </div>
  {/if}
{/snippet}

{#snippet faders()}
  <div class="gb-faders" role="group" aria-label="Mixer">
    {#each strips as strip (strip.id)}
      {@const isMuted = strip.tracks.length > 0 && strip.tracks.every((track) => muted.has(track.id))}
      <div class="gb-strip" class:gb-strip--master={strip.tone === 'ink'} class:is-muted={isMuted} style:--cf-led={light(strip.tone)}>
        <Control control={strip.control} {phone} fader active={readout?.id === strip.control.id}
          onChange={(value) => applyControl(strip.control, value)} onActive={(held) => holdControl(strip.control, held)} />
        {#if strip.tracks.length}
          <button type="button" class="cf-button cf-button--square cf-button--sm cf-cap--milk" class:is-lit={isMuted}
            style:--cf-cap="var(--milk-100)" style:--cf-led="var(--accent-led)" aria-pressed={isMuted} aria-label={'Mute ' + strip.name}
            onclick={() => toggleMute(strip.tracks)}>M</button>
          <div class="gb-fog" aria-hidden="true"></div>
        {:else}
          <div class="cf-meter" style:--cf-meter-len={phone ? '176px' : '196px'}>
            <div class="cf-meter-housing gb-meter" role="meter" aria-label="Output level"
              aria-valuemin={0} aria-valuemax={1} aria-valuenow={levels[masterId ?? -1] ?? 0}>
              {#each Array(14) as _, i (i)}
                <i class:is-on={(levels[masterId ?? -1] ?? 0) * 14 >= 14 - i} class:is-hot={i < 3}></i>
              {/each}
            </div>
          </div>
        {/if}
      </div>
    {/each}
  </div>
{/snippet}

{#snippet screen()}
  {#if song}
    <div class="gb-screen cf-screen" aria-label="Screen">
      <div class="cf-screen-inner">
        <div class="gb-scr-status">
          <span class="cf-doto cf-doto--13">{page.toUpperCase()} · {track?.name.toUpperCase() ?? 'NO TRACK'}{track && muted.has(track.id) ? ' · MUTED' : ''}</span>
          <span class="cf-doto cf-doto--13 gb-scr-state" class:is-rec={recording}>{recording ? (playing ? '● REC' : '○ REC') : playing ? '▶ PLAY' : '■ STOP'}</span>
        </div>
        <div class="gb-scr-top">
          {#if readout}
            <div class="gb-scr-active"><span class="cf-doto cf-doto--13">{readout.caption.toUpperCase().slice(0, 5)}</span><Segments value={readout.value} kind={14} height={phone ? 34 : 46} digits={5} align="left" /></div>
          {:else}
            <div class="gb-scr-bpm"><Segments value={song.tempo.toFixed(1)} height={phone ? 49 : 72} digits={4} /><span class="cf-doto cf-doto--13">BPM</span></div>
          {/if}
          <div class="gb-scr-side">
            <div class="gb-scr-pair"><span class="cf-doto cf-doto--13 is-dim">PTN</span><Segments value={`A${String(pattern + 1).padStart(2, '0')}`} kind={14} height={phone ? 22 : 30} /></div>
            <div class="gb-scr-pair"><span class="cf-doto cf-doto--13 is-dim">STP</span><Segments value={String((playing && playhead >= 0 ? playhead : selectedStep) + 1).padStart(2, '0')} height={phone ? 22 : 30} digits={2} /></div>
          </div>
        </div>
        {#if page === 'seq'}
          <div class="gb-scr-seq">
            <div class="gb-scr-lanes" aria-hidden="true">
              {#each song.tracks as row (row.id)}
                <span class="cf-doto cf-doto--13 gb-scr-lane" class:is-dim={row.id !== track?.id}>{phone ? shortName[row.name] ?? row.name.slice(0, 3) : row.name.toUpperCase()}</span>
              {/each}
            </div>
            <div class="gb-scr-grid gb-dot-grid" style:--rows={song.tracks.length || 1} role="img" aria-label={`Pattern ${pattern + 1}`}>
              {#each song.tracks as row (row.id)}
                {#each row.patterns[pattern] ?? [] as dot, index (index)}
                  <i class:is-on={!!dot} class:is-now={playhead === index && pattern === heardPattern} class:is-cursor={row.id === track?.id && index === selectedStep}
                    class:is-muted={muted.has(row.id)} class:is-beat={index % 4 === 0} class:is-end={index === 15} style:--cf-led={light(toneOf(row, song))} style:--vel={dot?.velocity ?? 0}></i>
                {/each}
              {/each}
            </div>
            <div class="gb-scr-stepinfo">
              <span class="cf-doto cf-doto--13">{track?.name.toUpperCase() ?? ''}</span>
              <span class="cf-doto cf-doto--13 is-dim">STEP {selectedStep + 1}</span>
              <span class="cf-doto cf-doto--13" class:is-dim={!step}>{step ? `${track?.kind === 'melodic' ? noteName(track, step.row ?? 0) : 'ON'} ${Math.round(step.velocity * 100)}${step.accent ? ' ACC' : ''}` : 'OFF'}</span>
            </div>
          </div>
        {:else}
          <div class="gb-scr-params">
            {#if page === 'mix'}
              <div class="gb-scr-mix">
                {#each strips.filter((strip) => strip.tracks.length) as strip (strip.id)}
                  <div class="gb-scr-bar" style:--cf-led={light(strip.tone)} class:is-muted={strip.tracks.every((lane) => muted.has(lane.id))}>
                    <span class="cf-doto cf-doto--13">{strip.name.toUpperCase().slice(0, phone ? 1 : 5)}</span>
                    <span class="gb-scr-dots" aria-hidden="true">{#each Array(phone ? 14 : 22) as _, i (i)}<i class:is-set={i < strip.control.normal * (phone ? 14 : 22)} class:is-on={i < (levels[strip.id] ?? 0) * (phone ? 14 : 22)}></i>{/each}</span>
                  </div>
                {/each}
              </div>
            {:else if track?.kind === 'melodic'}
              <div class="gb-scr-wave" style:color={light(toneOf(track, song))}><canvas bind:this={scope} aria-label="Instrument output waveform"></canvas></div>
            {:else}
              <div class="gb-scr-voice">
                {#each song.tracks.filter((t) => t.kind === 'drum') as drum (drum.id)}
                  <span class="cf-doto cf-doto--13" class:is-dim={drum.id !== track?.id}>{drum.name.toUpperCase()}</span>
                {/each}
              </div>
            {/if}
            <div class="gb-scr-cells">
              {#each edits as control, index (index)}
                <div class="cf-param" class:is-active={readout?.id === control.id} style:--cf-led={control.light}>
                  <span class="cf-doto cf-doto--13 is-dim">{letters[index]} {control.label.toUpperCase()}</span>
                  <Segments value={control.segment} kind={14} height={phone ? 14 : 20} align="left" />
                  <div class="cf-parameter-bar" aria-hidden="true"><i style:width={`${control.normal * 100}%`}></i></div>
                </div>
              {/each}
            </div>
          </div>
        {/if}
      </div>
    </div>
  {/if}
{/snippet}

{#if song}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (The instrument has its own focused keyboard map; child controls remain native.) -->
  <div class={`gb gb--${phone ? 'phone' : 'desktop'} gb-page--${page}`} class:cf-show-keys={hints} class:is-shift={secondLayer}
    role="application" aria-label="CONFUstudio GB-1" tabindex="0" onkeydown={keyboard} onkeyup={(event) => { if (event.key === 'Shift') shifted = false; }}>
    <div class="gb-device cf-device has-grain">
      {#each [{ corner: 'tl', angle: 18 }, { corner: 'tr', angle: 62 }, { corner: 'bl', angle: 105 }, { corner: 'br', angle: 40 }] as screw (screw.corner)}
        <i class={`cf-screw is-${screw.corner}`} style:--cf-a={`${screw.angle}deg`} aria-hidden="true"></i>
      {/each}
      <div class="gb-head">
        <span class="cf-device-brand"><span class="cf-device-name">CONFUstudio</span><span class="cf-device-model value-11">GB-1</span></span>
        <span class="gb-head-right"><i class="cf-led" class:is-on={playing} style:--cf-led="var(--track-drums-led)" aria-hidden="true"></i><Speaker message={readout?.caption.toUpperCase() ?? (recording ? 'REC' : playing ? 'PLAY' : page.toUpperCase())} pulse={speakerPulse} {reduced} /></span>
      </div>
      {#if phone}
        {@render screen()}
        {@render encoders()}
        <div class="gb-row--lanes">{@render lanes()}</div>
        {#if page === 'mix'}{@render faders()}{:else}{@render trigs()}{/if}
        <div class="gb-row gb-row--transport">
          {@render transport()}
          {@render tabs()}
          {@render functionKey()}
        </div>
      {:else}
        <div class="gb-top">
          <div class="gb-transport">
            {@render transport()}
            {@render functionKey()}
          </div>
          {@render screen()}
          {@render encoders()}
          {@render faders()}
        </div>
        <div class="gb-mid">
          {@render tabs()}
          <div class="gb-util">
            {@render keyButton('Oct', () => { octave = Math.max(-2, octave - 1); }, { text: '−', accessible: 'Octave down', hint: '−' })}
            {@render keyButton(' ', () => { octave = Math.min(2, octave + 1); }, { text: '+', accessible: 'Octave up', hint: '=' })}
            {@render keyButton('Ptn', () => choosePattern(pattern - 1), { text: '‹', accessible: 'Previous pattern', hint: '[' })}
            {@render keyButton(' ', () => choosePattern(pattern + 1), { text: '›', accessible: 'Next pattern', hint: ']' })}
            {@render keyButton('New', newPattern, { text: '+', accessible: 'Empty pattern' })}
            {@render keyButton('Mute', () => { if (track) toggleMute([track]); }, { text: 'M', accent: true, lit: !!track && muted.has(track.id), hint: '⇧M' })}
          </div>
          {@render lanes()}
        </div>
        {@render trigs()}
      {/if}
    </div>
  </div>
  <div class="gb-tools">
    <label>Song <select value={wsState?.song?.id ?? ''} onchange={(e) => void switchSong(e.currentTarget.value).catch(report)}>
      {#each library as entry (entry.id)}<option value={entry.id}>{entry.name}</option>{/each}
    </select></label>
    <button type="button" onclick={() => void createSong(`Song ${library.length + 1}`).catch(report)}>New Song</button>
    <button type="button" disabled={!wsState?.canUndo} onclick={() => void workspace?.undo().catch(report)}>Undo</button>
    <button type="button" disabled={!wsState?.canRedo} onclick={() => void workspace?.redo().catch(report)}>Redo</button>
    <button type="button" onclick={() => setTheme(theme === 'studio' ? 'stage' : 'studio')} aria-pressed={theme === 'stage'}>Stage</button>
    <button type="button" onclick={() => { hints = !hints; }} aria-pressed={hints}>Keys</button>
    <a href="./classic.html">Classic</a>
    <output aria-live="polite">{status || audioStatus || wsState?.saveStatus || ''}</output>
  </div>
  {#if workspace}
    <Advanced {workspace} {song} {track} {pattern} index={selectedStep} applying={playing || starting}
      {arrangementMode} onArrangementMode={setArrangementMode} onError={report} />
  {/if}
{:else}
  <p role="status">{status || 'Loading GB-1…'}</p>
{/if}
