/**
 * Mouse wheel and trackpad scrolling for controls that do not handle the
 * wheel themselves (knobs and faders do). The stage calls this for each
 * wheel event a control left alone:
 *
 * - Over a slider, or a key marked `data-wheel-keys`, each notch (or 40 px
 *   of trackpad travel) is one arrow-key step, so the wheel reuses the
 *   control's own keyboard steps: up and right raise, down and left lower.
 * - Over a sideways rail marked `data-wheel-x`, a vertical wheel scrolls it
 *   sideways, as a trackpad's two-finger swipe already does.
 */
const STEP_PX = 40;
const SETTLE_MS = 200;
const stepTarget = '[role="slider"], [data-wheel-keys]';

let rest = 0;
let last = 0;
let lastTarget: Element | null = null;

function pixels(event: WheelEvent, delta: number, page: number): number {
  return delta * (event.deltaMode === WheelEvent.DOM_DELTA_LINE ? STEP_PX : event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? page : 1);
}

/** Handles the event if it is over a stepped control or a rail; returns whether it did. */
export function wheelOnControl(event: WheelEvent): boolean {
  if (event.defaultPrevented || event.ctrlKey || event.metaKey || !(event.target instanceof Element)) return false;
  const control = event.target.closest(stepTarget);
  const sideways = Math.abs(event.deltaX) > Math.abs(event.deltaY);
  // A sideways swipe over a control in a rail scrolls the rail.
  if (control && control.getAttribute('aria-disabled') !== 'true' && !(control instanceof HTMLButtonElement && control.disabled)
    && !(sideways && control.closest('[data-wheel-x]'))) {
    event.preventDefault();
    const travel = sideways ? pixels(event, event.deltaX, control.clientWidth) : -pixels(event, event.deltaY, control.clientHeight);
    if (control !== lastTarget || event.timeStamp - last > SETTLE_MS) rest = 0;
    lastTarget = control;
    last = event.timeStamp;
    rest += travel;
    while (Math.abs(rest) >= STEP_PX) {
      const up = rest > 0;
      rest -= up ? STEP_PX : -STEP_PX;
      const key = sideways ? (up ? 'ArrowRight' : 'ArrowLeft') : (up ? 'ArrowUp' : 'ArrowDown');
      control.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    }
    return true;
  }
  const rail = event.target.closest('[data-wheel-x]');
  if (rail instanceof HTMLElement && !sideways) {
    const room = rail.scrollWidth - rail.clientWidth;
    const delta = pixels(event, event.deltaY, rail.clientWidth);
    // At either end the wheel goes on to the page.
    if (room <= 0 || (delta < 0 && rail.scrollLeft <= 0) || (delta > 0 && rail.scrollLeft >= room - 1)) return false;
    event.preventDefault();
    rail.scrollLeft += delta;
    return true;
  }
  return false;
}
