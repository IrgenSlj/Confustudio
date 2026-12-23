//! Song files, on demand: opens a file of any format as the current one's
//! JSON, and packs that JSON as a `.confu` file.

#![cfg_attr(target_arch = "wasm32", no_main)]

#[cfg(not(target_arch = "wasm32"))]
fn main() {}

#[cfg(target_arch = "wasm32")]
mod page {
    #![allow(unsafe_code, reason = "the names of the page's ABI exports")]

    use std::sync::Mutex;

    use confu_legacy::file::{self, Kind};

    /// No song is near this long.
    const LONGEST: usize = 64 << 20;

    struct Buffers {
        input: Vec<u8>,
        output: Vec<u8>,
    }

    static BUFFERS: Mutex<Buffers> = Mutex::new(Buffers {
        input: Vec::new(),
        output: Vec::new(),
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
    #[unsafe(no_mangle)]
    extern "C" fn file_open() -> i32 {
        answer(|input| {
            let opened = file::open(input).map_err(|why| why.to_string())?;
            let what = match opened.kind {
                Kind::Song => u8::from(opened.newer),
                Kind::Track => 2,
            };
            let mut out = vec![what];
            out.extend(opened.project.to_json().into_bytes());
            Ok(out)
        })
    }

    /// Packs the song put here, as a track's when `track` is nonzero; a
    /// negative length as [`file_open`]'s.
    #[unsafe(no_mangle)]
    extern "C" fn file_pack(track: u32) -> i32 {
        let kind = if track == 0 { Kind::Song } else { Kind::Track };
        answer(|input| {
            let opened = file::open(input).map_err(|why| why.to_string())?;
            file::pack(kind, &opened.project).map_err(|why| why.to_string())
        })
    }

    #[unsafe(no_mangle)]
    extern "C" fn file_output() -> *const u8 {
        BUFFERS.lock().unwrap().output.as_ptr()
    }

    fn answer(f: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>) -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let input = core::mem::take(&mut buffers.input);
        let (output, sign) = match f(&input) {
            Ok(output) => (output, 1),
            Err(why) => (why.into_bytes(), -1),
        };
        buffers.output = output;
        sign * buffers.output.len() as i32
    }
}
