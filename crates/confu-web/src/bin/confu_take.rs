//! Sound files, on demand and off the audio thread: decodes a chosen take,
//! studies a recording for the screen and writes an export's WAV.

#![cfg_attr(target_arch = "wasm32", no_main)]

#[cfg(not(target_arch = "wasm32"))]
fn main() {}

#[cfg(target_arch = "wasm32")]
mod page {
    #![allow(unsafe_code, reason = "the names of the page's ABI exports")]

    use std::sync::Mutex;

    use confu_assets::grid::{Grid, Line};
    use confu_assets::wave::Drawing;
    use confu_assets::{Header, beat, pages};
    use confu_media::flac;
    use confu_media::wav::{Cue, Encoder, Encoding, Spec};
    use confu_sdk::PPQ;

    /// Columns of a take's wave in a list: one a point.
    const CARD: u32 = 88;

    struct Buffers {
        input: Vec<u8>,
        output: Vec<u8>,
        /// The bar lines the decoded WAV brought; without any, its wave tells
        /// them ([`beat::find`]).
        grid: Option<Grid>,
        /// The wave of a long WAV, as far as its slices came.
        drawing: Option<Drawing>,
    }

    impl Buffers {
        /// Leaves `made`: its length, or that of the reason below 0.
        fn leave(&mut self, made: Result<Vec<u8>, &str>) -> i32 {
            let sign = if made.is_ok() { 1 } else { -1 };
            self.output = made.unwrap_or_else(|why| why.into());
            sign * self.output.len() as i32
        }
    }

    static BUFFERS: Mutex<Buffers> = Mutex::new(Buffers {
        input: Vec::new(),
        output: Vec::new(),
        grid: None,
        drawing: None,
    });

    /// The page fills these input bytes before decoding.
    #[unsafe(no_mangle)]
    extern "C" fn take_input(len: u32) -> *mut u8 {
        if len as usize > confu_assets::MAX_WAV_BYTES {
            return core::ptr::null_mut();
        }
        let mut buffers = BUFFERS.lock().unwrap();
        buffers.input.resize(len as usize, 0);
        buffers.input.as_mut_ptr()
    }

    /// The key of the WAV's sound, then its canonical PCM; 0 when it plays
    /// longer than `most` seconds. A negative length leaves the reason there
    /// instead. The page consumes this instance once.
    #[unsafe(no_mangle)]
    extern "C" fn take_decode(most: u32) -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let input = core::mem::take(&mut buffers.input);
        buffers.output.clear();
        if confu_assets::wav_seconds(&input).is_ok_and(|s| s > f64::from(most)) {
            return 0;
        }
        buffers.grid = Grid::of_wav(&input);
        match confu_media::recording::import(&input) {
            Ok(mut pcm) => {
                let key = confu_assets::sha256::digest(&pcm);
                // A long one is never in memory twice.
                drop(input);
                pcm.reserve_exact(key.len());
                pcm.splice(..0, key);
                buffers.output = pcm;
                buffers.output.len() as i32
            }
            Err(why) => {
                buffers.output.extend_from_slice(why.as_bytes());
                -(buffers.output.len() as i32)
            }
        }
    }

    /// The wave of the sound `take_decode` left, in its place, for a
    /// player's screen ([`confu_assets::wave::Wave`]), or of one put in as
    /// `take_decode` leaves it; a negative length for the reason, as there.
    #[unsafe(no_mangle)]
    extern "C" fn take_wave() -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let mut sound = core::mem::take(&mut buffers.output);
        if sound.is_empty() {
            sound = core::mem::take(&mut buffers.input);
        }
        match confu_assets::wave::Wave::of(sound.get(32..).unwrap_or_default()) {
            Ok(mut wave) => {
                wave.grid = buffers.grid.take().or_else(|| beat::find(&wave));
                buffers.output = wave.bytes();
                buffers.output.len() as i32
            }
            Err(why) => {
                buffers.output = why.into();
                -(buffers.output.len() as i32)
            }
        }
    }

    /// Draws on with the next slice of a WAV of `frames`, a WAV of its own
    /// with all chunks but the sound's: the first with `first`. Leaves the wave
    /// after the last, nothing before it, or the reason as `take_decode` does.
    #[unsafe(no_mangle)]
    extern "C" fn take_slice(first: u32, frames: u32) -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let input = core::mem::take(&mut buffers.input);
        let made = confu_assets::decode_wav(&input).and_then(|canonical| {
            if first != 0 {
                buffers.grid = Grid::of_wav(&input);
                let header = Header::parse(&canonical)?;
                buffers.drawing = Some(Drawing::new(Header { frames, ..header }));
            }
            let drawing = buffers.drawing.as_mut().ok_or("No first slice.")?;
            drawing.push(&canonical)?;
            Ok(drawing.done())
        });
        let made = made.map(|wave| {
            wave.map_or_else(Vec::new, |mut wave| {
                wave.grid = buffers.grid.take().or_else(|| beat::find(&wave));
                wave.bytes()
            })
        });
        buffers.leave(made)
    }

    /// The page a deck reads of the slice of a WAV put in, as
    /// [`confu_assets::pages::cut`] has it, or the reason.
    #[unsafe(no_mangle)]
    extern "C" fn take_page(first: u32) -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let lead = if first != 0 { pages::GUARD } else { 0 };
        let page = confu_assets::decode_wav(&buffers.input)
            .and_then(|canonical| pages::cut(&canonical, lead));
        buffers.leave(page)
    }

    /// Where the frames of a FLAC lie in a stretch of it, put in behind the
    /// start of its stream ([`flac::frames`]): for each its place in bytes and
    /// its samples, from the one with sample `next` on. Or the reason.
    #[unsafe(no_mangle)]
    extern "C" fn take_frames(next: u32) -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let (start, bytes) = buffers.input.split_at(flac::START.min(buffers.input.len()));
        let made = flac::frames(start, bytes, next.into()).map(|found| {
            let words = found.iter().flat_map(|&(at, len)| [at, len]);
            words.flat_map(u32::to_le_bytes).collect()
        });
        buffers.leave(made.map_err(|_| "Damaged FLAC."))
    }

    /// `count` samples of each channel from `from` on, by turns, of the frames
    /// of a FLAC put in behind the start of its stream, or the reason.
    #[unsafe(no_mangle)]
    extern "C" fn take_flac(from: u32, count: u32) -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let made = flac::part(&buffers.input, from.into(), count as usize).map(|audio| {
            let all =
                (0..count as usize).flat_map(|i| audio.channels.iter().map(move |pcm| pcm[i]));
            all.flat_map(f32::to_le_bytes).collect()
        });
        buffers.leave(made.map_err(|_| "Damaged FLAC."))
    }

    /// That wave in the few columns a list draws, in its place.
    #[unsafe(no_mangle)]
    extern "C" fn take_card() -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let wave = confu_assets::wave::Wave::parse(&buffers.output);
        buffers.output = wave.map_or_else(Vec::new, |wave| wave.small(CARD).bytes());
        buffers.output.len() as i32
    }

    /// The study of the canonical PCM put in, with a negative length for the
    /// reason, as `take_decode` has it.
    #[unsafe(no_mangle)]
    extern "C" fn take_study() -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let input = core::mem::take(&mut buffers.input);
        let sample = confu_assets::Sample::from_canonical(&input);
        drop(input);
        match sample {
            Ok(sample) => {
                buffers.output = confu_assets::study::Study::of(&sample).bytes();
                buffers.output.len() as i32
            }
            Err(why) => {
                buffers.output = why.into();
                -(buffers.output.len() as i32)
            }
        }
    }

    #[unsafe(no_mangle)]
    extern "C" fn take_output() -> *const u8 {
        BUFFERS.lock().unwrap().output.as_ptr()
    }

    /// A 24-bit stereo WAV being written.
    struct Wav {
        encoder: Encoder,
        samples: Vec<f32>,
        bytes: Vec<u8>,
        cues: Vec<Cue>,
        lines: Vec<Line>,
        /// What follows the samples, once the WAV has ended.
        trailer: Vec<u8>,
    }

    static WAV: Mutex<Option<Wav>> = Mutex::new(None);

    /// Begins a WAV at `rate` samples a second. The page puts up to
    /// `frames` interleaved stereo frames here before each push; null when
    /// the encoder refuses the rate.
    #[unsafe(no_mangle)]
    extern "C" fn wav_begin(rate: u32, frames: u32) -> *mut f32 {
        let Ok(encoder) = Encoder::new(Spec::new(rate, 2, Encoding::Pcm24)) else {
            return core::ptr::null_mut();
        };
        let mut wav = WAV.lock().unwrap();
        let wav = wav.insert(Wav {
            encoder,
            samples: vec![0.0; 2 * frames as usize],
            bytes: Vec::new(),
            cues: Vec::new(),
            lines: Vec::new(),
            trailer: Vec::new(),
        });
        wav.samples.as_mut_ptr()
    }

    /// Makes the header of a float WAV of `frames` at `rate`, whose samples
    /// the page writes as they are; its length, 0 when there is no such file.
    #[unsafe(no_mangle)]
    extern "C" fn wav_float(rate: u32, frames: u32) -> u32 {
        let spec = Spec::new(rate, 2, Encoding::Float32);
        let (Ok(encoder), Ok(bytes)) = (Encoder::new(spec), Encoder::header(spec, frames)) else {
            return 0;
        };
        let length = bytes.len() as u32;
        *WAV.lock().unwrap() = Some(Wav {
            encoder,
            samples: Vec::new(),
            bytes,
            cues: Vec::new(),
            lines: Vec::new(),
            trailer: Vec::new(),
        });
        length
    }

    /// Encodes the first `frames` put; the length of their bytes, which
    /// follow the last ones in the file.
    #[unsafe(no_mangle)]
    extern "C" fn wav_push(frames: u32) -> u32 {
        let mut wav = WAV.lock().unwrap();
        let Some(wav) = wav.as_mut() else { return 0 };
        let samples = wav.samples.get(..2 * frames as usize).unwrap_or_default();
        wav.bytes.clear();
        wav.encoder.push(samples, &mut wav.bytes);
        wav.bytes.len() as u32
    }

    /// Marks `frame`, counted from the first, as the start of a bar of so many
    /// `ticks`, and numbers it from 1; without ticks the last bar ends there.
    #[unsafe(no_mangle)]
    extern "C" fn wav_bar(frame: u32, ticks: u32) {
        if let Some(wav) = WAV.lock().unwrap().as_mut() {
            wav.lines.push(Line { frame, ticks });
            if ticks == 0 {
                return;
            }
            let label = (wav.cues.len() + 1).to_string();
            wav.cues.push(Cue { frame, label });
        }
    }

    /// Ends the WAV; the length of the header, which goes first in the
    /// file. 0 when the file is too long.
    #[unsafe(no_mangle)]
    extern "C" fn wav_finish() -> u32 {
        let mut wav = WAV.lock().unwrap();
        let Some(wav) = wav.as_mut() else { return 0 };
        let grid = Grid::new(PPQ as u32, core::mem::take(&mut wav.lines));
        let ends = wav.encoder.finish(&wav.cues, grid.as_ref());
        (wav.bytes, wav.trailer) = ends.unwrap_or_default();
        wav.bytes.len() as u32
    }

    /// After the end, the length of what goes last in the file, the marks:
    /// it takes the header's place.
    #[unsafe(no_mangle)]
    extern "C" fn wav_trailer() -> u32 {
        let mut wav = WAV.lock().unwrap();
        let Some(wav) = wav.as_mut() else { return 0 };
        wav.bytes = core::mem::take(&mut wav.trailer);
        wav.bytes.len() as u32
    }

    /// The bytes the last push or the end made.
    #[unsafe(no_mangle)]
    extern "C" fn wav_bytes() -> *const u8 {
        let wav = WAV.lock().unwrap();
        wav.as_ref().map_or(core::ptr::null(), |w| w.bytes.as_ptr())
    }
}
