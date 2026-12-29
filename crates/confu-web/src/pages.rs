//! The pages of the long takes that decks play: which to ask the page for,
//! and their way in, outside the engine render.

use confu_assets::Key;
use confu_assets::pages::Want;

use crate::Web;

/// Pages on their way at once.
const MOST: usize = 4;
/// Rounds of asking, thirty a second, until a page that was asked for is
/// asked for again: one that came to nothing, and one never heard of again.
const RETRY: u32 = 15;
const LOST: u32 = 150;
/// A page's name: its take's key, then its number.
const NAME: usize = 36;

#[derive(Default)]
pub(crate) struct Asked {
    /// Each with the round it is asked for again in.
    pages: [Option<(Key, u32, u32)>; MOST],
    round: u32,
    name: Vec<u8>,
}

impl Web {
    fn want(&mut self) -> Option<&[u8]> {
        let Asked { pages, round, name } = &mut self.asked;
        for page in pages.iter_mut() {
            page.take_if(|(.., until)| *until <= *round);
        }
        let want = pages.iter().position(Option::is_none).and_then(|free| {
            let asked =
                |key: &Key, page| pages.iter().flatten().any(|a| (&a.0, a.1) == (key, page));
            let Want { key, page, .. } = self.engine.wants_page(asked)?;
            pages[free] = Some((key, page, *round + LOST));
            Some((key, page))
        });
        let Some((key, page)) = want else {
            *round += 1;
            return None;
        };
        name.clear();
        name.extend(key.into_iter().chain(page.to_le_bytes()));
        Some(name)
    }

    fn page(&mut self, len: usize) -> bool {
        let Some((name, pcm)) = (self.input.get(..len)).and_then(|b| b.split_first_chunk::<NAME>())
        else {
            return false;
        };
        let (key, page) = name.split_first_chunk().expect("a key first");
        let page = u32::from_le_bytes(page.try_into().expect("then four bytes"));
        let taken = self.engine.put_page(key, page, pcm);
        let round = self.asked.round;
        for asked in &mut self.asked.pages {
            if asked.is_some_and(|a| (&a.0, a.1) == (key, page)) {
                *asked = (!taken).then_some((*key, page, round + RETRY));
            }
        }
        taken
    }
}

/// The next page that a deck needs and that is not on its way, 36 bytes: its
/// take's key and its number, little-endian. Null when there is none, or as
/// many as may be are on their way; then this round is over. Call about
/// thirty times a second until it is null; may allocate.
///
/// # Safety
/// `web` comes from `confu_create` and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_want(web: *mut Web) -> *const u8 {
    // SAFETY: the caller passes a live engine, used by one thread.
    unsafe { web.as_mut() }
        .and_then(Web::want)
        .map_or(core::ptr::null(), |name| name.as_ptr())
}

/// The answer to [`confu_want`], from the input: those 36 bytes, then the
/// page's sound ([`Pages::put`]), or nothing when there is none to be had.
/// Whether a deck took it: if not and one needs it, it is asked for again half
/// a second later.
///
/// [`Pages::put`]: confu_assets::pages::Pages::put
///
/// # Safety
/// `web` comes from `confu_create` and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_page(web: *mut Web, len: u32) -> u32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    unsafe { web.as_mut() }.is_some_and(|web| web.page(len as usize)) as u32
}
