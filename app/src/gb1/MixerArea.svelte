<script lang="ts">
  import Control from './Control.svelte';
  import EqCurve from './EqCurve.svelte';
  import { light, mixerControl, paramControl, toneOf, type ControlModel, type Track } from './controls';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { SongDocument } from '../document';

  /**
   * The mixer, in the middle of the box: one console strip directly above
   * its track keys (a drum kit's strip spans its lanes), then the two
   * returns and the master above their pinned keys. Each strip, top to
   * bottom: EQ curve and meter, HI / MID / LO, sends, pan, mute and solo,
   * fader. The curve is the mixer's exact response, computed in Rust.
   */
  let { workspace, song, track, levels, muted, solo, columns, onSelect, onMute, onSolo, onChange, onActive, onEq, scroller = $bindable() }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    levels: Record<number, number>;
    muted: Set<number>;
    solo: Set<number>;
    /** Track key column width, shared with the track strip. */
    columns: { width: number; gap: number };
    onSelect: (id: number) => void;
    onMute: (lanes: Track[], immediate: boolean) => void;
    onSolo: (lanes: Track[], immediate: boolean) => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, held: boolean) => void;
    /** A strip's EQ was touched: the screen shows that channel's EQ. */
    onEq: (lane: Track) => void;
    scroller?: HTMLDivElement | undefined;
  } = $props();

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
        gain: control('gain', 'Level'), pan: control('pan', 'Pan'),
        sendA: control('send_a', 'Dly'), sendB: control('send_b', 'Rev'),
        high: control('eq_high', 'Hi'), mid: control('eq_mid', 'Mid'), low: control('eq_low', 'Lo'),
        eq: eqSettings(voice.channel),
      };
    }));

  function eqSettings(channel: number) {
    const params = workspace.parameters(song.routing.mixer);
    const value = (id: string) => params.find((p) => p.id === `ch${channel + 1}_${id}`)?.value ?? 0;
    return { low: value('eq_low'), mid: value('eq_mid'), freq: value('eq_mid_freq') || 1000, high: value('eq_high') };
  }

  const [delay, reverb] = $derived(song.routing.returns);
  const returns = $derived([
    { name: 'Delay', fader: paramControl(workspace, song.routing.limiter, 'confu.master', 'return_a', 'Return', 'ink', 'Delay Return'),
      a: paramControl(workspace, delay, 'confu.delay', 'time', 'Time', 'ink', 'Delay Time'),
      b: paramControl(workspace, delay, 'confu.delay', 'feedback', 'Fdbk', 'ink', 'Delay Feedback') },
    { name: 'Reverb', fader: paramControl(workspace, song.routing.limiter, 'confu.master', 'return_b', 'Return', 'ink', 'Reverb Return'),
      a: paramControl(workspace, reverb, 'confu.reverb', 'size', 'Size', 'ink', 'Reverb Size'),
      b: paramControl(workspace, reverb, 'confu.reverb', 'decay', 'Decay', 'ink', 'Reverb Decay') },
  ]);
  const master = $derived(paramControl(workspace, song.routing.limiter, 'confu.master', 'gain', 'Master', 'ink', 'Master Level'));
  const masterId = $derived(song.routing.master.at(-1)?.id ?? song.routing.limiter);
</script>

{#snippet meter(value: number, name: string)}
  <span class="cx-meter" role="meter" aria-label={name} aria-valuemin={0} aria-valuemax={1} aria-valuenow={value}>
    {#each Array(10) as _, i (i)}<i class:is-on={10 - i <= value * 10} class:is-hot={i < 2}></i>{/each}
  </span>
{/snippet}

{#snippet knob(control: ControlModel, eqLane?: Track)}
  <Control {control} phone={false} compact
    onChange={(value) => { onChange(control, value); if (eqLane) onEq(eqLane); }}
    onActive={(held) => { onActive(control, held); if (eqLane && held) onEq(eqLane); }} />
{/snippet}

<div class="cx-mixer-area" style:--col={`${columns.width}px`} style:--col-gap={`${columns.gap}px`}>
  <div class="cx-console-rail" bind:this={scroller}>
  <section class="cx-console" aria-label="Mixer channels" style:--lanes={song.tracks.length}>
    {#each strips as strip (strip.voice.instrument.id)}
      {@const current = strip.lanes.some((lane) => lane.id === track?.id)}
      {@const isMuted = strip.lanes.every((lane) => muted.has(lane.id))}
      {@const isSolo = strip.lanes.some((lane) => solo.has(lane.id))}
      <div class="cx-strip-ch" class:is-current={current} class:is-wide={strip.span > 1} style:--cf-led={light(strip.tone)}
        style:grid-column={`${strip.first + 1} / span ${strip.span}`} role="group" aria-label={`${strip.name} channel`}>
        <button type="button" class="cx-ch-screen cf-screen" aria-label={`${strip.name} EQ on the screen`} onclick={() => onEq(strip.lanes[0]!)}>
          <EqCurve {workspace} settings={strip.eq} compact />
          {@render meter(levels[strip.voice.instrument.id] ?? 0, `${strip.name} level`)}
        </button>
        <div class="cx-ch-eq">
          {@render knob(strip.high, strip.lanes[0])}
          {@render knob(strip.mid, strip.lanes[0])}
          {@render knob(strip.low, strip.lanes[0])}
        </div>
        <div class="cx-ch-sends">
          {@render knob(strip.sendA)}
          {@render knob(strip.sendB)}
        </div>
        {@render knob(strip.pan)}
        <div class="cx-ms">
          <button type="button" aria-pressed={isMuted} aria-label={`Mute ${strip.name} channel`} onclick={(event) => onMute(strip.lanes, event.shiftKey)}>M</button>
          <button type="button" aria-pressed={isSolo} aria-label={`Solo ${strip.name} channel`} onclick={(event) => onSolo(strip.lanes, event.shiftKey)}>S</button>
        </div>
        <Control control={strip.gain} phone={false} fader compact onChange={(value) => onChange(strip.gain, value)} onActive={(held) => onActive(strip.gain, held)} />
        <button type="button" class="cx-channel-name label-11" aria-label={`Select ${strip.name}`} onclick={() => onSelect(strip.lanes[0]!.id)}>{strip.name}</button>
      </div>
    {/each}
  </section>
  </div>
  <section class="cx-console-pinned" aria-label="Returns and master">
    {#each returns as bus (bus.name)}
      <div class="cx-strip-ch is-bus" role="group" aria-label={`${bus.name} return`}>
        <div class="cx-ch-screen cf-screen is-static"><span class="cf-doto cf-doto--13">{bus.name.toUpperCase().slice(0, 3)}</span></div>
        <div class="cx-ch-eq">{@render knob(bus.a)}{@render knob(bus.b)}</div>
        <Control control={bus.fader} phone={false} fader compact onChange={(value) => onChange(bus.fader, value)} onActive={(held) => onActive(bus.fader, held)} />
        <span class="cx-channel-name label-11">{bus.name}</span>
      </div>
    {/each}
    <div class="cx-strip-ch is-master" role="group" aria-label="Master">
      <div class="cx-ch-screen cf-screen is-static">{@render meter(levels[masterId] ?? 0, 'Output level')}</div>
      <Control control={master} phone={false} fader compact onChange={(value) => onChange(master, value)} onActive={(held) => onActive(master, held)} />
      <span class="cx-channel-name label-11">Master</span>
    </div>
  </section>
</div>
