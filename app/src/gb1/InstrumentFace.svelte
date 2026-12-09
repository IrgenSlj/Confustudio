<script lang="ts">
  import { descriptor } from '../params';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { DocumentCommand, Step } from '../document';
  import Control from './Control.svelte';
  import PresetBar from './PresetBar.svelte';
  import SoundPreview from './SoundPreview.svelte';
  import SectionGrip from './SectionGrip.svelte';
  import { moved, ordered, readOrder, saveOrder } from './section-order';
  import { light, paramControl, toneOf, withLive, type ControlModel, type Track } from './controls';
  import { stackedRows, type Face, type FaceControl } from './faces';
  import { FACE_ART } from './face-art';
  import auditionIcon from './design/icons/saw.svg';
  import './design/faces/face-kits.css';

  let { face, workspace, track, module, revision, phone, busy, live, liveCutoff, held,
    lockStep, onDone, locked, onAudition, onChange, onActive, onCommand }: {
    face: Face; workspace: BlocksWorkspace; track: Track; module: string; revision: number; phone: boolean; busy: boolean;
    live: Record<string, number>; liveCutoff: number; held: number | null;
    lockStep: Step | null | undefined; onDone: () => void;
    locked: (control: ControlModel) => ControlModel;
    onAudition: () => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, active: boolean) => void;
    onCommand: (command: DocumentCommand) => void;
  } = $props();

  let notice = $state('');
  let visible = $state.raw(new Set<string>());

  function watch(node: HTMLElement, section: string) {
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry || entry.isIntersecting === visible.has(section)) return;
      const next = new Set(visible);
      if (entry.isIntersecting) next.add(section); else next.delete(section);
      visible = next;
    }, { rootMargin: '100px 0px' });
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }
  const design = $derived(descriptor(module));
  const tone = $derived(toneOf(track));
  const values = $derived.by(() => {
    void revision;
    return workspace.parameters(track.instrument);
  });
  const models = $derived.by(() => {
    void values;
    return Object.fromEntries(design.params.map((param) =>
      [param.id, paramControl(workspace, track.instrument, module, param.id, param.name, tone)]));
  });
  const removable = $derived([
    ...(lockStep?.accent && models.accented ? ['accented'] : []),
    ...Object.keys(lockStep?.locks ?? {}).filter((id) => id !== 'accented' && models[id]),
  ]);
  const filter = $derived(['cutoff', 'resonance', 'emphasis'].flatMap((id) => models[id] ? [models[id]] : []));

  const symbols = { sound: '●', keys: '■', mod: '▲' };
  const art = $derived(FACE_ART[face.kit]);
  /** Sections in the player's order: a view preference per design. */
  const orderScope = $derived(`face:${face.kit}`);
  let order = $state<string[]>([]);
  $effect(() => { order = readOrder(orderScope); });
  const sections = $derived(ordered(face.sections, (section) => section.name, order));
  function moveSection(from: number, to: number) {
    order = moved(sections.map((section) => section.name), from, to);
    saveOrder(orderScope, order);
  }
</script>

{#snippet widget(item: FaceControl)}
  {@const param = design.params.find((param) => param.id === item.id)!}
  {@const model = { ...locked(models[item.id]!), label: item.legend ?? param.name }}
  {@const control = held === null ? withLive(live)(model) : model}
  {@const printDetents = face.kit === 'mono' && /^osc[123]_/.test(item.id)
    ? item.legend === 'WAVE' ? 'wave' : item.legend === 'RANGE' ? 'range' : undefined : undefined}
  <Control {control} {phone} fader={item.kind === 'fader'}
    face={{ kit: face.kit, kind: item.kind, encoder: design.block.controls.includes(item.id), labels: param.labels, printDetents }}
    onChange={(value) => onChange(control, value)} onActive={(active) => onActive(control, active)} />
{/snippet}

<section class={`cf-face is-${face.kit}`} class:is-phone={phone}
  aria-labelledby="cf-face-title" style:--cf-led={light(tone)}>
  <header class="cf-face-header has-art" class:is-dark-art={art.dark}>
    <!-- The owner's print fills the top plate, under its decals and key. -->
    <span class="cf-face-art" aria-hidden="true"><img src={art.src} alt="" style:object-position={art.focus} decoding="async" /></span>
    <i class="cf-screw cf-pedal-screw cf-pedal-screw--tl" aria-hidden="true"></i>
    <i class="cf-screw cf-pedal-screw cf-pedal-screw--tr" aria-hidden="true"></i>
    <h2 class="cf-pedal-title" id="cf-face-title">
      <strong class="cf-pedal-name">{face.title}</strong>
      <span class="cf-pedal-kind">{face.kind}</span>
    </h2>
    <div class="cf-face-actions">
      <button type="button" class="cf-face-key cf-face-icon" aria-label="Audition instrument" title="Audition instrument"
        disabled={busy} onclick={onAudition}><img src={auditionIcon} alt="" width="18" height="18" /></button>
    </div>
    <div class="cf-face-presets">
      <PresetBar block={track.instrument} {module} label={`${track.name} sound`} {values} {busy} compact {onCommand}
        onNotice={(message) => { notice = message; }} />
      <span class="gb-sr-only" aria-live="polite">{notice}</span>
    </div>
  </header>
  <div class="cf-face-well" data-order-list>
    {#each sections as section, index (section.name)}
      <section class="cf-face-panel" class:is-envelope={section.name === 'Envelope'} aria-label={section.name}
        data-signal={section.signal} use:watch={section.name} data-order-slot>
        <header class="cf-face-section">
          <i aria-hidden="true">{symbols[section.signal]}</i><h3>{section.name}</h3>
          <span class="cf-section-rule" aria-hidden="true"></span>
          <span aria-hidden="true">{section.name === sections.at(-1)?.name ? '◉' : '↓'}</span>
          <SectionGrip name={section.name} {index} count={sections.length} onMove={moveSection} />
        </header>
        {#if section.screen}
          <div class="cf-face-screen">
            {#if visible.has(section.name)}
              <SoundPreview {workspace} block={track.instrument} kind="filter" live={liveCutoff} controls={filter} />
              <div class="cf-face-readout" aria-hidden="true">
                {#each filter as control (control.id)}<span>{locked(control).text}</span>{/each}
              </div>
            {/if}
          </div>
        {:else if face.kit === 'poly' && section.name === 'Chorus'}
          <div class="cf-face-screen is-envelope">
            {#if visible.has(section.name)}
              <SoundPreview {workspace} block={track.instrument} kind="chorus" controls={[models.chorus!]} />
            {/if}
          </div>
        {/if}
        <div class="cf-face-rows">
          {#each stackedRows(section) as row}
            <div class="cf-face-row" style:--columns={row.length}>
              {#each row as cell}
                {#if Array.isArray(cell)}
                  <div class="cf-face-stack">{#each cell as item (item.id)}{@render widget(item)}{/each}</div>
                {:else if 'caption' in cell}
                  <span class="cf-face-caption">{cell.caption}</span>
                {:else}
                  {@render widget(cell)}
                {/if}
              {/each}
            </div>
          {/each}
        </div>
      </section>
    {/each}
  </div>
  {#if held !== null}
    <div class="cf-face-locks">
      <span role="status">Editing step {held + 1} locks</span>
      {#if removable.length}
        <select class="cf-face-key" aria-label="Remove a step lock" value="" onchange={(event) => {
          const model = models[event.currentTarget.value];
          event.currentTarget.value = '';
          if (model) onChange(model, null);
        }}>
          <option value="" disabled>Remove lock…</option>
          {#each removable as id (id)}<option value={id}>{models[id]?.name}</option>{/each}
        </select>
      {/if}
      <button type="button" class="cf-face-key" onclick={onDone}>Done</button>
    </div>
  {/if}
</section>
