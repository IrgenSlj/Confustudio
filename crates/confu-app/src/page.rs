//! The interface in a browser page (D4).
//!
//! Plain `extern "C"` exports and no imports, like the engine's module:
//! the page instantiates it with `{}`, and `cargo xtask web` refuses a
//! build that imports anything. Every pointer is an offset into the
//! module's memory. The records are in [`crate::wire`]; each frame's also
//! carry what changed in the controls' tree, for the page's mirror
//! ([`crate::mirror`]).
//!
//! From the page:
//!
//! ```text
//! const ui = ui_create();
//! write the song's JSON at ui_input(ui, n); ui_open(ui, n, song_mode)  0: opened
//! write a theme's name at ui_input(ui, n); ui_theme(ui, n)     1: worn
//! write the kept settings at ui_input(ui, n); ui_settings(ui, n) 1: taken
//! write a face file's name, a line feed and the file at ui_input(ui, n);
//!       ui_board(ui, n)                                         1: taken
//! each frame: write input records at ui_input(ui, n);
//!             len = ui_frame(ui, n, seconds); read len bytes at ui_output(ui)
//! the engine lost its state: ui_resync(ui), then a frame
//! a new engine starts: len = ui_patch(ui); read len bytes at ui_output(ui)
//! ```

#![allow(unsafe_code, reason = "the C ABI the page calls, over a raw handle")]

use confu_song::Project;

use crate::app::App;
use crate::mirror::Mirror;
use crate::wire::{self, Host, Page};

/// The page's app, and the buffers it shares with the page.
pub struct Ui {
    app: Option<App>,
    page: Page,
    input: Vec<u8>,
    output: Vec<u8>,
    host: Vec<Host>,
    mirror: Mirror,
    /// Page actions and mirror updates for the frame being written.
    page_records: Vec<u8>,
}

/// An interface with no song. Allocates.
#[unsafe(no_mangle)]
pub extern "C" fn ui_create() -> *mut Ui {
    Box::into_raw(Box::new(Ui {
        app: None,
        page: Page::default(),
        input: Vec::new(),
        output: Vec::new(),
        host: Vec::new(),
        mirror: Mirror::default(),
        page_records: Vec::new(),
    }))
}

/// Room for `len` bytes of input, for the next [`ui_open`] or
/// [`ui_frame`].
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_input(ui: *mut Ui, len: u32) -> *mut u8 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return core::ptr::null_mut();
    };
    ui.input.resize(len as usize, 0);
    ui.input.as_mut_ptr()
}

/// Opens the song JSON in the first `len` input bytes, and queues the
/// engine's first load for the next frame. 0 when it opened; otherwise the
/// length of the reason at [`ui_output`], and the song open before stays.
/// A nonzero `song_mode` cues the arrangement on the initial load.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_open(ui: *mut Ui, len: u32, song_mode: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    let project = ui
        .input
        .get(..len as usize)
        .ok_or_else(|| "the song is longer than the input".to_owned())
        .and_then(|b| core::str::from_utf8(b).map_err(|e| format!("the song is not UTF-8: {e}")))
        .and_then(|text| Project::from_json(text).map_err(|e| e.to_string()));
    match project {
        Ok(project) => {
            ui.app = Some(App::with_song_mode(project, song_mode != 0));
            0
        }
        Err(why) => {
            ui.output = why.into_bytes();
            u32::try_from(ui.output.len()).unwrap_or(u32::MAX).max(1)
        }
    }
}

/// Wears the built-in theme named in the first `len` input bytes, from the
/// next frame. 1 when it is worn; 0, and the look stays, when no song is
/// open or there is no such theme.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_theme(ui: *mut Ui, len: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    let name = ui
        .input
        .get(..len as usize)
        .and_then(|b| core::str::from_utf8(b).ok());
    match (ui.app.as_mut(), name) {
        (Some(app), Some(name)) => u32::from(app.theme(name)),
        _ => 0,
    }
}

/// Takes a board-drawn face's file, its name from [`crate::product::FILES`],
/// a line feed and its text in the first `len` input bytes. 1 when it is
/// taken; 0 when it is no such file or is not text.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_board(ui: *mut Ui, len: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_ref() }) else {
        return 0;
    };
    let text = (ui.input.get(..len as usize)).and_then(|b| core::str::from_utf8(b).ok());
    let file = text.and_then(|t| t.split_once('\n'));
    u32::from(file.is_some_and(|(name, text)| crate::product::give(name, text)))
}

/// Whether a requested preview face failed to parse.
#[unsafe(no_mangle)]
pub extern "C" fn ui_board_failed() -> u32 {
    u32::from(crate::product::board_failed())
}

/// Takes the device's settings from the text the page kept of them, in
/// the first `len` input bytes: what it cannot read stays as it starts.
/// 1 when a song is open to take them; 0 otherwise.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_settings(ui: *mut Ui, len: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    let text = (ui.input.get(..len as usize)).and_then(|b| core::str::from_utf8(b).ok());
    match ui.app.as_mut() {
        Some(app) => {
            app.settings(text.unwrap_or_default());
            1
        }
        None => 0,
    }
}

/// Runs a frame on the input records in the first `len` input bytes, at
/// `seconds` on the page's display clock. Returns the length of the output
/// records at [`ui_output`]: a frame record last, or none when no song is
/// open. A malformed input record ends the read; the records before it
/// take effect.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_frame(ui: *mut Ui, len: u32, seconds: f64) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    ui.output.clear();
    let Some(app) = ui.app.as_mut() else {
        return 0;
    };
    let bytes = ui.input.get(..len as usize).unwrap_or(&ui.input);
    ui.host.clear();
    // The page wrote these records: one it cannot read is a bug there, and
    // the frame goes on with the records before it.
    let (mut input, _) = ui.page.read(bytes, seconds, &mut ui.host);
    for record in ui.host.drain(..) {
        match record {
            Host::Clock {
                frame,
                rate,
                playing,
            } => app.clock(frame, rate, playing),
            Host::Transport(input) => app.transport(input),
            Host::Status(status) => app.status(*status, seconds * 1000.0),
            Host::Work(ms) => app.work(ms),
            Host::Motion(reduced) => app.motion(reduced, seconds * 1000.0),
            Host::Coarse(coarse) => app.coarse_pointer(coarse),
            Host::Touch(touch) => app.touch(touch, seconds * 1000.0),
            Host::Act(id, action, value) => input.events.extend(ui.mirror.event(id, action, value)),
            Host::Reader(on) => app.reader(on),
            Host::Note(slot, text) => app.note(slot, text),
            Host::Press(ms, whole) => app.press(ms, whole),
        }
    }
    let mut frame = app.frame(input);
    ui.page_records.clear();
    if let Some(update) = frame.platform.accesskit_update.take()
        && let Some(due) = ui.mirror.write(
            &update,
            seconds * 1000.0,
            ui.page.pixels(),
            &mut ui.page_records,
        )
    {
        frame.again = Some(frame.again.map_or(due, |ms| ms.min(due)));
    }
    if app.chooses_take() {
        wire::record(&mut ui.page_records, wire::output::CHOOSE_TAKE, |_| {});
    }
    wire::write(frame, &app.messages(), &ui.page_records, &mut ui.output);
    u32::try_from(ui.output.len()).unwrap_or(0)
}

/// Selects a resident take using its key and canonical byte length.
/// Returns zero on success or the reason's length at `ui_output`.
///
/// # Safety
/// `ui` comes from `ui_create` and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_select_take(ui: *mut Ui, len: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    let result = (|| {
        let bytes = ui
            .input
            .get(..len as usize)
            .ok_or("Missing take reference.")?;
        let (key, size) = bytes.split_at_checked(32).ok_or("Missing take key.")?;
        let size: [u8; 4] = size.try_into().map_err(|_| "Missing take size.")?;
        let take = confu_song::SampleRef {
            hash: key.iter().map(|b| format!("{b:02x}")).collect(),
            bytes: u32::from_le_bytes(size) as usize,
            name: String::new(),
        };
        ui.app
            .as_mut()
            .ok_or("Open a song first.")?
            .select_take(take)
    })();
    if let Err(why) = result {
        ui.output = why.into_bytes();
        return ui.output.len() as u32;
    }
    0
}

/// The output of the last [`ui_frame`], or why [`ui_open`] refused.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_output(ui: *mut Ui) -> *const u8 {
    // SAFETY: the caller passes a live interface, used by one thread.
    unsafe { ui.as_ref() }.map_or(core::ptr::null(), |ui| ui.output.as_ptr())
}

/// Queues the whole song for the engine as a live load, for the next frame:
/// the engine lost what it was sent.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_resync(ui: *mut Ui) {
    // SAFETY: the caller passes a live interface, used by one thread.
    if let Some(app) = unsafe { ui.as_mut() }.and_then(|ui| ui.app.as_mut()) {
        app.resync();
    }
}

/// Writes the song as the engine was last sent it, as patch JSON for a
/// fresh load, at [`ui_output`]; returns its length, 0 with no song open.
/// A new engine starts from it.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_patch(ui: *mut Ui) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    ui.output = ui
        .app
        .as_mut()
        .and_then(App::patch)
        .unwrap_or_default()
        .into_bytes();
    u32::try_from(ui.output.len()).unwrap_or(0)
}
