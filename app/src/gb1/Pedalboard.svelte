<script module lang="ts">
  /** Whose effects the board shows: a track, its group, a return channel or the master. */
  export type ChainTarget = 'voice' | 'group' | 'master' | 'return';
</script>

<script lang="ts">
  import { deviceCap } from './knob-store.svelte';
  import Control from './Control.svelte';
  import HoldButton from './HoldButton.svelte';
  import { freshIds } from './studio-document';
  import { light, paramControl, toneOf, type ControlModel, type Track } from './controls';
  import { blockDescriptor, descriptor, moduleDescriptors, toNormalized } from '../params';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import { SEND_LETTERS, type Chain, type DocumentCommand, type SongDocument } from '../document';
  import { letterOf } from './returns';
  import { BLENDS, TRAILS, DARK_PRINTS, KINDS, PRINTS, cordPath, faceOf, focusOf, layoutOf, miniOf, rankOf } from './pedals';
  import PresetBar from './PresetBar.svelte';
  import { dragSelect } from './drag-select';
  import DuckCurve from './DuckCurve.svelte';
  import EqScreen from './EqScreen.svelte';
  import type { DuckParams } from './duck';

  let { workspace, song, track, target, phone, busy, performanceValues, reductions = {}, spectra = {}, tick = 0, playing = false, send = 0, onTarget, onUngroup, onGraph, onChange, onActive, onPunch, onPerformanceParam, onCommand, tripped = new Set(), recovering = new Set(), onSwitchOn }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    target: ChainTarget;
    /** The return channel shown when `target` is 'return' (0..7 is A..H). */
    send?: number;
    phone: boolean;
    busy: boolean;
    performanceValues: Record<string, number>;
    onTarget: (target: ChainTarget) => void;
    /** Gain reduction in dB by block (dynamics pedals' meters). */
    reductions?: Record<number, number>;
    /** Output spectrum by block (64 log bands, dB), behind the EQ curve. */
    spectra?: Record<number, ArrayLike<number>>;
    /** Transport position in ticks and play state (the ducker's riding dot). */
    tick?: number;
    playing?: boolean;
    /** Dissolve the current track's group. */
    onUngroup?: (group: number) => void;
    onGraph: (command: DocumentCommand) => Promise<boolean>;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, held: boolean) => void;
    onPunch: (block: number, param: 'repeat' | 'tape', pressed: boolean, source: string) => void;
    onPerformanceParam: (block: number, param: 'filter' | 'crush', value: number) => void;
    /** Param edits that are not graph edits (a preset's batch). */
    onCommand: (command: DocumentCommand) => void;
    /** Pedals the bad-audio guard switched off, and those just switched back on. */
    tripped?: ReadonlySet<number>;
    recovering?: ReadonlySet<number>;
    /** Switches a tripped pedal on with its last clean settings. */
    onSwitchOn?: (block: number) => Promise<boolean>;
  } = $props();

  const captions: Record<string, string> = {
    feedback: 'Fdbk', damping: 'Damp', repeat_div: 'Div', tape_time: 'Time', pre_delay: 'Pre',
    suppress: 'Press', output: 'Out', regime: 'Regime', sc_hpf: 'HPF', shape: 'Curve', intensity: 'Intensity',
  };
  /** Fabulous EQ: the band each pedal's knobs follow (view state). */
  let eqBand = $state<Record<number, number>>({});
  const EQ_CAPTIONS: Record<string, string> = { freq: 'Freq', gain: 'Gain', slope: 'Slope', q: 'Q', dyn: 'Dyn', thresh: 'Thr' };
  /** A knob's legend: short words, and the EQ's band number. */
  function captionOf(module: string, id: string): string {
    const band = module === 'confu.eq' ? /^b(\d)_(\w+)$/.exec(id) : null;
    return band ? `${EQ_CAPTIONS[band[2]!] ?? band[2]} ${band[1]}` : captions[id] ?? id.replace('_', ' ');
  }
  function eqKnobs(block: number): string[] {
    const band = (eqBand[block] ?? 3) + 1;
    const cut = band === 1 || band === 8;
    // The screen's points set frequency and gain; the knobs hold what a point cannot show.
    return cut ? [`b${band}_slope`, `b${band}_q`] : [`b${band}_q`, `b${band}_dyn`, `b${band}_thresh`];
  }
  /** Params by id; reads `song` so the screen follows every edit. */
  function eqValues(block: number, _song: unknown): Record<string, number> {
    return Object.fromEntries(workspace.parameters(block).map((p) => [p.id, p.value]));
  }
  function eqCurve(block: number, _song: unknown): number[] {
    try { return workspace.blockCurve(block, 96); } catch { return []; }
  }
  function eqSet(block: number, values: Record<string, number>) {
    const params = descriptor('confu.eq').params;
    for (const [id, value] of Object.entries(values)) {
      const definition = params.find((p) => p.id === id);
      const control = paramControl(workspace, block, 'confu.eq', id, id, target === 'voice' && track ? toneOf(track) : 'ink');
      if (definition) onChange(control, toNormalized(definition, value));
    }
  }
  const DUCK_KEYS = ['depth', 'rate', 'attack', 'hold', 'release', 'shape', 'mix', 'source'] as const;
  /** The ducker's trigger: the beat, or a key track's notes. */
  async function setDuckKey(block: number, key: number | null) {
    const name = key === null ? 'the beat' : song.tracks.find((t) => t.id === key)?.name ?? 'a track';
    if (!(await edit({ type: 'setKey', block, key }, `RonaldDuck follows ${name}`))) return;
    onChange(duckControl(block, 'source'), key === null ? 0 : 1);
  }
  function duckParams(block: number): DuckParams {
    const values = Object.fromEntries(workspace.parameters(block).map((p) => [p.id, p.value]));
    return Object.fromEntries(DUCK_KEYS.map((key) => [key, values[key] ?? 0])) as unknown as DuckParams;
  }
  /** Marsattacks's heads: the `heads` param's positions as head bits, the
   * same order as `HEAD_SETS` in echo.rs. */
  const HEAD_SETS = [0b001, 0b010, 0b100, 0b011, 0b110, 0b101, 0b111];
  function echoHeads(block: number): number {
    const index = Math.round(workspace.parameters(block).find((p) => p.id === 'heads')?.value ?? 5);
    return HEAD_SETS[index] ?? 0b101;
  }
  function echoMode(block: number): number {
    return Math.round(workspace.parameters(block).find((p) => p.id === 'mode')?.value ?? 0);
  }
  function setEchoMode(block: number, mode: number) {
    const definition = descriptor('confu.echo').params.find((p) => p.id === 'mode')!;
    onChange(paramControl(workspace, block, 'confu.echo', 'mode', 'Mode', 'ink'), toNormalized(definition, mode));
  }
  /** Switches one head; the last head on stays on. */
  function toggleHead(block: number, head: number) {
    const next = echoHeads(block) ^ (1 << head);
    const index = HEAD_SETS.indexOf(next);
    if (index < 0) return;
    const definition = descriptor('confu.echo').params.find((p) => p.id === 'heads')!;
    onChange(paramControl(workspace, block, 'confu.echo', 'heads', 'Heads', 'ink'), toNormalized(definition, index));
  }

  function duckControl(block: number, id: string) {
    return paramControl(workspace, block, 'confu.ducker', id, captions[id] ?? id, target === 'voice' && track ? toneOf(track) : 'ink');
  }
  function duckDrag(block: number, values: Partial<DuckParams>) {
    const params = descriptor('confu.ducker').params;
    for (const [id, value] of Object.entries(values)) {
      const definition = params.find((p) => p.id === id);
      if (definition) onChange(duckControl(block, id), toNormalized(definition, value));
    }
  }
  const voice = $derived(song.routing.voices.find((candidate) => candidate.instrument.id === track?.instrument));
  const group = $derived(voice?.group === undefined ? undefined : song.routing.groups?.find((candidate) => candidate.strip.id === voice.group));
  /** The return channel on `send`; undefined until it is opened. */
  const ret = $derived(song.routing.returns.find((entry) => entry.send === send));
  const chain = $derived<Chain | null>(target === 'master' ? { kind: 'master' }
    : target === 'return' ? { kind: 'return', send }
    : target === 'group' ? (group ? { kind: 'group', group: group.strip.id } : null)
    : voice ? { kind: 'voice', instrument: voice.instrument.id } : null);
  const items = $derived(target === 'master' ? song.routing.master : target === 'return' ? ret?.effects ?? [] : target === 'group' ? group?.effects ?? [] : voice?.effects ?? []);
  const effects = moduleDescriptors.filter((module) => module.block.family === 'effect')
    .sort((a, b) => rankOf(a.id) - rankOf(b.id) || a.name.localeCompare(b.name));
  /** One of each effect per chain: a second copy only doubles a pass. */
  const available = $derived(effects.filter((module) => !items.some((item) => item.module === module.id)));
  /** Screw slot angles, fixed per corner so they don't all line up. */
  const SCREWS = [['tl', '24deg'], ['tr', '62deg'], ['bl', '108deg'], ['br', '151deg']] as const;
  /** Cord geometry, as in the CSS: the board's right margin, the gap
   * between pedals, and the jacks' distance from the top (in) and bottom
   * (out) of a pedal or port. The cords run down the right side. */
  const SIDE = 30;
  const GAP = 32;
  const PEDAL_JACK = 48;
  const PORT_JACK = 22;
  let boardWidth = $state(0);
  let tailHeight = $state(0);

  const duplicateReturns = $derived.by(() => {
    if (target !== 'voice' || !voice) return new Set<string>();
    const controls = workspace.parameters(song.routing.mixer);
    return new Set(song.routing.returns.flatMap((entry) => entry.effects
      .filter(() => controls.some((value) => value.id === `ch${voice.channel + 1}_send_${SEND_LETTERS[entry.send]}` && value.value > 0))
      .map((pedal) => pedal.module)));
  });
  let choosing = $state(false);
  let dragged = $state<{ pointer: number; from: number; to: number } | null>(null);
  let notice = $state('');
  /** A block's current params; reads `song` so it follows every edit. */
  const valuesOf = (block: number) => song.params && workspace.parameters(block);
  let rejection = $state('');
  let duplicateWarning = $state('');
  let list: HTMLDivElement;

  async function edit(command: DocumentCommand, message: string) {
    rejection = '';
    if (busy) return false;
    const placement = workspace.preview(command);
    if (!placement.valid) {
      rejection = placement.reason;
      return false;
    }
    const applied = await onGraph(command);
    if (applied) notice = message;
    return applied;
  }

  /** A return holds one pedal: choosing another swaps it in place, and the
   * first choice opens the return channel. */
  async function setReturnPedal(module: string) {
    const [id] = freshIds(song, 1);
    const block = { id: id!, module };
    const old = ret?.effects[0];
    const place: DocumentCommand = !ret ? { type: 'addReturn', send, block }
      : old ? { type: 'batch', commands: [{ type: 'removeBlock', block: old.id }, { type: 'insertBlock', chain: { kind: 'return', send }, index: 0, block }] }
      : { type: 'insertBlock', chain: { kind: 'return', send }, index: 0, block };
    const commands: DocumentCommand[] = [place];
    if (module === 'confu.eq') {
      for (const band of [1, 3, 6, 8]) commands.push({ type: 'setParam', block: block.id, param: `b${band}_on`, value: 1 });
    }
    const name = descriptor(module).name;
    if (await edit({ type: 'batch', commands }, ret ? `Return ${letterOf(send)} is now ${name}` : `Return ${letterOf(send)} opened with ${name}`)) choosing = false;
  }

  // A new return opens straight onto the pedal list.
  $effect(() => { if (target === 'return' && !ret) choosing = true; });

  async function closeReturn() {
    if (!ret) return;
    if (await edit({ type: 'removeReturn', send }, `Return ${letterOf(send)} closed`)) onTarget('master');
  }

  async function add(modules: string[]) {
    if (target === 'return') {
      if (modules[0]) await setReturnPedal(modules[0]);
      return;
    }
    if (!chain) return;
    const destination = chain;
    const ids = freshIds(song, modules.length);
    const commands = modules.filter((module) => available.some((entry) => entry.id === module)).map((module, i): DocumentCommand => ({
      type: 'insertBlock', chain: destination, index: items.length + i, block: { id: ids[i]!, module },
    }));
    for (const command of [...commands]) {
      if (command.type === 'insertBlock' && command.block.module === 'confu.eq') {
        for (const band of [1, 3, 6, 8]) {
          commands.push({ type: 'setParam', block: command.block.id, param: `b${band}_on`, value: 1 });
        }
      }
    }
    const duplicates = modules.filter((module) => duplicateReturns.has(module)).map((module) => descriptor(module).name);
    const message = duplicates.length ? `This track already sends to ${duplicates.join(' and ')}. The insert adds another pass.`
      : 'Effect added';
    if (await edit({ type: 'batch', commands }, message)) {
      duplicateWarning = duplicates.length ? message : '';
      choosing = false;
    }
  }

  function move(index: number, targetIndex: number) {
    const item = items[index];
    if (!chain || !item || index === targetIndex || !items[targetIndex]) return;
    void edit({ type: 'moveBlock', block: item.id, chain, index: targetIndex }, `Moved to position ${targetIndex + 1}`);
  }

  function movePointer(event: PointerEvent) {
    if (dragged?.pointer !== event.pointerId) return;
    const targets = Array.from(list.querySelectorAll<HTMLElement>('[data-board-slot]'));
    const index = targets.findIndex((element) => event.clientY < element.getBoundingClientRect().bottom);
    dragged.to = index < 0 ? items.length - 1 : index;
  }
</script>

<div class="st-fx-targets" role="group" aria-label="Pedalboard target">
  <button type="button" class="gb-text-key" aria-pressed={target === 'voice'} onclick={() => { onTarget('voice'); choosing = false; rejection = ''; }}>Track</button>
  {#if target === 'return'}
    <button type="button" class="gb-text-key" aria-pressed="true">Return {letterOf(send)}</button>
  {/if}
  {#if group}
    <button type="button" class="gb-text-key" aria-pressed={target === 'group'} onclick={() => { onTarget('group'); choosing = false; rejection = ''; }}>Group</button>
  {/if}
  <button type="button" class="gb-text-key" aria-pressed={target === 'master'} onclick={() => { onTarget('master'); choosing = false; rejection = ''; }}>Master</button>
</div>

<!-- The panel header names the track; only a group's Ungroup and a shared kit's note stay here. -->
{#if target === 'group' && group && onUngroup}
  <div class="st-panel-chip"><strong>{group.name} group inserts</strong>
    <button type="button" class="gb-text-key" disabled={busy} onclick={() => onUngroup?.(group.strip.id)}>Ungroup</button></div>
{:else if target === 'return' && ret}
  <div class="st-panel-chip"><strong>Return {letterOf(send)} · one pedal, fully wet</strong>
    <button type="button" class="gb-text-key" disabled={busy} onclick={() => void closeReturn()}>Close return</button></div>
{:else if target === 'voice' && track && song.tracks.filter((candidate) => candidate.instrument === track?.instrument).length > 1}
  <div class="st-panel-chip"><span class="value-11">Shared kit inserts</span></div>
{/if}

<div class="cf-pedal-board" bind:clientWidth={boardWidth}>
  <div class="cf-pedal-board-port cf-pedal-board-port--in">
    <span class="cf-pedal-jack cf-pedal-jack--out is-plugged" aria-hidden="true"></span>
    <span class="cf-pedal-board-port-name">{target === 'master' ? 'Master bus' : target === 'return' ? `Send ${letterOf(send)}` : target === 'group' ? 'Group bus in' : 'Instrument out'}</span>
    {#if target === 'voice' && track}<span class="cf-pedal-board-port-sub">{track.name}</span>{/if}
  </div>
  <div class="cf-pedal-board-list" bind:this={list}>
    {#each items as item, index (item.id)}
      {@const definition = blockDescriptor(item.module)}
      {@const punch = item.module === 'confu.punch'}
      {@const face = faceOf(item.module)}
      {@const tone = target === 'voice' && track ? toneOf(track) : 'ink'}
      {@const layout = layoutOf(item.module, definition.block.controls)}
      {@const focus = focusOf(item.module)}
      {@render cord(index === 0 ? PORT_JACK : PEDAL_JACK, PEDAL_JACK)}
      <div class="cf-pedal-board-item" class:gb-drop-target={dragged?.to === index && dragged.from !== index} data-board-slot>
        <article class="cf-pedal" data-effect={item.module} data-pedal={PRINTS[item.module]} data-track={tone === 'ink' ? undefined : 'track'} style:--cf-pedal-light={tone === 'ink' ? undefined : light(tone)}
          class:is-lifted={dragged?.from === index} class:is-bypassed={item.bypass} class:is-missing={definition.missing}
          aria-label={`${definition.name}, slot ${index + 1}, ${item.bypass ? 'bypassed' : 'on'}`}>
          <span class="cf-pedal-jack cf-pedal-jack--in is-plugged" aria-hidden="true"></span>
          <span class="cf-pedal-jack cf-pedal-jack--out is-plugged" aria-hidden="true"></span>
          <div class="cf-pedal-face" class:is-dark={DARK_PRINTS.has(PRINTS[item.module] ?? '')}>
            <figure class="cf-pedal-art" aria-hidden="true">{#if face}<img src={face} alt="" width="240" height="360" loading="lazy" decoding="async" style:object-position={`${focus * 100}% 0`} />{/if}</figure>
            {#each SCREWS as [corner, angle] (corner)}<span class={`cf-screw cf-pedal-screw cf-pedal-screw--${corner}`} style:--cf-a={angle} aria-hidden="true"></span>{/each}
            <header class="cf-pedal-head">
              <button type="button" class="cf-pedal-grip" aria-label={`Reorder ${definition.name}`} disabled={busy || items.length < 2}
                onpointerdown={(event) => {
                  if (event.button !== 0) return;
                  event.currentTarget.setPointerCapture(event.pointerId);
                  dragged = { pointer: event.pointerId, from: index, to: index };
                }} onpointermove={movePointer} onpointercancel={() => { dragged = null; }}
                onpointerup={(event) => {
                  if (dragged?.pointer !== event.pointerId) return;
                  const to = dragged.to;
                  dragged = null;
                  move(index, to);
                }}
                onkeydown={(event) => {
                  if (event.altKey && ['ArrowUp', 'ArrowDown'].includes(event.key)) {
                    event.preventDefault();
                    event.stopPropagation();
                    move(index, index + (event.key === 'ArrowUp' ? -1 : 1));
                  }
                }}><svg viewBox="0 0 16 16" aria-hidden="true"><g fill="currentColor">{#each [3.5, 8, 12.5] as y (y)}<circle cx="5.5" cy={y} r="1.5" /><circle cx="10.5" cy={y} r="1.5" />{/each}</g></svg></button>
              {#if !punch && !definition.missing}
                <div class="cf-pedal-presets">
                  <PresetBar block={item.id} module={item.module} label={definition.name} compact {busy} {onCommand}
                    values={valuesOf(item.id)} onNotice={(message) => { notice = message.toLowerCase(); }} />
                </div>
              {/if}
              <span class="cf-pedal-slot" aria-label={`Slot ${index + 1}`}>#{index + 1}</span>
              <button type="button" class="cf-pedal-remove" aria-label={`Remove ${definition.name}`} disabled={busy}
                onclick={() => void edit({ type: 'removeBlock', block: item.id }, `${definition.name} removed`)}><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4L12 12M12 4L4 12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg></button>
              <div class="cf-pedal-title"><strong class="cf-pedal-name">{definition.name}</strong><span class="cf-pedal-kind">{KINDS[item.module] ?? 'Effect'}</span></div>
            </header>
            {#if layout.hero && !definition.missing && !punch}
              {@const control = paramControl(workspace, item.id, item.module, layout.hero.id, captionOf(item.module, layout.hero.id), tone)}
              <div class="cf-pedal-hero" style:--cf-at-x={layout.hero.at[0]} style:--cf-at-y={layout.hero.at[1]}>
                {@render knob(control, false)}
              </div>
            {/if}
            {#snippet punchHold(id: 'repeat' | 'tape')}
              <HoldButton label={id === 'repeat' ? 'Repeat' : 'Tape stop'} onHold={(pressed, source) => onPunch(item.id, id, pressed, source)} />
            {/snippet}
            {#snippet knobs(stack: boolean)}
              <div class="cf-pedal-knobs" class:is-stack={stack}>
                {#each item.module === 'confu.eq' ? eqKnobs(item.id) : layout.knobs as id (id)}
                  {@render knob(paramControl(workspace, item.id, item.module, id, captionOf(item.module, id), tone), false)}
                {/each}
              </div>
            {/snippet}
            <div class="cf-pedal-window" class:is-stacked={layout.stack}>
              {#if definition.missing}
                <p class="cf-pedal-missing cf-pedal-decal" role="note">Made with a newer version (<code>{item.module}</code>). The sound passes
                  through, and its settings stay saved with the song.</p>
              {:else if layout.stack}
                {@render knobs(true)}
              {:else if punch && layout.hero}
                <!-- The two hold pads flank the big target knob, played with two hands. -->
                <div class="cf-punch-deck">
                  {@render punchHold('repeat')}
                  <div class="cf-pedal-hero">
                    {@render knob(paramControl(workspace, item.id, item.module, layout.hero.id, captionOf(item.module, layout.hero.id), tone), false)}
                  </div>
                  {@render punchHold('tape')}
                </div>
              {/if}
            </div>
            {#if !definition.missing && !layout.stack && layout.knobs.length}{@render knobs(false)}{/if}
            {#if item.module === 'confu.eq'}
              <div class="cf-pedal-fn cf-pedal-screen">
                <EqScreen name={definition.name} spectrum={spectra[item.id]} values={eqValues(item.id, song)} curve={eqCurve(item.id, song)} selected={eqBand[item.id] ?? 3}
                  onSelect={(band) => { eqBand = { ...eqBand, [item.id]: band }; }} onSet={(values) => eqSet(item.id, values)}
                  onHold={(held) => onActive(paramControl(workspace, item.id, 'confu.eq', 'output', 'Out', 'ink'), held)} />
              </div>
            {/if}
            {#if item.module === 'confu.ducker'}
              <div class="cf-pedal-fn cf-pedal-screen">
                <DuckCurve name={definition.name} params={duckParams(item.id)} tempo={song.tempo} {tick} {playing} gain={reductions[item.id] === undefined ? undefined : Math.pow(10, -reductions[item.id]! / 20)}
                  onDrag={(values) => duckDrag(item.id, values)} onHold={(held) => onActive(duckControl(item.id, 'depth'), held)} />
                <label class="cf-pedal-trigger"><span>Trigger</span>
                  <select value={item.key ?? ''} disabled={busy} aria-label={`${definition.name} trigger`} use:dragSelect
                    onchange={(event) => void setDuckKey(item.id, event.currentTarget.value === '' ? null : Number(event.currentTarget.value))}>
                    <option value="">Beat</option>
                    {#each song.tracks as lane (lane.id)}<option value={lane.id}>{lane.name} notes</option>{/each}
                  </select></label>
              </div>
            {/if}
            {#if item.module === 'confu.echo'}
              {@const on = echoHeads(item.id)}
              <div class="cf-pedal-fn cf-pedal-decal cf-pedal-keys">
                <div class="cf-echo-heads" role="radiogroup" aria-label={`${definition.name} mode`}>
                  <span class="label-11">Mode</span>
                  {#each ['Tape', 'BBD'] as mode, index (mode)}
                    <button type="button" class="cf-echo-head" role="radio" aria-checked={echoMode(item.id) === index} disabled={busy}
                      onclick={() => setEchoMode(item.id, index)}>{mode}</button>
                  {/each}
                </div>
                <div class="cf-echo-heads" role="group" aria-label={`${definition.name} heads`}>
                  <span class="label-11">Heads</span>
                  {#each [0, 1, 2] as head (head)}
                    <button type="button" class="cf-echo-head" aria-pressed={(on & (1 << head)) !== 0} disabled={busy}
                      aria-label={`Head ${head + 1}`} onclick={() => toggleHead(item.id, head)}>{head + 1}</button>
                  {/each}
                </div>
              </div>
            {/if}
            {#if item.module === 'confu.compressor'}{@render lamps(item.id, definition.name, 2)}{/if}
            {#if punch}
              <div class="cf-pedal-fn cf-pedal-decal cf-pedal-keys">
                <div class="gb-punch-sliders">
                  {#each ['filter', 'crush'] as param (param)}
                    {@const id = param as 'filter' | 'crush'}
                    {@const def = definition.params.find((entry) => entry.id === id)!}
                    <label><span>{def.name}</span>
                      <input type="range" min={def.min} max={def.max} step=".01"
                        value={performanceValues[`${item.id}:${id}`] ?? song.params[item.id]?.[id] ?? def.default}
                        oninput={(event) => onPerformanceParam(item.id, id, event.currentTarget.valueAsNumber)} />
                    </label>
                  {/each}
                </div>
              </div>
            {/if}
            <div class="cf-pedal-foot" hidden={definition.missing}>
              <span class="cf-pedal-state">
                <span class="cf-pedal-led" class:is-on={!item.bypass} class:is-tripped={tripped.has(item.id)}
                  class:is-recovering={recovering.has(item.id)} aria-hidden="true"></span>
                <span class="cf-pedal-legend">{item.bypass ? 'OFF' : 'ON'}</span>
                {#if TRAILS.has(item.module)}
                  <!-- The trails switch: a bypass lets the tail ring out, or cuts it (the default). -->
                  <button type="button" class="cf-pedal-trails" aria-pressed={!!item.trails} disabled={busy}
                    title="Bypass lets the echoes ring out" aria-label={`${definition.name} trails`}
                    onclick={() => void edit({ type: 'setTrails', block: item.id, trails: !item.trails },
                      `${definition.name} trails ${item.trails ? 'off' : 'on'}`)}>Trails</button>
                {/if}
              </span>
              <button type="button" class="cf-pedal-footswitch" aria-pressed={!item.bypass} aria-label={`${definition.name} on`} disabled={busy}
                onclick={() => void (tripped.has(item.id) && onSwitchOn ? onSwitchOn(item.id)
                  : edit({ type: 'setBypass', block: item.id, bypass: !item.bypass }, `${definition.name} ${item.bypass ? 'on' : 'bypassed'}`))}><span class="cf-pedal-footswitch-cap" aria-hidden="true"></span></button>
              {#if layout.foot && !definition.missing}
                {@render knob(paramControl(workspace, item.id, item.module, layout.foot, captionOf(item.module, layout.foot), tone), BLENDS.has(layout.foot))}
              {/if}
            </div>
          </div>
        </article>
      </div>
    {/each}
    {#if !items.length}
      <div class="cf-board-empty"><span class="ui-13">{#if target === 'return'}No pedal yet. Choose one; each channel's send to {letterOf(send)} feeds it.{:else}No inserts. The signal goes straight through{target === 'voice' ? '; the sends to the returns live on the mixer' : ''}.{/if}</span></div>
    {/if}
  </div>
  <!-- On the master the cord runs past the tail into the limiter's input. -->
  {#if items.length || target === 'master'}{@render cord(items.length ? PEDAL_JACK : PORT_JACK, tailHeight + (target === 'master' ? GAP + PEDAL_JACK : PORT_JACK))}{/if}
  <div class="cf-pedal-board-tail" bind:clientHeight={tailHeight}>
  {#if duplicateWarning}<p class="ui-13">{duplicateWarning}</p>{/if}
  {#if rejection}<div class="cf-board-slot is-incompatible" role="alert">Won’t fit · {rejection}</div>{/if}
  {#if choosing}
    <div class="cf-pedal-picker" aria-label="Available pedals">
      {#each available as module (module.id)}
        {@const mini = miniOf(module.id)}
        <button type="button" class="cf-pedal-card" disabled={busy} aria-label={module.name} onclick={() => void add([module.id])}>
          <span class="cf-pedal-card-art">{#if mini}<img src={mini} alt="" width="120" height="80" />{/if}</span>
          <span class="cf-pedal-card-name">{module.name}</span>
          <span class="cf-pedal-card-type">{KINDS[module.id] ?? 'Effect'}</span>
        </button>
      {/each}
    </div>
  {/if}
  <button type="button" class="cf-pedal-board-add" disabled={busy || !chain} aria-expanded={choosing}
    onclick={() => { choosing = !choosing; rejection = ''; duplicateWarning = ''; }}>
    <span class="cf-pedal-board-add-plus" aria-hidden="true"><svg viewBox="0 0 16 16"><path d={choosing ? 'M4 4L12 12M12 4L4 12' : 'M8 3V13M3 8H13'} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" /></svg></span>
    <span class="cf-pedal-board-add-label">{choosing ? 'Close effect list' : target === 'return' ? (items.length ? 'Swap pedal' : 'Choose pedal') : 'Add effect'}</span>
  </button>
  </div>
  {#if target === 'master'}
    <!-- The final limiter: always last and always on, so it sits after the
         inserts, bolted to the board (no grip, no remove, no footswitch). -->
    {@const block = song.routing.limiter}
    {@const definition = blockDescriptor('confu.limiter')}
    {@const face = faceOf('confu.limiter')}
    <div class="cf-pedal-board-gap" aria-hidden="true"></div>
    <div class="cf-pedal-board-item is-locked">
      <article class="cf-pedal is-locked" data-effect="confu.limiter" data-pedal={PRINTS['confu.limiter']} aria-label="FireFighter limiter, the last stage, always on">
        <span class="cf-pedal-jack cf-pedal-jack--in is-plugged" aria-hidden="true"></span>
        <span class="cf-pedal-jack cf-pedal-jack--out is-plugged" aria-hidden="true"></span>
        <div class="cf-pedal-face" class:is-dark={DARK_PRINTS.has(PRINTS['confu.limiter'] ?? '')}>
          <figure class="cf-pedal-art" aria-hidden="true">{#if face}<img src={face} alt="" width="240" height="360" loading="lazy" decoding="async" style:object-position={`${focusOf('confu.limiter') * 100}% 0`} />{/if}</figure>
          {#each SCREWS as [corner, angle] (corner)}<span class={`cf-screw cf-pedal-screw cf-pedal-screw--${corner}`} style:--cf-a={angle} aria-hidden="true"></span>{/each}
          <header class="cf-pedal-head">
            <div class="cf-pedal-presets">
              <PresetBar {block} module="confu.limiter" label={definition.name} compact {busy} {onCommand}
                values={valuesOf(block)} onNotice={(message) => { notice = message.toLowerCase(); }} />
            </div>
            <span class="cf-pedal-slot">Last</span>
            <div class="cf-pedal-title"><strong class="cf-pedal-name">FireFighter</strong><span class="cf-pedal-kind">{KINDS['confu.limiter'] ?? 'Limiter'}</span></div>
          </header>
          <div class="cf-pedal-window"></div>
          <div class="cf-pedal-knobs">
            {#each layoutOf('confu.limiter', definition.block.controls).knobs as id (id)}
              {@render knob(paramControl(workspace, block, 'confu.limiter', id, captionOf('confu.limiter', id), 'ink'), false)}
            {/each}
          </div>
          {@render lamps(block, definition.name, 1)}
          <div class="cf-pedal-foot">
            <span class="cf-pedal-state">
              <span class="cf-pedal-led is-on" aria-hidden="true"></span>
              <span class="cf-pedal-legend">ALWAYS ON</span>
            </span>
          </div>
        </div>
      </article>
    </div>
    {@render cord(PEDAL_JACK, PORT_JACK)}
  {/if}
  <div class="cf-pedal-board-port cf-pedal-board-port--out">
    <span class="cf-pedal-jack cf-pedal-jack--in is-plugged" aria-hidden="true"></span>
    <span class="cf-pedal-board-port-name">{target === 'master' ? 'Main out' : target === 'return' ? 'Return fader · master' : target === 'group' ? 'Group fader · master' : 'To mixer'}</span>
  </div>
  <span class="gb-sr-only" aria-live="polite">{notice}</span>
</div>

{#snippet lamps(block: number, name: string, step: number)}
  <!-- Ten gain-reduction lamps, `step` dB each. -->
  {@const max = 10 * step}
  {@const gr = Math.max(0, Math.min(max, reductions[block] ?? 0))}
  <div class="cf-pedal-fn cf-pedal-lamps" role="meter" aria-label={`${name} gain reduction`} aria-valuemin={0} aria-valuemax={max}
    aria-valuenow={Math.round(gr * 10) / 10} aria-valuetext={`${gr.toFixed(1)} dB`}>
    <span class="cf-pedal-lamps-title label-11">Gain reduction <span class="value-11">{gr.toFixed(1)} dB</span></span>
    <span class="cf-pedal-lamps-row" aria-hidden="true">{#each Array(10) as _, i (i)}<i class="cf-pedal-lamp" class:is-on={gr >= (i + 1) * step}></i>{/each}</span>
    <span class="cf-pedal-lamps-scale" aria-hidden="true">{#each Array(10) as _, i (i)}<span>{i % 2 ? (i + 1) * step : ''}</span>{/each}</span>
  </div>
{/snippet}

{#snippet knob(control: ControlModel, blend: boolean)}
  {@const [block, param] = control.id.split(':')}
  {@const module = block === String(song.routing.limiter) ? 'confu.limiter' : items.find((item) => String(item.id) === block)?.module}
  <div class="cf-pedal-knob" class:is-blend={blend}>
    <Control control={blend ? { ...control, cap: 'var(--cf-pedal-blend-cap)' } : control} {phone} compact skin={module && param ? deviceCap(module, param) : undefined}
      onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
  </div>
{/snippet}

{#snippet cord(from: number, to: number)}
  <div class="cf-pedal-board-gap" aria-hidden="true">
    {#if boardWidth}
      {@const d = cordPath(boardWidth - SIDE, from, GAP, to)}
      <svg class="cf-pedal-board-cord" width={boardWidth} height={from + GAP + to} style:top={`${-from}px`}><path class="cord" {d} /><path class="sheen" {d} /></svg>
    {/if}
  </div>
{/snippet}
