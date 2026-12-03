<script lang="ts">
  import Control from './Control.svelte';
  import HoldButton from './HoldButton.svelte';
  import TrackChip from './TrackChip.svelte';
  import { freshIds } from './studio-document';
  import { paramControl, toneOf, type ControlModel, type Track } from './controls';
  import { blockDescriptor, descriptor, moduleDescriptors, toNormalized } from '../params';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { Chain, DocumentCommand, SongDocument } from '../document';
  import gripIcon from './design/icons/grip.svg';
  import delayIcon from './design/icons/delay.svg';
  import reverbIcon from './design/icons/reverb.svg';
  import pedalIcon from './design/icons/pedal.svg';
  import PresetBar from './PresetBar.svelte';
  import DuckCurve from './DuckCurve.svelte';
  import EqScreen from './EqScreen.svelte';
  import type { DuckParams } from './duck';

  let { workspace, song, track, target, phone, busy, performanceValues, reductions = {}, spectra = {}, tick = 0, playing = false, onTarget, onUngroup, onGraph, onChange, onActive, onPunch, onPerformanceParam, onCommand }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    target: 'voice' | 'group' | 'master';
    phone: boolean;
    busy: boolean;
    performanceValues: Record<string, number>;
    onTarget: (target: 'voice' | 'group' | 'master') => void;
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
  } = $props();

  const captions: Record<string, string> = {
    feedback: 'Fdbk', damping: 'Damp', repeat_div: 'Div', tape_time: 'Time', pre_delay: 'Pre',
    suppress: 'Press', output: 'Out', regime: 'Regime', sc_hpf: 'HPF', shape: 'Curve', intensity: 'Intens',
  };
  /** Fabulous EQ: the band each pedal's knobs follow (view state). */
  let eqBand = $state<Record<number, number>>({});
  const EQ_CAPTIONS: Record<string, string> = { freq: 'Freq', gain: 'Gain', slope: 'Slope', q: 'Q' };
  function eqKnobs(block: number): string[] {
    const band = (eqBand[block] ?? 3) + 1;
    const cut = band === 1 || band === 8;
    return [`b${band}_freq`, cut ? `b${band}_slope` : `b${band}_gain`, `b${band}_q`, 'output'];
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
  /** Marsattack's heads: the `heads` param's positions as head bits, the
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
  const chain = $derived<Chain | null>(target === 'master' ? { kind: 'master' }
    : target === 'group' ? (group ? { kind: 'group', group: group.strip.id } : null)
    : voice ? { kind: 'voice', instrument: voice.instrument.id } : null);
  const items = $derived(target === 'master' ? song.routing.master : target === 'group' ? group?.effects ?? [] : voice?.effects ?? []);
  const effects = moduleDescriptors.filter((module) => module.block.family === 'effect');
  /** One of each effect per chain: a second copy only doubles a pass. */
  const available = $derived(effects.filter((module) => !items.some((item) => item.module === module.id)));
  const icons: Record<string, string> = { 'confu.delay': delayIcon, 'confu.reverb': reverbIcon };

  const duplicateReturns = $derived.by(() => {
    if (target !== 'voice' || !voice) return new Set<string>();
    const controls = workspace.parameters(song.routing.mixer);
    return new Set([['send_a', 'confu.delay'], ['send_b', 'confu.reverb']].flatMap(([send, module]) =>
      module && controls.some((value) => value.id === `ch${voice.channel + 1}_${send}` && value.value > 0) ? [module] : []));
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

  async function add(modules: string[]) {
    if (!chain) return;
    const destination = chain;
    const ids = freshIds(song, modules.length);
    const commands = modules.filter((module) => available.some((entry) => entry.id === module)).map((module, i): DocumentCommand => ({
      type: 'insertBlock', chain: destination, index: items.length + i, block: { id: ids[i]!, module },
    }));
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
    const targets = Array.from(list.querySelectorAll<HTMLElement>('[data-pedal]'));
    const index = targets.findIndex((element) => event.clientY < element.getBoundingClientRect().bottom);
    dragged.to = index < 0 ? items.length - 1 : index;
  }
</script>

<div class="st-fx-targets" role="group" aria-label="Pedalboard target">
  <button type="button" class="gb-text-key" aria-pressed={target === 'voice'} onclick={() => { onTarget('voice'); choosing = false; rejection = ''; }}>Track</button>
  {#if group}
    <button type="button" class="gb-text-key" aria-pressed={target === 'group'} onclick={() => { onTarget('group'); choosing = false; rejection = ''; }}>Group</button>
  {/if}
  <button type="button" class="gb-text-key" aria-pressed={target === 'master'} onclick={() => { onTarget('master'); choosing = false; rejection = ''; }}>Master</button>
</div>

<div class="st-panel-chip">
  {#if target === 'master'}<strong>Master inserts</strong>
  {:else if target === 'group' && group}<strong>{group.name} group inserts</strong>
    {#if onUngroup}<button type="button" class="gb-text-key" disabled={busy} onclick={() => onUngroup?.(group.strip.id)}>Ungroup</button>{/if}
  {:else if track}<TrackChip {track} {song} />
    {#if song.tracks.filter((candidate) => candidate.instrument === track?.instrument).length > 1}
      <span class="value-11">SHARED</span>
    {/if}
  {/if}
</div>

<div class="cf-board">
  <div class="cf-board-jack cf-label label-11">{target === 'master' ? 'Master bus' : target === 'group' ? 'Group bus in' : 'Instrument out'}</div>
  <div class="cf-board-list" bind:this={list}>
    {#each items as item, index (item.id)}
      {@const definition = blockDescriptor(item.module)}
      {@const punch = item.module === 'confu.punch'}
      <article class="cf-board-item" class:gb-drop-target={dragged?.to === index && dragged.from !== index} data-pedal>
        <div class="cf-pedal" data-effect={item.module} class:is-lifted={dragged?.from === index} class:is-bypassed={item.bypass}>
          <div class="cf-pedal-jack" aria-hidden="true"></div>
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
              }}><img src={gripIcon} alt="" width="16" height="16" /></button>
            <img class="cf-pedal-glyph" src={icons[item.module] ?? pedalIcon} width="16" height="16" alt="" />
            <strong class="cf-pedal-name">{definition.name}</strong>
            <span class="cf-pedal-pos value-11" aria-label={`Slot ${index + 1}`}>#{index + 1}</span>
            <button type="button" class="cf-pedal-x" aria-label={`Remove ${definition.name}`} disabled={busy}
              onclick={() => void edit({ type: 'removeBlock', block: item.id }, `${definition.name} removed`)}>×</button>
          </header>
          {#if definition.missing}
            <p class="cf-pedal-missing" role="note">Made with a newer version (<code>{item.module}</code>). The sound passes
              through, and its settings stay saved with the song.</p>
          {/if}
          <div class="cf-pedal-knobs">
            {#each punch ? ['repeat_div', 'tape_time'] : item.module === 'confu.eq' ? eqKnobs(item.id) : definition.block.controls.slice(0, 4) as id (id)}
              {@const caption = item.module === 'confu.eq' && id !== 'output' ? `${EQ_CAPTIONS[id.split('_')[1] ?? ''] ?? id} ${id.slice(1, 2)}` : captions[id] ?? id.replace('_', ' ')}
              {@const control = paramControl(workspace, item.id, item.module, id, caption, target === 'voice' && track ? toneOf(track) : 'ink')}
              <Control {control} {phone} compact onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
            {/each}
          </div>
          {#if item.module === 'confu.eq'}
            <EqScreen name={definition.name} spectrum={spectra[item.id]} values={eqValues(item.id, song)} curve={eqCurve(item.id, song)} selected={eqBand[item.id] ?? 3}
              onSelect={(band) => { eqBand = { ...eqBand, [item.id]: band }; }} onSet={(values) => eqSet(item.id, values)}
              onHold={(held) => onActive(paramControl(workspace, item.id, 'confu.eq', 'output', 'Out', 'ink'), held)} />
          {/if}
          {#if item.module === 'confu.ducker'}
            <DuckCurve name={definition.name} params={duckParams(item.id)} {tick} {playing} gain={reductions[item.id] === undefined ? undefined : Math.pow(10, -reductions[item.id]! / 20)}
              onDrag={(values) => duckDrag(item.id, values)} onHold={(held) => onActive(duckControl(item.id, 'depth'), held)} />
            <label class="cf-duck-key"><span class="label-11">Trigger</span>
              <select value={item.key ?? ''} disabled={busy} aria-label={`${definition.name} trigger`}
                onchange={(event) => void setDuckKey(item.id, event.currentTarget.value === '' ? null : Number(event.currentTarget.value))}>
                <option value="">Beat</option>
                {#each song.tracks as lane (lane.id)}<option value={lane.id}>{lane.name} notes</option>{/each}
              </select></label>
          {/if}
          {#if item.module === 'confu.echo'}
            {@const on = echoHeads(item.id)}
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
          {/if}
          {#if item.module === 'confu.compressor'}
            {@const gr = Math.max(0, Math.min(20, reductions[item.id] ?? 0))}
            <div class="cf-pedal-gr" role="meter" aria-label={`${definition.name} gain reduction`} aria-valuemin={0} aria-valuemax={20}
              aria-valuenow={Math.round(gr * 10) / 10} aria-valuetext={`${gr.toFixed(1)} dB`}>
              <span class="label-11">GR</span>
              <span class="cf-pedal-gr-track" aria-hidden="true">{#each Array(10) as _, i (i)}<i class:is-on={gr >= (i + 1) * 2}></i>{/each}</span>
              <span class="value-11">{gr.toFixed(1)}</span>
            </div>
          {/if}
          {#if punch}
            <div class="cf-pedal-foot">
              {#each ['repeat', 'tape'] as action (action)}
                {@const id = action as 'repeat' | 'tape'}
                <HoldButton label={action === 'repeat' ? 'Repeat' : 'Tape stop'}
                  onHold={(pressed, source) => onPunch(item.id, id, pressed, source)} />
              {/each}
            </div>
          {/if}
          <div class="cf-pedal-foot" hidden={definition.missing}>
            <button type="button" class="cf-footswitch" aria-pressed={!item.bypass} aria-label={`${definition.name} on`} disabled={busy}
              onclick={() => void edit({ type: 'setBypass', block: item.id, bypass: !item.bypass },
                `${definition.name} ${item.bypass ? 'on' : 'bypassed'}`)}></button>
            <span class="cf-pedal-led" class:is-on={!item.bypass} aria-hidden="true"></span>
            <span class="cf-pedal-state value-11">{item.bypass ? 'BYPASSED' : 'ON'}</span>
          </div>
          {#if !punch && !definition.missing}
            <PresetBar block={item.id} module={item.module} label={definition.name} compact {busy} {onCommand}
              values={valuesOf(item.id)} onNotice={(message) => { notice = message.toLowerCase(); }} />
          {/if}
          {#if punch}
            <div class="gb-punch-sliders">
              {#each ['filter', 'crush'] as param (param)}
                {@const id = param as 'filter' | 'crush'}
                {@const def = definition.params.find((entry) => entry.id === id)!}
                <label>{def.name}
                  <input type="range" min={def.min} max={def.max} step=".01"
                    value={performanceValues[`${item.id}:${id}`] ?? song.params[item.id]?.[id] ?? def.default}
                    oninput={(event) => onPerformanceParam(item.id, id, event.currentTarget.valueAsNumber)} />
                </label>
              {/each}
            </div>
          {/if}
        </div>
      </article>
    {/each}
    {#if !items.length}
      <div class="cf-board-empty"><span class="ui-13">No inserts. The signal goes straight through{target === 'voice' ? '; the Delay and Reverb sends live on the mixer' : ''}.</span></div>
    {/if}
  </div>
  {#if duplicateWarning}<p class="ui-13">{duplicateWarning}</p>{/if}
  {#if rejection}<div class="cf-board-slot is-incompatible" role="alert">Won’t fit · {rejection}</div>{/if}
  {#if choosing}
    <div class="gb-machine-list" aria-label="Available pedals">
      {#each available as module (module.id)}
        <button type="button" class="gb-text-key" disabled={busy} onclick={() => void add([module.id])}>{module.name}</button>
      {/each}
      {#each ['EQ', 'Filter', 'Comp', 'Drive', 'Arp', 'Chord'] as label (label)}
        <button type="button" class="gb-text-key cf-pending-zone" disabled>{label} <small>Proposed</small></button>
      {/each}
    </div>
  {/if}
  <button type="button" class="cf-board-slot is-add" disabled={busy || !chain} aria-expanded={choosing}
    onclick={() => { choosing = !choosing; rejection = ''; duplicateWarning = ''; }}>{choosing ? 'Close effect list' : '＋ Add effect'}</button>
  <div class="cf-board-jack cf-label label-11">{target === 'master' ? 'Limiter · main out' : target === 'group' ? 'Group fader · master' : 'To mixer'}</div>
  <span class="gb-sr-only" aria-live="polite">{notice}</span>
</div>
