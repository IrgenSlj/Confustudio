// What the settings' audio page tells of the audio's way out, fetched when
// that page first opens. A browser names the outputs only to a page that may
// hear the microphone: the person asks for that, and it is let go at once.

/** Where `output` (output.js) plays, how late, and what else it could play
 * on; with `ask`, the person is asked to have the devices named. */
export async function outputs(output, ask) {
  if (ask) {
    const heard = await output.devices?.getUserMedia?.({ audio: true }).catch(() => undefined);
    heard?.getTracks().forEach((track) => track.stop());
  }
  const list = output.chooses ? await output.list().catch(() => []) : [];
  const { sampleRate, baseLatency = 0, outputLatency = 0 } = output.context;
  return {
    rate: sampleRate,
    delay: (baseLatency + outputLatency) * 1000,
    chooses: output.chooses,
    list: list.filter((d) => d.label),
  };
}
