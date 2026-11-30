import type { Block, SongDocument } from '../document';
import { descriptor } from '../params';

function describeBlock(block: Block) {
  return { ...block, definition: descriptor(block.module) };
}

/** Projects the actual groovebox routing into sequencer lanes, towers and floor. */
export function describeBlocks(song: SongDocument) {
  const { voices, mixer, returns, limiter, master } = song.routing;
  return {
    voices: voices.map((voice) => ({
      channel: voice.channel,
      instrument: describeBlock(voice.instrument),
      effects: voice.effects.map(describeBlock),
      sequencers: song.tracks.filter((track) => track.instrument === voice.instrument.id)
        .map((track) => ({ track, block: describeBlock({ id: track.id, module: 'confu.seq' }) })),
    })),
    floor: {
      mixer: describeBlock({ id: mixer, module: 'confu.mixer' }),
      sends: [
        describeBlock({ id: returns[0], module: 'confu.delay' }),
        describeBlock({ id: returns[1], module: 'confu.reverb' }),
      ],
      limiter: describeBlock({ id: limiter, module: 'confu.master' }),
      inserts: master.map(describeBlock),
    },
  };
}
