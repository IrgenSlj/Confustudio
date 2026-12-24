//! Song files, on demand: opens a file of any format as the current one's
//! JSON and recordings, packs those as a `.confu` file, and brings a journal that an
//! older build kept up to date.

#![cfg_attr(target_arch = "wasm32", no_main)]

#[cfg(not(target_arch = "wasm32"))]
fn main() {}

#[cfg(target_arch = "wasm32")]
mod page {
    #![allow(unsafe_code, reason = "the names of the page's ABI exports")]

    use std::sync::Mutex;

    use confu_legacy::file::{self, FileError, Kind, Packed, Packer};
    use confu_media::recording;
    use confu_session::upgraded;

    /// The longest file: a song and all the recordings it may keep.
    const LONGEST: usize = 64 << 20;

    struct Buffers {
        input: Vec<u8>,
        output: Vec<u8>,
        /// The file being written.
        packer: Option<Packer>,
        /// The file last opened and its recordings not yet handed over, last
        /// first.
        opened: (Vec<u8>, Vec<Packed>),
    }

    static BUFFERS: Mutex<Buffers> = Mutex::new(Buffers {
        input: Vec::new(),
        output: Vec::new(),
        packer: None,
        opened: (Vec::new(), Vec::new()),
    });

    /// The page puts a file here to open, or a song's JSON to pack. Null
    /// when it is too long.
    #[unsafe(no_mangle)]
    extern "C" fn file_input(len: u32) -> *mut u8 {
        if len as usize > LONGEST {
            return core::ptr::null_mut();
        }
        let mut buffers = BUFFERS.lock().unwrap();
        buffers.input.resize(len as usize, 0);
        buffers.input.as_mut_ptr()
    }

    /// Opens the file put here. The output is a byte and the song's JSON: 0
    /// for a song, 1 for a newer build's, 2 for a track, whose song holds it
    /// alone. A negative length leaves the reason there instead.
    /// [`file_sound`] then gives its recordings.
    #[unsafe(no_mangle)]
    extern "C" fn file_open() -> i32 {
        answer(|input, buffers| {
            let opened = file::open(&input).map_err(|why| why.to_string())?;
            let what = match opened.kind {
                Kind::Song => u8::from(opened.newer),
                Kind::Track => 2,
            };
            let sounds = file::sounds(&input, &opened.project);
            buffers.opened = (input, sounds);
            let mut out = vec![what];
            out.extend(opened.project.to_json().into_bytes());
            Ok(out)
        })
    }

    /// The next recording of the file last opened: its key and canonical
    /// PCM. 0 after the last; a damaged one is passed over.
    #[unsafe(no_mangle)]
    extern "C" fn file_sound() -> i32 {
        answer(|_, buffers| {
            let (file, left) = &mut buffers.opened;
            while let Some(packed) = left.pop() {
                if let Some(pcm) = packed.open(file) {
                    return Ok([&packed.key[..], &pcm].concat());
                }
            }
            *file = Vec::new();
            Ok(Vec::new())
        })
    }

    /// Begins the file of the song put here, as a track's when `track` is
    /// nonzero; the output is its first bytes, or a reason as
    /// [`file_open`]'s. [`file_add`] and [`file_end`] give the rest.
    #[unsafe(no_mangle)]
    extern "C" fn file_pack(track: u32) -> i32 {
        let kind = if track == 0 { Kind::Song } else { Kind::Track };
        answer(|input, buffers| {
            let opened = file::open(&input).map_err(|why| why.to_string())?;
            let packer = Packer::new(kind, &opened.project).map_err(|why| why.to_string())?;
            Ok(buffers.packer.insert(packer).take())
        })
    }

    /// Packs the recording put here, its canonical PCM, as a song's file
    /// holds it: the slow part, which the page keeps for the next time.
    #[unsafe(no_mangle)]
    extern "C" fn file_packed() -> i32 {
        answer(|input, _| {
            let packed = recording::pack(&input).map_err(FileError::Sound);
            Ok(packed.map_err(|why| why.to_string())?.1)
        })
    }

    /// Adds the recording put here, its key and what [`file_packed`] made of
    /// it, to the file begun; the output is the file's next bytes, or a
    /// reason.
    #[unsafe(no_mangle)]
    extern "C" fn file_add() -> i32 {
        answer(|input, buffers| {
            let packer = buffers.packer.as_mut().ok_or("no file is begun")?;
            let (key, file) = input.split_first_chunk().ok_or("no recording")?;
            packer.packed(key, file).map_err(|why| why.to_string())?;
            Ok(packer.take())
        })
    }

    /// The last bytes of the file begun, or a reason.
    #[unsafe(no_mangle)]
    extern "C" fn file_end() -> i32 {
        answer(|_, buffers| {
            let packer = buffers.packer.take().ok_or("no file is begun")?;
            packer.finish().map_err(|why| why.to_string())
        })
    }

    /// Brings the journal put here up to date: segments, oldest first, each
    /// after its length as a `u32`, and so is the output. A negative length
    /// as [`file_open`]'s.
    #[unsafe(no_mangle)]
    extern "C" fn file_upgrade() -> i32 {
        answer(|input, _| {
            let (mut rest, mut segments) = (&input[..], Vec::new());
            while let Some((length, after)) = rest.split_first_chunk::<4>() {
                let at = (u32::from_le_bytes(*length) as usize).min(after.len());
                let (segment, next) = after.split_at(at);
                segments.push(segment);
                rest = next;
            }
            let new = upgraded(&segments, confu_legacy::open, confu_legacy::command);
            let mut out = Vec::new();
            for segment in new.map_err(|why| why.to_string())? {
                let length = u32::try_from(segment.len()).map_err(|why| why.to_string())?;
                out.extend(length.to_le_bytes());
                out.extend(segment);
            }
            Ok(out)
        })
    }

    #[unsafe(no_mangle)]
    extern "C" fn file_output() -> *const u8 {
        BUFFERS.lock().unwrap().output.as_ptr()
    }

    fn answer(f: impl FnOnce(Vec<u8>, &mut Buffers) -> Result<Vec<u8>, String>) -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let input = core::mem::take(&mut buffers.input);
        let (output, sign) = match f(input, &mut buffers) {
            Ok(output) => (output, 1),
            Err(why) => (why.into_bytes(), -1),
        };
        buffers.output = output;
        sign * buffers.output.len() as i32
    }
}
