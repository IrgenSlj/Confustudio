<script lang="ts">
  import TrackColour from './TrackColour.svelte';
  import type { Snippet } from 'svelte';
  import PresetBar from './PresetBar.svelte';
  import { presetLibrary } from './preset-library.svelte';
  import { presetFile, readPresets } from '../presets';
  import { newId } from '../store';
  import { resolveAsset } from '../sample-assets';
  import Control from './Control.svelte';
  import type { KnobCap } from './knob-library';
  import SectionGrip from './SectionGrip.svelte';
  import { moved, ordered, readOrder, saveOrder } from './section-order';
  import { controls, paramControl, withLive as liveOf, light, toneOf, type ControlModel, type Track } from './controls';
  import { descriptor } from '../params';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { DocumentCommand, SongDocument, TrackMachine } from '../document';
  import drumIcon from './design/icons/drum.svg';
  import sampleIcon from './design/icons/sample.svg';
  import midiIcon from './design/icons/midi.svg';
  import sendIcon from './design/icons/return.svg';
  import importIcon from './design/icons/import.svg';
  import { FACE_ART } from './face-art';
  import { trackFile } from '../track-file';

  let { workspace, song, track, phone, picker, busy, onPicker, onMachine, onImport, onRename, onColour, onDelete, confirmingDelete, onConfirmDelete, onCancelDelete, onSample, onAuditionSample, onCommand, onChange, onActive, face, sourceCaps = [], live = {}, scope = $bindable() }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    phone: boolean;
    picker: 'add' | 'replace' | null;
    busy: boolean;
    onPicker: (next: 'add' | 'replace' | null) => void;
    onMachine: (machine: TrackMachine, name: string, module?: string) => void;
    /** A track file chosen on the picker's Import tile. */
    onImport: (file: File) => void;
    onRename: (name: string) => void;
    onColour: (colour: string | null) => void;
    onDelete: () => void;
    confirmingDelete: boolean;
    onConfirmDelete: () => void;
    onCancelDelete: () => void;
    onSample: (file: File) => void;
    onAuditionSample: () => void;
    face?: Snippet | undefined;
    onCommand: (command: DocumentCommand) => void;
    onChange: (control: ControlModel, value: number | null, group: 'sound' | 'filter' | 'amp') => void;
    onActive: (control: ControlModel, held: boolean, group: 'sound' | 'filter' | 'amp') => void;
    sourceCaps?: (KnobCap | undefined)[];
    scope?: HTMLCanvasElement | undefined;
    /** Automated params' live positions by control id. */
    live?: Record<string, number> | undefined;
  } = $props();
  const instrumentValues = $derived.by(() => {
    void song;
    return voice ? workspace.parameters(voice.instrument.id) : [];
  });
  let presetNotice = $state('');
  function exportPresets() {
    const blob = new Blob([JSON.stringify(presetFile(presetLibrary.user), null, 2)], { type: 'application/json' });
    const link = Object.assign(document.createElement('a'), { href: URL.createObjectURL(blob), download: 'CONFUstudio-presets.json' });
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    presetNotice = `${presetLibrary.user.length} preset${presetLibrary.user.length === 1 ? '' : 's'} exported`;
  }
  async function importPresets(file: File | undefined) {
    if (!file) return;
    let incoming: ReturnType<typeof readPresets> = [];
    try { incoming = readPresets(JSON.parse(await file.text())); } catch { incoming = []; }
    for (const preset of incoming) await presetLibrary.save({ ...preset, id: newId() });
    presetNotice = incoming.length ? `${incoming.length} preset${incoming.length === 1 ? '' : 's'} imported` : 'No presets in that file';
  }
  const withLive = (list: ControlModel[]) => list.map(liveOf(live));

  /** The picker's Kick – Clap tile opens the five drum voices. */
  let drumChoice = $state(false);
  let importInput = $state<HTMLInputElement>();
  $effect(() => { if (!picker) drumChoice = false; });
  function exportTrack() {
    if (!track) return;
    const file = trackFile(song, track.id);
    if (!file) return;
    const blob = new Blob([JSON.stringify(file, null, 2)], { type: 'application/json' });
    const link = Object.assign(document.createElement('a'), { href: URL.createObjectURL(blob), download: `${track.name.replace(/[^\w-]+/g, '_') || 'track'}.confutrack.json` });
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
  }

  const sample = $derived(song.samples?.find((ref) => ref.block === track?.instrument));
  let sampleMissing = $state(false);
  let sampleInput = $state<HTMLInputElement>();
  $effect(() => {
    const current = sample;
    sampleMissing = false;
    if (!current) return;
    let active = true;
    void resolveAsset(current.hash, current.bytes).then(
      (asset) => { if (active) sampleMissing = !asset; },
      () => { if (active) sampleMissing = true; },
    );
    return () => { active = false; };
  });

  const drumNames = ['Kick', 'Snare', 'Hat', 'Open', 'Clap'];
  const voice = $derived(song.routing.voices.find((candidate) => candidate.instrument.id === track?.instrument));
  const shared = $derived(!!track && song.tracks.filter((candidate) => candidate.instrument === track?.instrument).length > 1);
  const source = $derived(withLive(track ? controls(workspace, song, 'sound', track, 0, 0) : []));
  const filter = $derived(withLive(track?.kind === 'melodic' ? controls(workspace, song, 'filter', track, 0, 0) : []));
  const amp = $derived(withLive(track?.kind === 'melodic' ? controls(workspace, song, 'amp', track, 0, 0) : []));
  /** Glide sits with the envelope on the panel only (the screen's banks stay as they are). */
  const glide = $derived(withLive(track?.kind === 'melodic' && voice && descriptor(voice.instrument.module).params.some((p) => p.id === 'glide')
    ? [paramControl(workspace, voice.instrument.id, voice.instrument.module, 'glide', 'Glide', toneOf(track))] : []));
  const synth: TrackMachine = { kind: 'melodic', root: -1, rows: Array.from({ length: 25 }, (_, i) => i), gate: 0.75 };
  /** A bass line an octave lower; a note longer than its step slides into the next. */
  const acid: TrackMachine = { kind: 'melodic', root: -2, rows: Array.from({ length: 25 }, (_, i) => i), gate: 0.5 };

  type Knob = { control: ControlModel; group: 'sound' | 'filter' | 'amp'; skin?: KnobCap | undefined };
  const isVolume = (control: ControlModel) => control.id.endsWith(':level');
  /** A synth's sections, four knobs to a row with no gaps: glide plays with
   * the oscillator's pitch, volume closes the amp. Drums keep their source. */
  const synthLayout = $derived(track?.kind === 'melodic' && amp.length > 0);
  const sourceKnobs = $derived<Knob[]>([
    ...source.flatMap((control, index) => synthLayout && isVolume(control) ? [] : [{ control, group: 'sound' as const, skin: sourceCaps[index] }]),
    ...(synthLayout ? glide.map((control) => ({ control, group: 'amp' as const })) : []),
  ]);
  const ampKnobs = $derived<Knob[]>([
    ...amp.filter((control) => !control.disabled && !isVolume(control)).map((control) => ({ control, group: 'amp' as const })),
    ...(synthLayout ? source.filter(isVolume).map((control) => ({ control, group: 'sound' as const })) : glide.map((control) => ({ control, group: 'amp' as const }))),
  ]);
  /** Sound sections in the player's order (a view preference per design). */
  const orderScope = $derived(voice?.instrument.module ?? '');
  let order = $state<string[]>([]);
  $effect(() => { order = readOrder(orderScope); });
  const sectionNames = $derived(['source', ...(filter.length ? ['filter'] : []), ...(amp.length ? ['amp'] : [])]);
  const sections = $derived(ordered(sectionNames, (name) => name, order));
  function moveSection(from: number, to: number) {
    order = moved(sections, from, to);
    saveOrder(orderScope, order);
  }

  function reset() {
    if (!voice) return;
    const block = voice.instrument.id;
    const ids = descriptor(voice.instrument.module).params.map((param) => param.id).filter((id) => id in (song.params[block] ?? {}));
    onCommand({ type: 'batch', commands: ids.map((param) => ({ type: 'setParam', block, param, value: null })) });
  }
</script>

{#snippet knobs(list: Knob[])}
  <div class="st-knobs">
    {#each list as { control, group, skin } (control.id)}
      <Control {control} {phone} compact {skin} onChange={(value) => onChange(control, value, group)} onActive={(held) => onActive(control, held, group)} />
    {/each}
  </div>
{/snippet}

{#snippet heading(label: string, grip?: { name: string; index: number })}
  <div class="cf-section-head"><span class="cf-label label-11">{label}</span><span class="cf-section-rule" aria-hidden="true"></span>
    {#if grip && sections.length > 1}<SectionGrip name={grip.name} index={grip.index} count={sections.length} onMove={moveSection} />{/if}</div>
{/snippet}

{#snippet tile(name: string, label: string, art: { src: string; alt: string; focus?: string } | null, icon: string | null, disabled: boolean, onclick: () => void, note = '')}
  <button type="button" class="cf-pedal-card cx-machine-tile" aria-label={name} {disabled} {onclick}>
    <span class="cf-pedal-card-art cx-machine-art" class:is-icon={!art}>
      {#if art}<img src={art.src} alt="" style:object-position={art.focus} />{:else if icon}<img src={icon} alt="" />{/if}
    </span>
    <span class="cf-pedal-card-name">{label}</span>
    {#if note}<span class="cf-pedal-card-type">{note}</span>{/if}
  </button>
{/snippet}

{#if picker}
  <section class="st-block cx-machine-picker" aria-label="Machine picker">
    <!-- The panel's own X (top-right) closes it; the X key at the foot closes the list. -->
    {@render heading(picker === 'add' ? 'Add a track' : 'Replace machine')}
    {#if drumChoice}
      <div class="cx-drum-choice" role="group" aria-label="Drum voices">
        {#each drumNames as name, note (name)}
          <button type="button" class="gb-text-key" disabled={busy || (picker === 'replace' && track?.kind === 'drum' && track.note === note)}
            onclick={() => onMachine({ kind: 'drum', note }, name)}><img src={drumIcon} alt="" /> {name}</button>
        {/each}
        <button type="button" class="gb-text-key" onclick={() => { drumChoice = false; }}>Back</button>
      </div>
    {:else}
      {@const replacing = picker === 'replace'}
      {@const same = (module: string) => replacing && (shared || voice?.instrument.module === module)}
      <div class="cx-machine-grid">
        {@render tile('Sampler', 'Sampler', null, sampleIcon, busy || same('confu.sampler'), () => onMachine({ ...synth, root: 0 }, 'Sampler', 'confu.sampler'))}
        {@render tile('Piano', 'Piano', FACE_ART.piano, null, busy || same('confu.piano'), () => onMachine(synth, 'Piano', 'confu.piano'))}
        {@render tile('Kick – Clap', 'Kick – Clap', null, drumIcon, busy, () => { drumChoice = true; }, 'Drum voices')}
        {@render tile(descriptor('confu.poly').name, descriptor('confu.poly').name, FACE_ART.poly, null, busy || same('confu.poly'), () => onMachine(synth, 'Poly', 'confu.poly'))}
        {@render tile(descriptor('confu.mono').name, descriptor('confu.mono').name, FACE_ART.mono, null, busy || same('confu.mono'), () => onMachine(synth, 'Mono', 'confu.mono'))}
        {@render tile(descriptor('confu.acid').name, descriptor('confu.acid').name, FACE_ART.acid, null, busy || same('confu.acid'), () => onMachine(acid, 'Acid', 'confu.acid'))}
        {@render tile('MIDI', 'MIDI', null, midiIcon, true, () => {}, 'Proposed')}
        {@render tile('Return track', 'Return track', null, sendIcon, true, () => {}, 'Proposed')}
        {@render tile('Import instrument or track', 'Import', null, importIcon, busy || replacing, () => importInput?.click(), 'Instrument / track')}
      </div>
      <input type="file" accept="application/json,.json" aria-label="Track file" hidden bind:this={importInput}
        onchange={(event) => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = '';
          if (file) onImport(file);
        }} />
    {/if}
    {#if picker === 'replace' && shared}
      <p class="ui-13">This lane shares its drum kit. It can select another drum sound in that kit.</p>
    {/if}
    <button type="button" class="cf-pedal-board-add cx-picker-close" onclick={() => onPicker(null)}>
      <span class="cf-pedal-board-add-plus" aria-hidden="true"><svg viewBox="0 0 16 16"><path d="M4 4L12 12M12 4L4 12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg></span>
      <span class="cf-pedal-board-add-label">Close</span>
    </button>
  </section>
{:else if track && voice}
  {#if face}
    {@render face()}
  {:else}
    <section class="st-block" aria-label="Sound presets">
      {@render heading('Preset')}
      <PresetBar block={voice.instrument.id} module={voice.instrument.module} label={`${track.name} sound`} values={instrumentValues}
        {busy} {onCommand} onNotice={(message) => { presetNotice = message.toLowerCase(); }} />
      <span class="gb-sr-only" aria-live="polite">{presetNotice}</span>
    </section>
    <div class="st-sections" data-order-list>
    {#each sections as section, index (section)}
      {#if section === 'source'}
        {@const sourceName = voice.instrument.module === 'confu.sampler' ? 'Sample' : track.kind === 'drum' ? 'Drum voice' : voice.instrument.module === 'confu.piano' ? 'Piano tone' : 'Oscillator'}
        <section class="st-block" aria-label="Sound source" data-order-slot>
      {@render heading(sourceName, { name: sourceName, index })}
      {#if voice.instrument.module === 'confu.sampler'}
        {#if sample}<p class="ui-13">{sample.name}{sampleMissing ? ' · Missing sample' : ''}</p>{/if}
        <div class="st-presets">
          <button type="button" class="gb-text-key" disabled={busy} onclick={() => sampleInput?.click()}>Load WAV</button>
          <button type="button" class="gb-text-key" disabled={busy || !sample || sampleMissing} onclick={onAuditionSample}>Audition sample</button>
        </div>
        <input type="file" accept=".wav,.wave,audio/wav" aria-label="Sample WAV" hidden bind:this={sampleInput}
          onchange={(event) => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = '';
            if (file) onSample(file);
          }} />
      {/if}
      {#if track.kind === 'drum' && shared}
        <div class="st-presets" aria-label="Drum sounds">
          {#each drumNames as name, note (name)}
            <button type="button" class="st-preset label-11" class:is-on={track.note === note} aria-pressed={track.note === note} disabled={busy}
              onclick={() => onCommand({ type: 'replaceTrackMachine', track: track.id, machine: { kind: 'drum', note } })}><i class="cf-button-led" aria-hidden="true"></i>{name}</button>
          {/each}
        </div>
      {/if}
      <div class="gb-source-wave cf-screen" style:color={light(toneOf(track))}>
        <canvas bind:this={scope} aria-label="Selected instrument waveform"></canvas>
      </div>
      {@render knobs(sourceKnobs)}
    </section>
      {:else if section === 'filter'}
        <section class="st-block" aria-label="Filter" data-order-slot>
          {@render heading('Filter', { name: 'Filter', index })}
          {@render knobs(filter.filter((control) => !control.disabled).map((control) => ({ control, group: 'filter' as const })))}
        </section>
      {:else}
        <section class="st-block" aria-label="Amp envelope" data-order-slot>
          {@render heading('Amp envelope', { name: 'Amp envelope', index })}
          {@render knobs(ampKnobs)}
        </section>
      {/if}
    {/each}
    </div>
  {/if}
  {#key track.id}
    <section class="st-block" aria-label="Track settings">
      {@render heading('Track')}
      <label class="gb-name-field">Name
        <input value={track.name} maxlength="8" aria-label="Track name" onchange={(event) => {
          const next = event.currentTarget.value.trim();
          event.currentTarget.value = next || track.name;
          if (next && next !== track.name) onRename(next);
        }} onkeydown={(event) => {
          const nameInput = event.currentTarget;
          if (event.key === 'Enter') nameInput.blur();
          if (event.key === 'Escape') { nameInput.value = track.name; nameInput.blur(); }
        }} />
      </label>
      <span class="ui-13">Mixer Ch {String(voice.channel + 1).padStart(2, '0')} → Master{shared ? ' · shared kit' : ''}</span>
    </section>
    <section class="st-block" aria-label="Track actions">
      {@render heading('Track actions')}
      <div class="gb-panel-actions">
        <button type="button" class="gb-text-key" disabled={!song.params[voice.instrument.id]} onclick={reset}>Reset sound</button>
        <button type="button" class="gb-text-key" onclick={exportTrack}>Export track</button>
        <TrackColour {track} {onColour} />
      </div>
      <div class="cx-delete-actions" role="group" aria-label="Delete track">
        <button type="button" class="gb-text-key is-red" disabled={busy || song.tracks.length < 2}
          onclick={confirmingDelete ? onConfirmDelete : onDelete}>{confirmingDelete ? 'Confirm delete' : 'Delete track'}</button>
        {#if confirmingDelete}<button type="button" class="gb-text-key" onclick={(event) => {
          (event.currentTarget.previousElementSibling as HTMLButtonElement)?.focus({ preventScroll: true });
          onCancelDelete();
        }}>Cancel</button>{/if}
      </div>
    <div class="gb-panel-actions cx-preset-actions">
      <button type="button" class="gb-text-key" disabled={!presetLibrary.user.length} onclick={exportPresets}>Export presets</button>
      <label class="gb-text-key cx-preset-import">Import presets<input type="file" accept="application/json,.json" class="gb-sr-only"
        onchange={(event) => { void importPresets(event.currentTarget.files?.[0]); event.currentTarget.value = ''; }} /></label>
    </div>
    </section>
  {/key}
{:else}
  <button type="button" class="gb-text-key" onclick={() => onPicker('add')}>Choose a machine</button>
{/if}
