<script lang="ts">
  import Control from './Control.svelte';
  import { light, mixerControl, paramControl, toneOf, type ControlModel, type Track } from './controls';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { SongDocument } from '../document';

  let { workspace, song, track, phone, levels, muted, solo, onSelect, onMute, onSolo, onChange, onActive }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    phone: boolean;
    levels: Record<number, number>;
    muted: Set<number>;
    solo: Set<number>;
    onSelect: (id: number) => void;
    onMute: (lanes: Track[], immediate: boolean) => void;
    onSolo: (lanes: Track[], immediate: boolean) => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, held: boolean) => void;
  } = $props();

  /** One strip per voice, in track order; a shared kit is one strip. */
  const strips = $derived(song.routing.voices
    .map((voice) => ({ voice, lanes: song.tracks.filter((lane) => lane.instrument === voice.instrument.id) }))
    .filter(({ lanes }) => lanes.length > 0)
    .sort((a, b) => song.tracks.indexOf(a.lanes[0]!) - song.tracks.indexOf(b.lanes[0]!))
    .map(({ voice, lanes }) => {
      const tone = toneOf(lanes[0]!);
      const name = lanes.length > 1 ? 'Kit' : lanes[0]!.name;
      const control = (id: string, label: string) => mixerControl(workspace, song, voice.channel, id, label, tone, `${name} ${label}`);
      return {
        voice, lanes, tone, name,
        gain: control('gain', 'Level'), pan: control('pan', 'Pan'),
        sendA: control('send_a', 'Dly'), sendB: control('send_b', 'Rev'),
      };
    }));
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

{#snippet cellControl(control: ControlModel)}
  <Control {control} {phone} cell onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
{/snippet}

<section class="cx-mixer" aria-label="Mixer channels">
  <div class="cx-mixer-channels">
    {#each strips as strip (strip.voice.instrument.id)}
      {@const current = strip.lanes.some((lane) => lane.id === track?.id)}
      {@const isMuted = strip.lanes.every((lane) => muted.has(lane.id))}
      {@const isSolo = strip.lanes.some((lane) => solo.has(lane.id))}
      <div class="cx-channel" class:is-current={current} style:--cf-led={light(strip.tone)} role="group" aria-label={`${strip.name} channel`}>
        <div class="cx-mini cf-screen">
          {@render cellControl(strip.sendA)}
          {@render cellControl(strip.sendB)}
          {@render meter(levels[strip.voice.instrument.id] ?? 0, `${strip.name} level`)}
        </div>
        <Control control={strip.pan} {phone} compact onChange={(value) => onChange(strip.pan, value)} onActive={(held) => onActive(strip.pan, held)} />
        <div class="cx-ms">
          <button type="button" aria-pressed={isMuted} aria-label={`Mute ${strip.name} channel`} onclick={(event) => onMute(strip.lanes, event.shiftKey)}>M</button>
          <button type="button" aria-pressed={isSolo} aria-label={`Solo ${strip.name} channel`} onclick={(event) => onSolo(strip.lanes, event.shiftKey)}>S</button>
        </div>
        <Control control={strip.gain} {phone} fader onChange={(value) => onChange(strip.gain, value)} onActive={(held) => onActive(strip.gain, held)} />
        <button type="button" class="cx-channel-name label-11" aria-label={`Select ${strip.name} channel`} onclick={() => onSelect(strip.lanes[0]!.id)}>{strip.name}</button>
      </div>
    {/each}
  </div>
  <div class="cx-mixer-buses">
    {#each returns as bus (bus.name)}
      <div class="cx-channel is-bus" role="group" aria-label={`${bus.name} return`}>
        <div class="cx-mini cf-screen">
          {@render cellControl(bus.a)}
          {@render cellControl(bus.b)}
        </div>
        <Control control={bus.fader} {phone} fader onChange={(value) => onChange(bus.fader, value)} onActive={(held) => onActive(bus.fader, held)} />
        <span class="cx-channel-name label-11">{bus.name}</span>
      </div>
    {/each}
    <div class="cx-channel is-master" role="group" aria-label="Master">
      <div class="cx-mini cf-screen">{@render meter(levels[masterId] ?? 0, 'Output level')}</div>
      <Control control={master} {phone} fader onChange={(value) => onChange(master, value)} onActive={(held) => onActive(master, held)} />
      <span class="cx-channel-name label-11">Master</span>
    </div>
  </div>
</section>
