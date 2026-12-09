<script lang="ts">
  /**
   * The track's colour key: a swatch of the current colour that opens a
   * small window with the design palette, Auto (the role's colour) and an
   * RGB entry for the owner's own `#rrggbb`.
   */
  import { cap, isHex, light, roleTone, toneOf, TRACK_COLOURS, type Tone, type Track } from './controls';

  let { track, onColour }: { track: Track; onColour: (colour: string | null) => void } = $props();

  let open = $state(false);
  let typing = $state(false);
  let draft = $state('');
  let error = $state(false);
  let key: HTMLButtonElement | undefined = $state();
  let popup: HTMLDivElement | undefined = $state();
  let place = $state({ left: 0, top: 'auto', bottom: 'auto' });

  const current = $derived(toneOf(track));
  const NAMES: Record<string, string> = { green: 'Green', marine: 'Marine', orange: 'Orange', ember: 'Ember', ice: 'Ice', amber: 'Amber' };
  /** The window's width (four 34 px swatches, gaps, padding), for keeping it on screen. */
  const WIDTH = 176;

  /** `#abc`, `abc`, `#aabbcc` or `aabbcc`, any case, to `#aabbcc`; else null. */
  function parse(text: string): string | null {
    let hex = text.trim().toLowerCase().replace(/^#/, '');
    if (/^[0-9a-f]{3}$/.test(hex)) hex = [...hex].map((c) => c + c).join('');
    return /^[0-9a-f]{6}$/.test(hex) ? `#${hex}` : null;
  }

  function choose(colour: string | null) {
    if (colour !== (track.colour ?? null)) onColour(colour);
    popup?.hidePopover();
  }

  /** Before it shows, the window sits over the key (under it near the top of the screen). */
  function aim(event: ToggleEvent) {
    if (event.newState !== 'open' || !key) return;
    const box = key.getBoundingClientRect();
    const left = Math.max(8, Math.min(box.left, innerWidth - WIDTH - 8));
    place = box.top > 200
      ? { left, top: 'auto', bottom: `${innerHeight - box.top + 8}px` }
      : { left, top: `${box.bottom + 8}px`, bottom: 'auto' };
  }

  function toggled(event: ToggleEvent) {
    open = event.newState === 'open';
    if (!open) { typing = false; error = false; return; }
    // Keys land on the chosen swatch, so arrows and Escape act on the window.
    popup?.querySelector<HTMLElement>('[aria-checked="true"], [aria-pressed="true"]')?.focus({ preventScroll: true });
  }

  function startTyping() {
    typing = true;
    draft = isHex(current) ? current : '';
    error = false;
  }

  function submit() {
    const hex = parse(draft);
    if (hex) choose(hex);
    else error = true;
  }

  /** Escape closes the window here, so a drawer behind does not close with it. */
  function escape(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !popup?.matches(':popover-open')) return;
    event.preventDefault();
    popup?.hidePopover();
    key?.focus({ preventScroll: true });
  }

  const focus = (input: HTMLInputElement) => { input.focus(); input.select(); };
</script>

<!-- A native popover: the top layer clears the panel's scroll clip, and
     Escape or a tap elsewhere closes it. -->
<button type="button" class="gb-text-key gb-colour-key" bind:this={key} popovertarget="gb-colour-window" aria-haspopup="dialog" aria-expanded={open}
  onkeydown={escape}
  aria-label={`Track colour: ${track.colour ? (NAMES[track.colour] ?? track.colour) : 'Auto'}`}>
  <span class="gb-colour-chip" style:--chip-cap={cap(current)} style:--chip-light={light(current)} aria-hidden="true"></span>Colour
</button>
<div id="gb-colour-window" class="gb-colour-window" popover="auto" role="dialog" aria-label="Track colour" bind:this={popup}
  style:left={`${place.left}px`} style:top={place.top} style:bottom={place.bottom} tabindex="-1" onbeforetoggle={aim} ontoggle={toggled}
  onkeydown={escape}>
  <div class="gb-colour-swatches" role="radiogroup" aria-label="Palette">
    <button type="button" role="radio" class="gb-colour-swatch is-auto" aria-checked={!track.colour} aria-label="Auto"
      title="Auto: the track's role colour" style:--chip-cap={cap(roleTone(track))} style:--chip-light={light(roleTone(track))}
      onclick={() => choose(null)}><span>A</span></button>
    {#each TRACK_COLOURS as name (name)}
      <button type="button" role="radio" class="gb-colour-swatch" aria-checked={track.colour === name} aria-label={NAMES[name]} title={NAMES[name]}
        style:--chip-cap={cap(name as Tone)} style:--chip-light={light(name as Tone)} onclick={() => choose(name)}></button>
    {/each}
    <button type="button" class="gb-colour-swatch is-rgb" aria-pressed={typing || (!!track.colour && isHex(track.colour))} aria-label="RGB"
      style:--chip-cap={isHex(current) ? current : undefined} onclick={startTyping}><span>RGB</span></button>
  </div>
  {#if typing}
    <form class="gb-colour-rgb" onsubmit={(event) => { event.preventDefault(); submit(); }}>
      <span class="gb-colour-preview" style:--chip-cap={parse(draft) ?? 'transparent'} aria-hidden="true"></span>
      <input type="text" class="gb-colour-hex" class:is-error={error} bind:value={draft} placeholder="#rrggbb" maxlength="7" spellcheck="false"
        autocomplete="off" aria-label="Hex colour" aria-invalid={error} use:focus oninput={() => { error = false; }} />
      <button type="submit" class="gb-text-key">Set</button>
    </form>
  {/if}
</div>

<style>
  .gb-colour-key { display: inline-flex; align-items: center; gap: 7px; }
  .gb-colour-chip { width: 14px; height: 14px; border-radius: 50%; background: var(--chip-cap); box-shadow: inset 0 0 0 1px #0000002e, 0 0 0 2px var(--screen), 0 0 0 3px var(--chip-light); }
  .gb-colour-window:not(:popover-open) { display: none; }
  .gb-colour-window { position: fixed; right: auto; margin: 0; width: max-content; border: 0; display: grid; gap: 8px; padding: 10px; border-radius: 8px;
    background: var(--screen); box-shadow: var(--shadow-screen), 0 12px 24px -8px #000000b0; }
  .gb-colour-swatches { display: grid; grid-template-columns: repeat(4, 34px); gap: 6px; }
  .gb-colour-swatch { width: 34px; height: 34px; padding: 0; border: 0; border-radius: 6px; cursor: pointer; background: var(--chip-cap, var(--ink-700));
    box-shadow: inset 0 -10px 0 -6px var(--chip-light, transparent), inset 0 0 0 1px #ffffff1f; color: var(--milk-50); font-family: var(--font-label); font-size: 10px; font-weight: 750; }
  .gb-colour-swatch[aria-checked="true"], .gb-colour-swatch[aria-pressed="true"] { outline: 2px solid var(--led); outline-offset: 2px; }
  .gb-colour-swatch:focus-visible { outline: 2px solid var(--focus-led); outline-offset: 2px; }
  .gb-colour-swatch.is-rgb { background: var(--chip-cap, conic-gradient(from 90deg, #e2541a, #ffcd85, #2fd884, #6f95ff, #b06fff, #e2541a)); text-shadow: 0 1px 2px #000; }
  .gb-colour-rgb { display: grid; grid-template-columns: 18px 1fr auto; align-items: center; gap: 6px; }
  .gb-colour-preview { width: 18px; height: 18px; border-radius: 50%; background: var(--chip-cap); box-shadow: inset 0 0 0 1px #ffffff3d; }
  .gb-colour-hex { width: 9ch; min-height: 34px; box-sizing: border-box; padding: 0 8px; border: 0; border-radius: 4px; background: var(--ink-800); color: var(--led);
    font-family: var(--font-mono, monospace); font-size: 13px; text-transform: lowercase; }
  .gb-colour-hex.is-error { box-shadow: inset 0 0 0 2px var(--led-red); }
</style>
