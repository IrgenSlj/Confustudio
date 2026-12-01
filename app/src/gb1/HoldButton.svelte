<script lang="ts">
  let { label, pressed, hint, disabled = false, onHold }: {
    label: string;
    pressed?: boolean;
    hint?: string;
    disabled?: boolean;
    onHold: (pressed: boolean, source: string) => void;
  } = $props();
  let active = $state(false);

  function hold(value: boolean, source: string) {
    active = value;
    onHold(value, source);
  }

  function pointerRelease(event: PointerEvent) {
    hold(false, `pointer:${event.pointerId}`);
  }
</script>

<button type="button" class="gb-text-key" {disabled} aria-pressed={pressed ?? active} title={hint}
  onpointerdown={(event) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    hold(true, `pointer:${event.pointerId}`);
  }}
  onpointerup={pointerRelease} onpointercancel={pointerRelease} onlostpointercapture={pointerRelease}
  onblur={() => hold(false, 'button-key')}
  onkeydown={(event) => {
    if (event.key !== ' ' && event.key !== 'Enter') return;
    event.preventDefault();
    event.stopPropagation();
    if (!event.repeat) hold(true, 'button-key');
  }}
  onkeyup={(event) => {
    if (event.key === ' ' || event.key === 'Enter') hold(false, 'button-key');
  }}>{label}</button>
