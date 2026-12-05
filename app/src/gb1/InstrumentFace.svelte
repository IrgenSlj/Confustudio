<script lang="ts">
  import { tick } from 'svelte';
  import { descriptor } from '../params';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { DocumentCommand, Step } from '../document';
  import Control from './Control.svelte';
  import PresetBar from './PresetBar.svelte';
  import SoundPreview from './SoundPreview.svelte';
  import { light, paramControl, toneOf, withLive, type ControlModel, type Track } from './controls';
  import { stackedRows, type Face, type FaceControl } from './faces';
  import auditionIcon from './design/icons/saw.svg';
  import playIcon from './design/icons/play.svg';
  import pauseIcon from './design/icons/pause.svg';
  import './design/faces/face-kits.css';

  let { face, workspace, track, module, revision, phone, busy, status, live, liveCutoff, pattern, lane, held, playhead, playing,
    locked, onStep, onPlay, onAudition, onChange, onActive, onCommand }: {
    face: Face; workspace: BlocksWorkspace; track: Track; module: string; revision: number; phone: boolean; busy: boolean; status: string;
    live: Record<string, number>; liveCutoff: number; pattern: number; lane: (Step | null)[];
    held: number | null; playhead: number; playing: boolean;
    locked: (control: ControlModel) => ControlModel;
    onStep: (index: number | null) => void; onPlay: () => void; onAudition: () => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, active: boolean) => void;
    onCommand: (command: DocumentCommand) => void;
  } = $props();

  let panel: HTMLElement;
  let notice = $state('');
  let pendingStep: { index: number; previous: number | null } | null = null;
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
  const banks = $derived(Array.from({ length: Math.ceil(track.length / 16) }, (_, index) => index));
  let bank = $state(0);
  const range = $derived(Math.min(bank, banks.length - 1) * 16);
  const steps = $derived(Array.from({ length: Math.min(16, track.length - range) }, (_, index) => range + index));
  const models = $derived.by(() => {
    void values;
    return Object.fromEntries(design.params.map((param) =>
      [param.id, paramControl(workspace, track.instrument, module, param.id, param.name, tone)]));
  });
  const selectedStep = $derived(held === null ? null : lane[held]);
  const removable = $derived([
    ...(selectedStep?.accent && models.accented ? ['accented'] : []),
    ...Object.keys(selectedStep?.locks ?? {}).filter((id) => id !== 'accented' && models[id]),
  ]);
  const filter = $derived(['cutoff', 'resonance', 'emphasis'].flatMap((id) => models[id] ? [models[id]] : []));

  function stepDown(event: PointerEvent, index: number) {
    if (event.button !== 0) return;
    pendingStep = { index, previous: held };
    onStep(index);
  }

  function stepClick(index: number, event: MouseEvent) {
    const previous = event.detail && pendingStep?.index === index ? pendingStep.previous : held;
    pendingStep = null;
    onStep(previous === index ? null : index);
  }

  async function finishStep() {
    const index = held;
    onStep(null);
    await tick();
    panel.querySelector<HTMLButtonElement>(`[aria-label="Lock step ${(index ?? -1) + 1}"]`)?.focus({ preventScroll: true });
  }

  function stepCancel(index: number) {
    if (pendingStep?.index === index) {
      onStep(pendingStep.previous);
      pendingStep = null;
    }
  }

  const symbols = { sound: '●', keys: '■', mod: '▲' };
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

<section class={`cf-face is-${face.kit}`} class:is-phone={phone} bind:this={panel}
  aria-labelledby="cf-face-title" style:--cf-led={light(tone)}>
  <header class="cf-face-header">
    <i class="cf-screw cf-pedal-screw cf-pedal-screw--tl" aria-hidden="true"></i>
    <i class="cf-screw cf-pedal-screw cf-pedal-screw--tr" aria-hidden="true"></i>
    <h2 class="cf-pedal-title" id="cf-face-title">
      <strong class="cf-pedal-name">{face.title}</strong>
      <span class="cf-pedal-kind">{face.kind}</span>
    </h2>
    <div class="cf-face-actions">
      <button type="button" class="cf-face-key cf-face-icon" aria-label="Audition instrument" title="Audition instrument"
        disabled={busy} onclick={onAudition}><img src={auditionIcon} alt="" width="18" height="18" /></button>
      {#if phone}
        <button type="button" class="cf-face-key cf-face-icon" aria-label={playing ? 'Pause instrument pattern' : 'Play instrument pattern'}
          disabled={busy} onclick={onPlay}><img src={playing ? pauseIcon : playIcon} alt="" width="18" height="18" /></button>
      {/if}
    </div>
    <div class="cf-face-presets">
      <PresetBar block={track.instrument} {module} label={`${track.name} sound`} {values} {busy} compact {onCommand}
        onNotice={(message) => { notice = message; }} />
      <span class="gb-sr-only" aria-live="polite">{notice}</span>
    </div>
  </header>
  <div class="cf-face-well">
    {#each face.sections as section (section.name)}
      <section class="cf-face-panel" class:is-envelope={section.name === 'Envelope'} aria-label={section.name}
        data-signal={section.signal} use:watch={section.name}>
        <header class="cf-face-section">
          <i aria-hidden="true">{symbols[section.signal]}</i><h3>{section.name}</h3>
          <span class="cf-section-rule" aria-hidden="true"></span>
          <span aria-hidden="true">{section.name === face.sections.at(-1)?.name ? '◉' : '↓'}</span>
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
        {:else if face.kit === 'acid' && section.name === 'Accent'}
          <div class="cf-face-screen is-envelope">
            {#if visible.has(section.name)}
              <SoundPreview {workspace} block={track.instrument} kind="amp" controls={[models.accent!, models.accented!]} />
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
  <footer class="cf-face-locks">
    <div class="cf-face-lock-head">
      <span>Pattern {pattern + 1} · {held === null ? 'Select a step to lock controls' : `Step ${held + 1} · Editing locks`}</span>
      {#if held !== null}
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
        <button type="button" class="cf-face-key" onclick={() => void finishStep()}>Done</button>
      {/if}
      {#if banks.length > 1}
        <label>Steps <select value={bank} onchange={(event) => { bank = Number(event.currentTarget.value); }}>
          {#each banks as index (index)}<option value={index}>{index * 16 + 1}–{Math.min(track.length, (index + 1) * 16)}</option>{/each}
        </select></label>
      {/if}
    </div>
    {#if status}<p class="cf-face-status" role="status">{status}</p>{/if}
    <div class="cf-face-steps" aria-label="Parameter lock steps" role="group">
      {#each steps as index (index)}
        <button type="button" class="cf-face-key" class:has-note={!!lane[index]} class:has-lock={!!lane[index]?.accent || Object.keys(lane[index]?.locks ?? {}).length > 0}
          class:is-playing={index === playhead && playing} aria-label={`Lock step ${index + 1}`} aria-pressed={held === index}
          onpointerdown={(event) => stepDown(event, index)} onpointercancel={() => stepCancel(index)}
          onclick={(event) => stepClick(index, event)}>{String(index + 1).padStart(2, '0')}</button>
      {/each}
    </div>
  </footer>
</section>
