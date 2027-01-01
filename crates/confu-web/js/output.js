// Where the engine's audio goes (B6). A page chooses an output device
// where the browser lets a context choose one, and otherwise the audio
// plays on the system's device. When a device goes, the browser moves
// nothing: it suspends the context and fires `error` (Web Audio 1.1,
// "Handling an error from System Audio Resources"). The host moves the
// audio to the system's device, says so, and moves it back when the
// chosen one returns. Where that event is missing, the host's watchdog
// sees the context's clock stand still and calls `stalled`.
//
// A device with four outputs or more plays the song on 1-2 and the headphones
// on 3-4; on any other the headphones are heard in place of the song.

/** A context's output device, by sink ID: '' is the system's device. */
export class Output {
  constructor(context, devices) {
    this.context = context;
    this.devices = devices;
    /** The device the page chose, there or not; '' for the system's. */
    this.wanted = '';
    /** A device error took the audio, and no device has taken it back. */
    this.taken = false;
    /** The engine's node, and whether the headphones have their own pair. */
    this.node = undefined;
    this.apart = undefined;
    this.pending = 0;
    this.queue = Promise.resolve();
    /** `onchange(output)`: the audio moved to another device. */
    this.onchange = undefined;
    /** `onsettle()`: the last move is done; the context's state is real again. */
    this.onsettle = undefined;
    this.closing = new AbortController();
    const signal = this.closing.signal;
    context.addEventListener?.('error', () => this.lost(), { signal });
    context.addEventListener?.('statechange', () => context.state === 'running' && (this.taken = false), { signal });
    devices?.addEventListener?.('devicechange', () => this.move(), { signal });
  }

  /** Whether this browser lets a page choose the device. */
  get chooses() {
    return typeof this.context.setSinkId === 'function';
  }

  /** The device the audio plays on; '' for the system's. */
  get using() {
    return typeof this.context.sinkId === 'string' ? this.context.sinkId : '';
  }

  /** A move is under way: the suspends it makes are not interruptions. */
  get busy() {
    return this.pending > 0;
  }

  /** Plays the engine's `node`: its first output is for a device with two
   * channels, its second has the headphones' pair after the song's. */
  connect(node) {
    this.node = node;
    this.apart = undefined;
    this.wire();
  }

  /** Gives the headphones a pair of their own where the device has one.
   * Four channels sent to two would play the headphones in the room. */
  wire() {
    const { node, context } = this;
    const { destination } = context;
    const most = destination.maxChannelCount || 2;
    const apart = most >= 4;
    if (!node || apart === this.apart) return;
    this.apart = apart;
    node.disconnect();
    destination.channelCount = apart ? 4 : Math.min(2, most);
    node.port.postMessage({ type: 'apart', apart });
    node.connect(destination, Number(apart));
  }

  /** The output devices to choose from besides the system's (''). Their
   * labels need the microphone permission. */
  async list() {
    const all = (await this.devices?.enumerateDevices?.()) ?? [];
    return all
      .filter((d) => d.kind === 'audiooutput' && d.deviceId && d.deviceId !== 'default')
      .map((d) => ({ id: d.deviceId, label: d.label }));
  }

  /** Plays on `id` from now on, '' for the system's device. One that is
   * not there now stays wanted: the audio moves to it when it comes. */
  choose(id) {
    this.wanted = id;
    return this.move();
  }

  /** The context's device went (its `error`): the context is suspended. */
  lost() {
    this.taken = true;
    this.move();
  }

  /** The context's clock stood still while it ran: its device went with
   * no event. The first time, the host asks for a device again; the next,
   * it stops the audio, for a gesture or a new device to resume. */
  stalled(again) {
    this.taken = true;
    return this.move(again ? 'release' : 'reacquire');
  }

  /** Runs one move after any under way. */
  move(how) {
    this.pending++;
    const run = this.queue.then(() => this.settle(how));
    // A move that failed still lets the next one run.
    this.queue = run.catch(() => {}).finally(() => --this.pending || this.onsettle?.());
    return run;
  }

  async settle(how) {
    const { context } = this;
    const before = this.using;
    if (how) {
      // Suspending lets the device go; resuming asks for one again.
      await context.suspend().catch(() => {});
      if (how === 'release') return;
    }
    if (this.chooses) {
      const target = this.wanted && (await this.present(this.wanted)) ? this.wanted : '';
      if (this.using !== target) await this.sink(target);
    }
    if (this.taken && !(await context.resume().then(() => true, () => false)) && this.chooses && this.using) {
      // The device in use failed and the list could not say it went.
      await this.sink('');
      await context.resume().catch(() => {});
    }
    this.wire();
    if (this.using !== before) this.onchange?.(this);
  }

  /** Moves the context to `id`, or to the system's device if it cannot. */
  sink(id) {
    return this.context.setSinkId(id).catch(() => id && this.context.setSinkId('').catch(() => {}));
  }

  /** Whether device `id` is there. A list without device IDs, before the
   * permission that names them, cannot say: then the context tries it. */
  async present(id) {
    const all = (await this.devices?.enumerateDevices?.().catch(() => undefined)) ?? [];
    const named = all.filter((d) => d.kind === 'audiooutput' && d.deviceId);
    return !named.length || named.some((d) => d.deviceId === id);
  }

  close() {
    this.closing.abort();
  }
}
