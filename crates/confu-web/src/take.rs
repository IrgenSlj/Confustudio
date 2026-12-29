//! Installs prepared PCM in bounded pages outside the engine render.

use confu_assets::{HEADER_BYTES, Header, Key, SampleBuilder, pages};

use crate::Web;

pub(crate) const PAGE_BYTES: usize = 128 * 1024;
const FULL: &str = "The engine's resident audio budget is full.";

#[derive(Default)]
pub(crate) struct Take(Option<(Key, Option<SampleBuilder>)>);

impl Web {
    fn take_page(&mut self, len: u32, begin: bool) -> Result<(), &'static str> {
        let bytes = self.input.get(..len as usize).ok_or("Missing take page.")?;
        if begin {
            self.take.0 = None;
            let (key, header) = bytes.split_first_chunk().ok_or("Missing take key.")?;
            let key = *key;
            if header.len() != HEADER_BYTES {
                return Err("Invalid take header size.");
            }
            let builder = if self.engine.has_sample(&key) {
                None
            } else if let Some(header) = pages::parse(header) {
                if !self.engine.install_pages(key, header) {
                    return Err(FULL);
                }
                None
            } else if (self.engine).can_install_sample(Header::parse(header)?.pcm_bytes()) {
                Some(SampleBuilder::new(header)?)
            } else {
                return Err(FULL);
            };
            self.take.0 = Some((key, builder));
        } else if bytes.is_empty() {
            let (key, builder) = self.take.0.take().ok_or("Missing take header.")?;
            if let Some(builder) = builder
                && !self.engine.install_sample(key, builder.finish()?)
            {
                return Err("The engine could not bind the take.");
            }
        } else if let Some((_, builder)) = &mut self.take.0
            && bytes.len() <= PAGE_BYTES
        {
            if let Some(builder) = builder {
                builder.append(bytes)?;
            }
        } else {
            return Err("Unexpected take page.");
        }
        Ok(())
    }
}

/// Starts, appends or commits a prepared take. The starting page has its
/// 32-byte key and canonical header, and the final page is empty. None comes
/// between them for a header of [`pages::MAGIC`]: the engine asks for the
/// pages as it needs them ([`confu_want`](crate::confu_want)).
/// Returns zero on success or the reason's length at `confu_error`.
///
/// # Safety
/// `web` comes from `confu_create` and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_take(web: *mut Web, len: u32, begin: u32) -> u32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return 0;
    };
    match web.take_page(len, begin != 0) {
        Ok(()) => 0,
        Err(reason) => {
            web.take.0 = None;
            web.error.clear();
            web.error.extend_from_slice(reason.as_bytes());
            web.error.len() as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{confu_create, confu_destroy, confu_input};

    use super::*;

    #[test]
    fn studio_blend_upload_publishes_only_a_complete_take() {
        let web = confu_create(48_000.0, 128);
        let mut header = vec![2; 32];
        header.extend(b"CFP1");
        for value in [48_000_u32, 1, 2] {
            header.extend(value.to_le_bytes());
        }
        // SAFETY: the test alone owns the engine and copies into its input.
        unsafe {
            let send = |bytes: &[u8], begin| {
                let len = bytes.len() as u32;
                let input = confu_input(web, len);
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), input, bytes.len());
                confu_take(web, len, begin)
            };
            assert_eq!(send(&header, 1), 0);
            assert_eq!(send(&1.0_f32.to_le_bytes(), 0), 0);
            assert_ne!(send(&[], 0), 0);
            assert!(!(*web).engine.has_sample(&[2; 32]));
            assert_eq!(send(&header, 1), 0);
            assert_ne!(send(&f32::NAN.to_le_bytes(), 0), 0);
            assert_eq!(send(&header, 1), 0);
            assert_eq!(send(&[0; 8], 0), 0);
            assert_eq!(send(&[], 0), 0);
            assert!((*web).engine.has_sample(&[2; 32]));
            confu_destroy(web);
        }
    }
}
