<script lang="ts">
  import type { KnobCap } from './knob-library';

  let { cap, value, preview = false }: { cap: KnobCap & { kind: 'art' }; value: number; preview?: boolean } = $props();
  const angle = $derived(-135 + 270 * value);
</script>

<span class="cx-knob-art" aria-hidden="true">
  <img src={cap.art} alt="" draggable="false"
    style:transform={preview || cap.angle === undefined ? undefined : `rotate(${angle - cap.angle}deg)`} />
  {#if !preview && cap.angle === undefined}
    <span class="cx-art-pointer" style:transform={`rotate(${angle}deg)`}><i></i></span>
  {/if}
</span>

<style>
  .cx-knob-art { position: absolute; inset: 3%; pointer-events: none; }
  img { display: block; width: 100%; height: 100%; object-fit: contain; }
  .cx-art-pointer { position: absolute; inset: 17%; }
  .cx-art-pointer i {
    position: absolute;
    top: 0;
    left: calc(50% - 1.5px);
    width: 3px;
    height: 16%;
    border-radius: 2px;
    background: #fff;
    box-shadow: 0 0 0 1px #171512;
  }
</style>
