<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { on } from 'svelte/events';
  import { descriptor } from '../params';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { DocumentCommand, Step } from '../document';
  import Control from './Control.svelte';
  import PresetBar from './PresetBar.svelte';
  import SoundPreview from './SoundPreview.svelte';
  import { light, paramControl, toneOf, withLive, type ControlModel, type Track } from './controls';
  import { phoneRows, type Face, type FaceCell, type FaceControl } from './faces';
  import closeIcon from './design/icons/close.svg';
  import playIcon from './design/icons/play.svg';
  import pauseIcon from './design/icons/pause.svg';
  import './design/faces/face-kits.css';

  let { face, workspace, track, module, revision, busy, status, live, liveCutoff, pattern, lane, held, playhead, playing,
    locked, onStep, onPlay, onAudition, onChange, onActive, onCommand, onClose }: {
    face: Face; workspace: BlocksWorkspace; track: Track; module: string; revision: number; busy: boolean; status: string;
    live: Record<string, number>; liveCutoff: number; pattern: number; lane: (Step | null)[];
    held: number | null; playhead: number; playing: boolean;
    locked: (control: ControlModel) => ControlModel;
    onStep: (index: number | null) => void; onPlay: () => void; onAudition: () => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, active: boolean) => void;
    onCommand: (command: DocumentCommand) => void; onClose: () => void;
  } = $props();

  let dialog: HTMLDialogElement;
  let rail: HTMLDivElement;
  let width = $state(0);
  let page = $state(0);
  let notice = $state('');
  let pendingStep: { index: number; previous: number | null } | null = null;
  const phone = $derived(width > 0 && width < 700);
  const design = $derived(descriptor(module));
  const tone = $derived(toneOf(track));
  const values = $derived.by(() => {
    void revision;
    return workspace.parameters(track.instrument);
  });
  const panels = $derived(phone
    ? face.sections.map((section) => ({ label: section.name, sections: [section] }))
    : face.spreads.map((spread) => ({
      label: spread.label,
      sections: spread.sections.map((name) => face.sections.find((section) => section.name === name)!),
    })));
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

  onMount(() => {
    dialog.showModal();
    dialog.querySelector<HTMLButtonElement>('.cf-face-header form button')?.focus({ preventScroll: true });
    width = dialog.clientWidth;
    const observer = new ResizeObserver(() => { width = dialog.clientWidth; });
    observer.observe(dialog);
    const stop = on(dialog, 'keydown', (event) => {
      if (event.key === 'Escape' && !event.defaultPrevented) {
        event.preventDefault();
        dialog.close();
      }
    });
    return () => { observer.disconnect(); stop(); };
  });

  $effect(() => {
    void phone;
    page = 0;
    if (rail) rail.scrollLeft = 0;
  });

  function select(index: number) {
    const target = rail.children[index] as HTMLElement | undefined;
    if (!target) return;
    page = index;
    rail.scrollTo({ left: target.offsetLeft, behavior: 'instant' });
    // The chosen key may be beyond the edge of the navigation on phones.
    void tick().then(() => dialog.querySelector<HTMLButtonElement>('.cf-face-nav [aria-pressed="true"]')
      ?.scrollIntoView({ block: 'nearest', inline: 'nearest' }));
  }

  function scrolled() {
    const children = [...rail.children] as HTMLElement[];
    const nearest = children.reduce((best, child, index) =>
      Math.abs(child.offsetLeft - rail.scrollLeft) < Math.abs(children[best]!.offsetLeft - rail.scrollLeft) ? index : best, 0);
    page = nearest;
  }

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
    dialog.querySelector<HTMLButtonElement>(`[aria-label="Lock step ${(index ?? -1) + 1}"]`)?.focus({ preventScroll: true });
  }

  function stepCancel(index: number) {
    if (pendingStep?.index === index) {
      onStep(pendingStep.previous);
      pendingStep = null;
    }
  }

  function columns(row: FaceCell[]) {
    return row.reduce((total, cell) => total + (cell && 'caption' in cell ? cell.span : 1), 0);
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

<dialog class={`cf-face is-${face.kit}`} class:is-phone={phone} bind:this={dialog} onclose={onClose}
  aria-labelledby="cf-face-title" style:--cf-led={light(tone)}>
  <div class="cf-face-sheet">
    <header class="cf-face-header">
      <div class="cf-face-decal">
        <h2 id="cf-face-title">{face.title} <span>{face.kind}</span></h2>
      </div>
      <span class="cf-face-track">{track.name}</span>
      <button type="button" class="cf-face-key cf-face-icon" aria-label={playing ? 'Pause' : 'Play'} onclick={onPlay}>
        <img src={playing ? pauseIcon : playIcon} alt="" width="17" height="17" />
      </button>
      <form method="dialog"><button class="cf-face-key cf-face-icon" aria-label="Close instrument face">
        <img src={closeIcon} alt="" width="17" height="17" />
      </button></form>
      <div class="cf-face-presets">
        <PresetBar block={track.instrument} {module} label={`${track.name} face sound`} {values} {busy} compact {onCommand}
          onNotice={(message) => { notice = message; }} />
        <span class="gb-sr-only" aria-live="polite">{notice}</span>
      </div>
    </header>
    <nav class="cf-face-nav" aria-label="Signal flow">
      {#each face.sections as section (section.name)}
        {@const index = panels.findIndex((panel) => panel.sections.includes(section))}
        <button type="button" class="cf-face-key" aria-pressed={page === index} aria-controls={`cf-face-${index}`}
          onclick={() => select(index)}><i aria-hidden="true">{symbols[section.signal]}</i>{section.name}</button>
      {/each}
    </nav>
    <div class="cf-face-well">
      <div class="cf-face-rail" bind:this={rail} onscroll={scrolled}>
        {#each panels as panel, index (panel.label)}
          <div class="cf-face-spread" class:is-wide={panel.sections.length >= 5} inert={index !== page}
            id={`cf-face-${index}`}>
            {#each panel.sections as section (section.name)}
              <section class="cf-face-panel" class:is-envelope={section.name === 'Envelope'} aria-label={section.name} data-signal={section.signal}
                style:--panel-width={Math.max(...section.rows.map(columns))}>
                <header class="cf-face-section">
                  <i aria-hidden="true">{symbols[section.signal]}</i><h3>{section.name}</h3>
                  <span class="cf-section-rule" aria-hidden="true"></span>
                  <span aria-hidden="true">{section.name === face.sections.at(-1)?.name ? '◉' : '›'}</span>
                </header>
                {#if section.screen && index === page}
                  <div class="cf-face-screen">
                    <SoundPreview {workspace} block={track.instrument} kind="filter" live={liveCutoff} controls={filter} />
                    <div class="cf-face-readout" aria-hidden="true">
                      {#each filter as control (control.id)}<span>{locked(control).text}</span>{/each}
                    </div>
                  </div>
                {:else if face.kit === 'poly' && section.name === 'Chorus' && index === page}
                  <div class="cf-face-screen is-envelope">
                    <SoundPreview {workspace} block={track.instrument} kind="chorus" controls={[models.chorus!]} />
                  </div>
                {:else if face.kit === 'acid' && section.name === 'Accent' && index === page}
                  <div class="cf-face-screen is-envelope">
                    <SoundPreview {workspace} block={track.instrument} kind="amp" controls={[models.accent!, models.accented!]} />
                  </div>
                {/if}
                <div class="cf-face-rows">
                  {#each phone ? phoneRows(section) : section.rows as row}
                    <div class="cf-face-row" style:--columns={columns(row)} class:has-fader={row.some((cell) => Array.isArray(cell)
                      ? cell.some((item) => item.kind === 'fader') : cell && 'kind' in cell && cell.kind === 'fader')}>
                      {#each row as cell}
                        {#if cell === null}
                          <div aria-hidden="true"></div>
                        {:else if Array.isArray(cell)}
                          <div class="cf-face-stack">{#each cell as item (item.id)}{@render widget(item)}{/each}</div>
                        {:else if 'caption' in cell}
                          <span class="cf-face-caption" style:grid-column={`span ${cell.span}`}>{cell.caption}</span>
                        {:else}
                          {@render widget(cell)}
                        {/if}
                      {/each}
                    </div>
                  {/each}
                </div>
                {#if face.kit === 'piano' && section.name === 'Tone'}
                  <button type="button" class="cf-face-key cf-face-audition" disabled={busy} onclick={onAudition}>Audition note</button>
                {/if}
              </section>
            {/each}
          </div>
        {/each}
      </div>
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
  </div>
</dialog>
