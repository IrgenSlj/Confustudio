<script lang="ts">
  import Control from './Control.svelte';
  import EqCurve from './EqCurve.svelte';
  import { light, mixerControl, paramControl, toneOf, type ControlModel, type Track } from './controls';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { SongDocument } from '../document';

  /**
   * The mixer, in the middle of the box: one console strip directly above
   * each track key, then the two returns and the master above their pinned
   * keys. A strip holds what a hand plays live: the channel's EQ shape and
   * level on its little screen, pan, mute and solo, and a long fader. The
   * strip you touch becomes current, and the six big knobs beside the screen
   * then edit its EQ and sends. A shared kit spans its lanes until it is
   * split into one channel per drum.
   */
  let { workspace, song, track, levels, muted, solo, columns, canSplit, onSelect, onMute, onSolo, onChange, onActive, onSplit, scroller = $bindable() }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    levels: Record<number, number>;
    muted: Set<number>;
    solo: Set<number>;
    /** Track key column width, shared with the track strip. */
    columns: { width: number; gap: number };
    /** Whether a shared kit has free channels to split onto. */
    canSplit: (instrument: number) => boolean;
    onSelect: (id: number) => void;
    onMute: (lanes: Track[], immediate: boolean) => void;
    onSolo: (lanes: Track[], immediate: boolean) => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, held: boolean) => void;
    onSplit: (instrument: number) => void;
    scroller?: HTMLElement | undefined;
  } = $props();

  const mixerValues = $derived(new Map(workspace.parameters(song.routing.mixer).map(({ id, value }) => [id, value])));
  const strips = $derived(song.routing.voices
    .map((voice) => {
      const lanes = song.tracks.filter((lane) => lane.instrument === voice.instrument.id);
      const first = lanes.length ? song.tracks.indexOf(lanes[0]!) : -1;
      // A strip spans the contiguous run of its lanes from the first one.
      let span = 1;
      while (song.tracks[first + span]?.instrument === voice.instrument.id) span++;
      return { voice, lanes, first, span };
    })
    .filter(({ lanes }) => lanes.length > 0)
    .map(({ voice, lanes, first, span }) => {
      const tone = toneOf(lanes[0]!);
      const name = lanes.length > 1 ? 'Kit' : lanes[0]!.name;
      const control = (id: string, label: string) => mixerControl(workspace, song, voice.channel, id, label, tone, `${name} ${label}`);
      return {
        voice, lanes, tone, name, first, span,
        meter: voice.effects.at(-1)?.id ?? voice.instrument.id,
        gain: control('gain', 'Level'), pan: control('pan', 'Pan'),
        eq: eqSettings(voice.channel),
      };
    }));

  function eqSettings(channel: number) {
    const value = (id: string) => mixerValues.get(`ch${channel + 1}_${id}`) ?? 0;
    return {
      low: value('eq_low'), mid: value('eq_mid'), freq: value('eq_mid_freq') || 1000, high: value('eq_high'),
      lowFreq: value('eq_low_freq') || 120, q: value('eq_mid_q') || 0.8, highFreq: value('eq_high_freq') || 8000,
    };
  }

  const [delay, reverb] = $derived(song.routing.returns);
  const returns = $derived([
    { name: 'Delay', short: 'A', block: delay, fader: paramControl(workspace, song.routing.limiter, 'confu.master', 'return_a', 'Return', 'ink', 'Delay Return'),
      a: paramControl(workspace, delay, 'confu.delay', 'time', 'Time', 'ink', 'Delay Time'),
      b: paramControl(workspace, delay, 'confu.delay', 'feedback', 'Fdbk', 'ink', 'Delay Feedback') },
    { name: 'Reverb', short: 'B', block: reverb, fader: paramControl(workspace, song.routing.limiter, 'confu.master', 'return_b', 'Return', 'ink', 'Reverb Return'),
      a: paramControl(workspace, reverb, 'confu.reverb', 'size', 'Size', 'ink', 'Reverb Size'),
      b: paramControl(workspace, reverb, 'confu.reverb', 'decay', 'Decay', 'ink', 'Reverb Decay') },
  ]);
  const master = $derived(paramControl(workspace, song.routing.limiter, 'confu.master', 'gain', 'Master', 'ink', 'Master Level'));
  const masterId = $derived(song.routing.master.at(-1)?.id ?? song.routing.limiter);
</script>

{#snippet meter(value: number, name: string)}
  <span class="cx-meter" role="meter" aria-label={name} aria-valuemin={0} aria-valuemax={1} aria-valuenow={value}>
    {#each Array(16) as _, i (i)}<i class:is-on={16 - i <= value * 16} class:is-hot={i < 3}></i>{/each}
  </span>
{/snippet}

{#snippet fader(control: ControlModel, meter: number | undefined)}
  <Control {control} phone={false} fader compact length="var(--fader-len)" {meter}
    onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
{/snippet}

{#snippet knob(control: ControlModel)}
  <Control {control} phone={false} compact onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
{/snippet}

<div class="cx-mixer-area" class:is-narrow={columns.width < 80} style:--col={`${columns.width}px`} style:--col-gap={`${columns.gap}px`}>
  <div class="cx-console-rail" bind:this={scroller}>
  <section class="cx-console" aria-label="Mixer channels" style:--lanes={song.tracks.length}>
    {#each strips as strip (strip.voice.instrument.id)}
      {@const current = strip.lanes.some((lane) => lane.id === track?.id)}
      {@const isMuted = strip.lanes.every((lane) => muted.has(lane.id))}
      {@const isSolo = strip.lanes.some((lane) => solo.has(lane.id))}
      <div class="cx-strip-ch" class:is-current={current} class:is-off={isMuted} class:is-wide={strip.lanes.length > 1} style:--cf-led={light(strip.tone)}
        style:grid-column={`${strip.first + 1} / span ${strip.span}`} role="group" aria-label={`${strip.name} channel`}>
        <button type="button" class="cx-ch-screen cf-screen" aria-label={`${strip.name}: edit EQ and sends with the screen knobs`}
          aria-pressed={current} onclick={() => onSelect(current ? track!.id : strip.lanes[0]!.id)}>
          <span class="cx-ch-head cf-doto"><b>{strip.name.toUpperCase()}</b><i>{String(strip.voice.channel + 1).padStart(2, '0')}</i></span>
          <EqCurve {workspace} settings={strip.eq} compact />
        </button>
        {#if strip.lanes.length > 1}
          <button type="button" class="cx-split cx-screen-key" disabled={!canSplit(strip.voice.instrument.id)}
            title="Give every drum in the kit its own mixer channel" onclick={() => onSplit(strip.voice.instrument.id)}>Split kit</button>
        {/if}
        <div class="cx-ch-pan">{@render knob(strip.pan)}</div>
        <div class="cx-ms">
          <button type="button" class="is-mute" aria-pressed={isMuted} aria-label={`Mute ${strip.name} channel`} onclick={(event) => onMute(strip.lanes, event.shiftKey)}>M</button>
          <button type="button" class="is-solo" aria-pressed={isSolo} aria-label={`Solo ${strip.name} channel`} onclick={(event) => onSolo(strip.lanes, event.shiftKey)}>S</button>
        </div>
        {@render fader(strip.gain, levels[strip.meter] ?? 0)}
      </div>
      {#each strip.lanes.slice(strip.span) as lane (lane.id)}
        <div class="cx-strip-ch is-shared-link" style:grid-column={song.tracks.indexOf(lane) + 1}>
          <button type="button" class="cx-shared-link cx-screen-key" aria-label={`Select ${lane.name}, shared kit channel`} onclick={() => onSelect(lane.id)}>Kit {String(strip.voice.channel + 1).padStart(2, '0')}</button>
        </div>
      {/each}
    {/each}
  </section>
  </div>
  <section class="cx-console-pinned" aria-label="Returns and master">
    {#each returns as bus (bus.name)}
      <div class="cx-strip-ch is-bus" data-return={bus.name} role="group" aria-label={`${bus.name} return`}>
        <div class="cx-ch-screen cf-screen is-static"><span class="cx-ch-head cf-doto"><b>{bus.name.toUpperCase()}</b><i>{bus.short}</i></span></div>
        <div class="cx-ch-bus">{@render knob(bus.a)}{@render knob(bus.b)}</div>
        {@render fader(bus.fader, levels[bus.block] ?? 0)}
      </div>
    {/each}
    <div class="cx-strip-ch is-master" role="group" aria-label="Master">
      <div class="cx-ch-screen cf-screen is-static"><span class="cx-ch-head cf-doto"><b>MASTER</b><i>LR</i></span>{@render meter(levels[masterId] ?? 0, 'Output level')}</div>
      {@render fader(master, levels[masterId] ?? 0)}
    </div>
  </section>
</div>
