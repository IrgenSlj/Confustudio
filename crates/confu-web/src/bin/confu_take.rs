//! Decodes the file on demand, on the page rather than the audio thread.

#![cfg_attr(target_arch = "wasm32", no_main)]

#[cfg(not(target_arch = "wasm32"))]
fn main() {}

#[cfg(target_arch = "wasm32")]
mod page {
    #![allow(unsafe_code, reason = "the names of the page's ABI exports")]

    use std::sync::Mutex;

    struct Buffers {
        input: Vec<u8>,
        output: Vec<u8>,
    }

    static BUFFERS: Mutex<Buffers> = Mutex::new(Buffers {
        input: Vec::new(),
        output: Vec::new(),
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

    /// The WAV's key followed by canonical PCM. A negative length leaves
    /// the reason there instead. The page consumes this instance once.
    #[unsafe(no_mangle)]
    extern "C" fn take_decode() -> i32 {
        let mut buffers = BUFFERS.lock().unwrap();
        let input = core::mem::take(&mut buffers.input);
        buffers.output.clear();
        match confu_assets::decode_wav(&input) {
            Ok(pcm) => {
                let key = confu_assets::sha256::digest(&pcm);
                buffers.output.reserve_exact(key.len() + pcm.len());
                buffers.output.extend(key);
                buffers.output.extend(pcm);
                buffers.output.len() as i32
            }
            Err(why) => {
                buffers.output.extend_from_slice(why.as_bytes());
                -(buffers.output.len() as i32)
            }
        }
    }

    #[unsafe(no_mangle)]
    extern "C" fn take_output() -> *const u8 {
        BUFFERS.lock().unwrap().output.as_ptr()
    }
}
