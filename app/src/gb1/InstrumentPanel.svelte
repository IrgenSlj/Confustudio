<script lang="ts">
  import Control from './Control.svelte';
  import type { KnobCap } from './knob-library';
  import TrackChip from './TrackChip.svelte';
  import { controls, withLive as liveOf, light, toneOf, type ControlModel, type Track } from './controls';
  import { descriptor } from '../params';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { DocumentCommand, SongDocument, TrackMachine } from '../document';
  import drumIcon from './design/icons/drum.svg';
  import synthIcon from './design/icons/saw.svg';
  import sampleIcon from './design/icons/sample.svg';
  import microphoneIcon from './design/icons/mic.svg';
  import midiIcon from './design/icons/midi.svg';

  let { workspace, song, track, phone, picker, busy, onPicker, onMachine, onRename, onDelete, onCommand, onChange, onActive, sourceCaps = [], live = {}, scope = $bindable() }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    phone: boolean;
    picker: 'add' | 'replace' | null;
    busy: boolean;
    onPicker: (next: 'add' | 'replace' | null) => void;
    onMachine: (machine: TrackMachine, name: string) => void;
    onRename: (name: string) => void;
    onDelete: () => void;
    onCommand: (command: DocumentCommand) => void;
    onChange: (control: ControlModel, value: number | null, group: 'sound' | 'filter' | 'amp') => void;
    onActive: (control: ControlModel, held: boolean, group: 'sound' | 'filter' | 'amp') => void;
    sourceCaps?: (KnobCap | undefined)[];
    scope?: HTMLCanvasElement | undefined;
    /** Automated params' live positions by control id. */
    live?: Record<string, number>;
  } = $props();
  const withLive = (list: ControlModel[]) => list.map(liveOf(live));

  const drumNames = ['Kick', 'Snare', 'Hat', 'Open', 'Clap'];
  const voice = $derived(song.routing.voices.find((candidate) => candidate.instrument.id === track?.instrument));
  const shared = $derived(!!track && song.tracks.filter((candidate) => candidate.instrument === track?.instrument).length > 1);
  const source = $derived(withLive(track ? controls(workspace, song, 'sound', track, 0, 0) : []));
  const filter = $derived(withLive(track?.kind === 'melodic' ? controls(workspace, song, 'filter', track, 0, 0) : []));
  const amp = $derived(withLive(track?.kind === 'melodic' ? controls(workspace, song, 'amp', track, 0, 0) : []));
  const synth: TrackMachine = { kind: 'melodic', root: -1, rows: Array.from({ length: 25 }, (_, i) => i), gate: 0.75 };

  function reset() {
    if (!voice) return;
    const block = voice.instrument.id;
    const ids = descriptor(voice.instrument.module).params.map((param) => param.id).filter((id) => id in (song.params[block] ?? {}));
    onCommand({ type: 'batch', commands: ids.map((param) => ({ type: 'setParam', block, param, value: null })) });
  }
</script>

{#snippet knobs(list: ControlModel[], group: 'sound' | 'filter' | 'amp', skins: (KnobCap | undefined)[] = [])}
  <div class="st-knobs">
    {#each list as control, index (control.id)}
      <Control {control} {phone} compact skin={skins[index]} onChange={(value) => onChange(control, value, group)} onActive={(held) => onActive(control, held, group)} />
    {/each}
  </div>
{/snippet}

{#snippet heading(label: string)}
  <div class="cf-section-head"><span class="cf-label label-11">{label}</span><span class="cf-section-rule" aria-hidden="true"></span></div>
{/snippet}

{#if picker}
  <section class="st-block" aria-label="Machine picker">
    {@render heading(picker === 'add' ? 'Add a track' : 'Replace machine')}
    <div class="gb-machine-list">
      <button type="button" class="gb-text-key" disabled={busy || (picker === 'replace' && !!track && (track.kind === 'melodic' || shared))}
        onclick={() => onMachine(synth, 'Synth')}><img src={synthIcon} alt="" /> Synth</button>
      {#each drumNames as name, note (name)}
        <button type="button" class="gb-text-key" disabled={busy || (picker === 'replace' && track?.kind === 'drum' && track.note === note)}
          onclick={() => onMachine({ kind: 'drum', note }, name)}><img src={drumIcon} alt="" /> {name}</button>
      {/each}
      {#each [{ label: 'Sampler', icon: sampleIcon }, { label: 'Audio', icon: microphoneIcon }, { label: 'MIDI', icon: midiIcon }] as item (item.label)}
        <button type="button" class="gb-text-key cf-pending-zone" disabled><img src={item.icon} alt="" /><span>{item.label}</span><small>Proposed</small></button>
      {/each}
    </div>
    {#if picker === 'replace' && shared}
      <p class="ui-13">This lane shares its drum kit. It can select another drum sound in that kit.</p>
    {/if}
    <button type="button" class="gb-text-key" onclick={() => onPicker(null)}>Cancel</button>
  </section>
{:else if track && voice}
  <div class="st-panel-chip"><TrackChip {track} {song} /><span class="value-11">→ MST</span></div>
  <section class="st-block" aria-label="Sound source">
    {@render heading(track.kind === 'drum' ? 'Drum voice' : 'Oscillator')}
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
    {@render knobs(source, 'sound', sourceCaps)}
  </section>
  {#if filter.length}
    <section class="st-block" aria-label="Filter">
      {@render heading('Filter')}
      {@render knobs(filter.filter((control) => !control.disabled), 'filter')}
    </section>
  {/if}
  {#if amp.length}
    <section class="st-block" aria-label="Amp envelope">
      {@render heading('Amp envelope')}
      <!-- Volume lives with the oscillator; one knob per param. -->
      {@render knobs(amp.filter((control) => !control.disabled && !control.id.endsWith(':level')), 'amp')}
    </section>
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
        <button type="button" class="gb-text-key" disabled={busy} onclick={() => onPicker('replace')}>Replace</button>
        <button type="button" class="gb-text-key" disabled={!song.params[voice.instrument.id]} onclick={reset}>Reset sound</button>
      </div>
      <button type="button" class="gb-text-key" disabled={busy || song.tracks.length < 2} onclick={onDelete}>Delete track</button>
    </section>
  {/key}
{:else}
  <button type="button" class="gb-text-key" onclick={() => onPicker('add')}>Choose a machine</button>
{/if}
