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
//! write the song's journal at ui_input(ui, n); ui_reopen(ui, n) 0: opened
//! ui_keep(ui, 0): from here on the frames give out the journal
//! write a theme's name at ui_input(ui, n); ui_theme(ui, n)     1: worn
//! write the kept settings at ui_input(ui, n); ui_settings(ui, n) 1: taken
//! write the kept studio at ui_input(ui, n); ui_studio(ui, n)   1: taken
//! write a later file's name, a line feed and the file at ui_input(ui, n);
//!       ui_file(ui, n)                                          1: taken
//! each frame: write input records at ui_input(ui, n);
//!             len = ui_frame(ui, n, seconds); read len bytes at ui_output(ui)
//! the colour round the studio, for the page's own edges: ui_desk(ui)  0xRRGGBB
//! a controller of a MIDI device moved: ui_knob(ui, channel from 1, its
//!       number, its value, seconds)                             1: the song's
//! the engine lost its state: ui_resync(ui), then a frame
//! a new engine starts: len = ui_patch(ui); read len bytes at ui_output(ui)
//! another tab took the song: len = ui_song(ui); read len bytes at ui_output(ui)
//! ```

#![allow(unsafe_code, reason = "the C ABI the page calls, over a raw handle")]

use confu_session::Session;
use confu_song::{BlockId, Project, ProjectError};

use crate::action::Ask;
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

/// Opens the song in the first `len` input bytes, segments of its journal
/// as this interface gave them out, oldest first, each after its length as
/// a `u32`. 0 when it opened; 1 when they hold no song; otherwise the length
/// of the reason at [`ui_output`]: this build cannot read it, and the page
/// must not write over it. The top bit is set when a newer build wrote it.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_reopen(ui: *mut Ui, len: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 1;
    };
    let mut rest = ui.input.get(..len as usize).unwrap_or_default();
    let mut segments = Vec::new();
    while let Some((length, after)) = rest.split_first_chunk::<4>() {
        let at = (u32::from_le_bytes(*length) as usize).min(after.len());
        let (segment, next) = after.split_at(at);
        segments.push(segment);
        rest = next;
    }
    match Session::recover(&segments, Project::from_json) {
        Ok(Some(found)) => {
            ui.app = Some(App::reopen(found.session));
            0
        }
        Ok(None) => 1,
        Err(why) => {
            ui.output = why.to_string().into_bytes();
            let newer = matches!(
                why,
                ProjectError::Newer(_) | ProjectError::UnknownVersion(_)
            );
            let length = u32::try_from(ui.output.len()).unwrap_or(0).max(2);
            length | u32::from(newer) << 31
        }
    }
}

/// Puts the song in the first `len` input bytes, JSON in the current
/// format, in the open one's place, in one undo step: for reading only when
/// `what` is 1, a newer build's. When it is 2, a track's file, the song's
/// one track joins the open song instead. When it is 3, it is one
/// the studio brings along, cued from its start to its end. When it is 4,
/// the bytes are a file of presets instead, and join the player's. When it
/// is 6, they are an agent's line for a dot display. 0 when it is there, otherwise the length of the reason at [`ui_output`].
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_import(ui: *mut Ui, len: u32, what: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    let bytes = ui.input.get(..len as usize).unwrap_or_default();
    let text = String::from_utf8_lossy(bytes);
    let put = match &mut ui.app {
        Some(app) if what == 4 => app.import_presets(&text),
        Some(app) if what == 5 => app.import_scale(&text),
        Some(app) if what == 6 => app.agent_line(&text),
        app => {
            (Project::from_json(&text).map_err(|e| e.to_string())).and_then(|project| match app {
                Some(app) if what == 2 => app.import_track(&project),
                Some(app) if what == 3 => app.open_ours(project),
                Some(app) => app.import(project, what == 1),
                None => Ok(()),
            })
        }
    };
    match put {
        Ok(()) => 0,
        Err(why) => {
            ui.output = why.into_bytes();
            u32::try_from(ui.output.len()).unwrap_or(u32::MAX).max(1)
        }
    }
}

/// The page can store the song: each frame gives out what it changed, from
/// the next edit on, or whole and at once when `now` is nonzero.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_keep(ui: *mut Ui, now: u32) {
    // SAFETY: the caller passes a live interface, used by one thread.
    if let Some(app) = (unsafe { ui.as_mut() }).and_then(|ui| ui.app.as_mut()) {
        app.keep(now != 0);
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

/// Takes a file the page fetched once the interface ran: its name, a line
/// feed and its bytes in the first `len` input bytes. It is a board-drawn
/// face's, from [`crate::product::FILES`], or a font's ([`App::font`]). 1
/// when it is taken; 0 when it is no such file.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_file(ui: *mut Ui, len: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_ref() }) else {
        return 0;
    };
    let mut parts = (ui.input.get(..len as usize).unwrap_or_default()).splitn(2, |&b| b == b'\n');
    let name = parts
        .next()
        .and_then(|name| core::str::from_utf8(name).ok());
    let (Some(name), Some(file)) = (name, parts.next()) else {
        return 0;
    };
    let font = ui.app.as_ref().is_some_and(|app| app.font(name, file));
    let board = || core::str::from_utf8(file).is_ok_and(|text| crate::product::give(name, text));
    u32::from(font || board())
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

/// Takes what the page kept of the studio ([`App::studio`]), in the first
/// `len` input bytes. 1 when a song is open to take it; 0 otherwise.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_studio(ui: *mut Ui, len: u32) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    let text = (ui.input.get(..len as usize)).and_then(|b| core::str::from_utf8(b).ok());
    let taken = ui
        .app
        .as_mut()
        .zip(text)
        .map(|(app, text)| app.studio(text));
    u32::from(taken.is_some())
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
    let rests = |at| app.rests_on(at);
    let (mut input, _) = ui.page.read(bytes, seconds, &rests, &mut ui.host);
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
            Host::Closing => app.closing(),
            Host::Note(slot, text) => app.note(slot, text),
            Host::Press(timing) => app.press(&timing),
            Host::Ports(ports) => app.ports(ports),
            Host::Outputs(outputs) => app.outputs(outputs),
            Host::Cap(cap) => app.cap(cap),
            Host::Library(kept) => app.library(kept),
            Host::Export(export) => app.exported(export),
            Host::Share(share) => app.shared(share, seconds * 1000.0),
            Host::Mic(mic) => app.listening(mic),
            Host::Input(late) => app.input(late),
            Host::Elsewhere => app.elsewhere(),
            Host::Studied(hash, study) => app.studied(&hash, study.map(|s| *s)),
        }
    }
    let mut frame = app.frame(input);
    ui.page_records.clear();
    let saved = app.saved();
    for (kind, bytes) in [
        (wire::output::SEGMENT, saved.segment.unwrap_or_default()),
        (wire::output::JOURNAL, saved.journal),
    ] {
        if !bytes.is_empty() {
            wire::record(&mut ui.page_records, kind, |b| b.extend(bytes));
        }
    }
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
    if let Some(key) = (app.wants_study()).and_then(|hash| confu_assets::parse_key(&hash)) {
        wire::record(&mut ui.page_records, wire::output::STUDY, |b| b.extend(key));
    }
    match app.asks() {
        Some(Ask::Take) => wire::record(&mut ui.page_records, wire::output::CHOOSE_TAKE, |_| {}),
        Some(Ask::Library) => wire::record(&mut ui.page_records, wire::output::LIBRARY, |_| {}),
        Some(ask @ (Ask::LoadTake(key) | Ask::LoadSound(_, key))) => {
            let to = u32::from(matches!(ask, Ask::LoadSound(..)));
            wire::record(&mut ui.page_records, wire::output::PICK, |b| {
                b.extend(key);
                b.extend(to.to_le_bytes());
            });
        }
        Some(Ask::Forget(key)) => {
            let played = u32::from(app.holds(&key));
            wire::record(&mut ui.page_records, wire::output::FORGET, |b| {
                b.extend(key);
                b.extend(played.to_le_bytes());
            });
        }
        Some(Ask::Sound(_)) => {
            wire::record(&mut ui.page_records, wire::output::CHOOSE_SOUND, |_| {});
        }
        Some(Ask::SaveSettings) => {
            let file = app.settings_file();
            wire::record(&mut ui.page_records, wire::output::SAVE_SETTINGS, |b| {
                b.extend_from_slice(file.as_bytes());
            });
        }
        Some(Ask::LoadSettings) => {
            wire::record(&mut ui.page_records, wire::output::LOAD_SETTINGS, |_| {});
        }
        Some(Ask::SavePresets) => {
            let file = app.presets_file();
            wire::record(&mut ui.page_records, wire::output::SAVE_PRESETS, |b| {
                b.extend_from_slice(file.as_bytes());
            });
        }
        Some(Ask::LoadPresets) => {
            wire::record(&mut ui.page_records, wire::output::LOAD_PRESETS, |_| {});
        }
        Some(Ask::LoadScale(_)) => {
            wire::record(&mut ui.page_records, wire::output::LOAD_SCALE, |_| {});
        }
        Some(Ask::ExportSound | Ask::ExportStems) => {
            let job = app.export_job();
            wire::record(&mut ui.page_records, wire::output::EXPORT, |b| {
                b.extend(job)
            });
        }
        Some(Ask::OurKit(..) | Ask::SampleKit(_)) => {
            if let Some(job) = app.kit_job() {
                wire::record(&mut ui.page_records, wire::output::SAMPLE_KIT, |b| {
                    b.extend(job)
                });
            }
        }
        Some(Ask::StopSound) => {
            wire::record(&mut ui.page_records, wire::output::STOP_EXPORT, |_| {});
        }
        Some(Ask::SaveSound) => {
            wire::record(&mut ui.page_records, wire::output::SAVE_EXPORT, |_| {});
        }
        Some(ask @ (Ask::Share(_) | Ask::Catch(_) | Ask::EndShare)) => {
            let bars = match ask {
                Ask::Share(bars) => bars as i32,
                Ask::Catch(bars) => -(bars as i32),
                _ => 0,
            };
            wire::record(&mut ui.page_records, wire::output::SHARE, |b| {
                b.extend(bars.to_le_bytes());
            });
        }
        Some(ask @ (Ask::Mic(_) | Ask::EndMic)) => {
            let on = u32::from(ask != Ask::EndMic);
            wire::record(&mut ui.page_records, wire::output::MIC, |b| {
                b.extend(on.to_le_bytes());
            });
        }
        Some(Ask::Input(on)) => {
            wire::record(&mut ui.page_records, wire::output::INPUT, |b| {
                b.extend(u32::from(on).to_le_bytes());
            });
        }
        Some(Ask::Outputs(ask)) => {
            wire::record(&mut ui.page_records, wire::output::OUTPUTS, |b| {
                b.extend(u32::from(ask).to_le_bytes());
            });
        }
        Some(ask @ (Ask::Caps | Ask::ImportCap | Ask::ShareCap(_) | Ask::DeleteCap(_))) => {
            let (what, own) = match ask {
                Ask::ImportCap => (1, 0),
                Ask::ShareCap(own) => (2, own),
                Ask::DeleteCap(own) => (3, own),
                _ => (0, 0_u32),
            };
            wire::record(&mut ui.page_records, wire::output::CAPS, |b| {
                b.extend([what, own].map(u32::to_le_bytes).concat());
            });
        }
        Some(Ask::SendTake(to)) => {
            wire::record(&mut ui.page_records, wire::output::SEND_TAKE, |b| {
                b.extend((to as u32).to_le_bytes());
            });
        }
        Some(Ask::SaveSong(track)) => {
            if let Some(file) = song_record(app, track) {
                wire::record(&mut ui.page_records, wire::output::SAVE_SONG, |b| {
                    b.extend(file)
                });
            }
        }
        Some(Ask::OpenSong) => {
            wire::record(&mut ui.page_records, wire::output::OPEN_SONG, |_| {});
        }
        Some(Ask::Ours(song)) => {
            wire::record(&mut ui.page_records, wire::output::OURS, |b| {
                b.extend(song.file().as_bytes());
            });
        }
        Some(Ask::Kept) => wire::record(&mut ui.page_records, wire::output::KEPT, |_| {}),
        Some(Ask::Reopen) => wire::record(&mut ui.page_records, wire::output::REOPEN, |_| {}),
        None => {}
    }
    wire::write(frame, &app.messages(), &ui.page_records, &mut ui.output);
    u32::try_from(ui.output.len()).unwrap_or(0)
}

/// Takes a recording by its key, its canonical byte length, its name's
/// length and the name, then the wave a player's screen draws of it:
/// the player when `to` is 0, whose engine has it already, with 1 the
/// sampler [`Ask::Sound`] was for, with 2 a sampler track, with 3 the
/// drums asked for ([`App::kit_sampled`]), or from 4 the player with that id
/// less 4, which had it ([`App::recall`]; no bytes: it is gone). Returns zero on success or the
/// reason's length at `ui_output`.
///
/// # Safety
/// `ui` comes from `ui_create` and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_take(ui: *mut Ui, len: u32, to: u32) -> u32 {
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
        let (size, rest) = size.split_first_chunk().ok_or("Missing take size.")?;
        let (named, rest) = rest.split_first_chunk().ok_or("Missing take name.")?;
        let named = u32::from_le_bytes(*named) as usize;
        let (name, wave) = rest.split_at_checked(named).ok_or("Missing take name.")?;
        let take = confu_song::SampleRef {
            hash: confu_assets::sha256::letters(key),
            bytes: u32::from_le_bytes(*size) as usize,
            name: String::from_utf8_lossy(name).into_owned(),
        };
        let app = ui.app.as_mut().ok_or("Open a song first.")?;
        match to {
            1 => app.load_sound(take),
            3 => app.kit_sampled(take),
            2 => app.take_on_track(take),
            4.. => {
                app.recall(to as usize - 4, take, confu_assets::wave::Wave::parse(wave));
                Ok(())
            }
            _ => {
                app.select_take(take)?;
                if let Some(wave) = confu_assets::wave::Wave::parse(wave) {
                    app.draw_take(wave);
                }
                Ok(())
            }
        }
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

/// The colour the desk is painted in, `0xRRGGBB`, for what the page shows
/// round the studio; 0 with no song open.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_desk(ui: *const Ui) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let app = unsafe { ui.as_ref() }.and_then(|ui| ui.app.as_ref());
    app.map_or(0, |app| {
        let desk = app.tokens().colours.surface;
        u32::from_be_bytes([0, desk.r, desk.g, desk.b])
    })
}

/// A MIDI controller moved, at `seconds` on the frames' clock. Returns 1 if
/// the song has that knob: the message is then not for the engine, and a
/// frame shows what it turned.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_knob(
    ui: *mut Ui,
    channel: u32,
    controller: u32,
    value: u32,
    seconds: f64,
) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let app = unsafe { ui.as_mut() }.and_then(|ui| ui.app.as_mut());
    let [channel, controller, value] = [channel, controller, value].map(|n| n as u8);
    app.is_some_and(|app| app.knob(channel, controller, value, seconds * 1000.0))
        .into()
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

/// Writes the song as [`wire::output::SAVE_SONG`] gives it at [`ui_output`],
/// for the page to keep aside; returns its length, 0 with no song open.
///
/// # Safety
/// `ui` comes from [`ui_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ui_song(ui: *mut Ui) -> u32 {
    // SAFETY: the caller passes a live interface, used by one thread.
    let Some(ui) = (unsafe { ui.as_mut() }) else {
        return 0;
    };
    let song = ui.app.as_ref().and_then(|app| song_record(app, None));
    ui.output = song.unwrap_or_default();
    u32::try_from(ui.output.len()).unwrap_or(0)
}

/// The song, or `track` alone, as [`wire::output::SAVE_SONG`] says.
fn song_record(app: &App, track: Option<BlockId>) -> Option<Vec<u8>> {
    let (name, song) = app.song_file(track)?;
    let mut b = u32::from(track.is_some()).to_le_bytes().to_vec();
    b.extend((name.len() as u32).to_le_bytes());
    b.extend(name.as_bytes());
    b.extend(song.as_bytes());
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes `bytes` where the page would, and their length.
    fn give(ui: *mut Ui, bytes: &[u8]) -> u32 {
        let len = u32::try_from(bytes.len()).unwrap();
        // SAFETY: a live interface, with room for `len` bytes.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), ui_input(ui, len), bytes.len()) };
        len
    }

    /// The `len` bytes the page would read back.
    fn taken(ui: *mut Ui, len: u32) -> Vec<u8> {
        // SAFETY: a live interface that wrote `len` bytes.
        unsafe { core::slice::from_raw_parts(ui_output(ui), len as usize) }.to_vec()
    }

    #[test]
    fn a_page_without_an_interface_gets_nothing() {
        let none = core::ptr::null_mut();
        // SAFETY: every call takes null for no interface.
        unsafe {
            assert!(ui_input(none, 8).is_null());
            assert!(ui_output(none).is_null());
            ui_resync(none);
            let calls = [ui_theme, ui_file, ui_settings];
            assert_eq!(calls.map(|call| call(none, 0)), [0; 3]);
            assert_eq!(ui_take(none, 0, 0), 0);
            assert_eq!(ui_open(none, 0, 0), 0);
            assert_eq!(ui_frame(none, 0, 0.0), 0);
            assert_eq!(ui_patch(none), 0);
            assert_eq!(ui_song(none), 0);
        }
    }

    /// Every call with nothing to read, before a song and after, and with
    /// what the page sends.
    #[test]
    fn the_page_drives_an_interface_through_its_calls() {
        let mut records = Vec::new();
        let size = [320.0_f32, 200.0, 1.0].map(f32::to_le_bytes).concat();
        wire::record(&mut records, wire::input::RESIZE, |b| b.extend(size));
        let ui = ui_create();
        // SAFETY: a live interface, used by this thread alone and freed once.
        unsafe {
            ui_resync(ui);
            assert_eq!((ui_frame(ui, 0, 0.0), ui_patch(ui)), (0, 0));
            assert_eq!((ui_theme(ui, 0), ui_file(ui, 0)), (0, 0));
            assert_eq!(ui_settings(ui, 0), 0, "no song is open");
            let why = ui_take(ui, 0, 0);
            assert_eq!(taken(ui, why), b"Missing take key.");
            let why = ui_open(ui, 0, 0);
            assert!(!taken(ui, why).is_empty(), "an empty song says why");
            // More than the page wrote.
            let why = ui_open(ui, 9, 0);
            assert_eq!(taken(ui, why), b"the song is longer than the input");
            let why = ui_open(ui, give(ui, b"no song"), 0);
            assert!(!taken(ui, why).is_empty(), "nor is this one");
            assert_eq!(ui_theme(ui, give(ui, b"stage")), 0);
            assert_eq!(ui_desk(ui), 0);
            assert_eq!(ui_settings(ui, give(ui, b"{}")), 0);
            assert_eq!(ui_file(ui, give(ui, b"no such face\n{}")), 0);
            assert!(ui_take(ui, give(ui, &[0; 36]), 0) > 0);
            assert_eq!(ui_frame(ui, give(ui, &records), 0.0), 0);
            // Miri takes over nine minutes for the rest, which reads and
            // writes the page's bytes as the calls above do.
            if cfg!(miri) {
                drop(Box::from_raw(ui));
                return;
            }

            let song = Project::legacy_factory().to_json();
            assert_eq!(ui_open(ui, give(ui, song.as_bytes()), 0), 0);
            assert_eq!(ui_theme(ui, 0), 0, "a theme has a name");
            assert_eq!(ui_desk(ui), 0x00c0_bdb9);
            assert_eq!(ui_theme(ui, give(ui, b"stage")), 1);
            assert_eq!(ui_desk(ui), 0x000b_152d, "the desk of the look");
            assert_eq!(ui_settings(ui, give(ui, b"{}")), 1);
            assert_eq!(ui_file(ui, give(ui, b"no such face\n{}")), 0);
            let why = ui_take(ui, give(ui, &[0; 36]), 0);
            assert!(why > 0, "a take that no engine holds");
            assert!(taken(ui, ui_patch(ui)).starts_with(b"{"));
            ui_resync(ui);

            let written = ui_frame(ui, give(ui, &records), 0.0);
            assert!(written > 0 && written.is_multiple_of(4), "{written} bytes");
            assert_eq!(taken(ui, written).len(), written as usize);
            drop(Box::from_raw(ui));
        }
    }
}
