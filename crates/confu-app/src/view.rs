//! The views. They read the session each frame and return actions; they
//! never write the song. Plain controls until the device scene lands: a
//! transport bar and one strip per track.

use confu_session::{Input, Session, State};
use confu_song::{BlockId, Command, Cue, Project, Slot, TEMPO_RANGE, Track, descriptor};
use egui::{PointerButton, Response, Ui};

use crate::app::Action;

/// Draws every view into `ui` and collects what they ask for.
pub fn show(ui: &mut Ui, session: &Session, actions: &mut Vec<Action>) {
    egui::CentralPanel::default().show(ui, |ui| {
        transport(ui, session, actions);
        ui.separator();
        let project = session.project();
        for track in project.tracks() {
            strip(ui, project, track, actions);
        }
    });
}

fn transport(ui: &mut Ui, session: &Session, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let playing = !matches!(session.transport().state(), State::Stopped);
        let r = ui.button(if playing { "Pause" } else { "Play" });
        if pressed(ui, &r) {
            actions.push(Action::Transport(Input::PlayPause));
        }
        let r = ui.button("Stop");
        if pressed(ui, &r) {
            actions.push(Action::Transport(Input::Stop));
        }
        let project = session.project();
        let song = Cue::first(project).song;
        if let Some(mut tempo) = project.song(song).map(|s| s.tempo) {
            let label = ui.label("Tempo");
            let r = ui
                .add(
                    egui::DragValue::new(&mut tempo)
                        .range(TEMPO_RANGE.0..=TEMPO_RANGE.1)
                        .speed(0.5)
                        .fixed_decimals(1)
                        .suffix(" BPM"),
                )
                .labelled_by(label.id);
            actions.extend(edit(&r, || Command::SetTempo { song, tempo }));
        }
        if ui.button("Undo").clicked() {
            actions.push(Action::Undo);
        }
        if ui.button("Redo").clicked() {
            actions.push(Action::Redo);
        }
    });
}

/// A track's name, its channel fader and its mute.
fn strip(ui: &mut Ui, project: &Project, track: &Track, actions: &mut Vec<Action>) {
    let Some(channel) = project.topology().voice(track.target).map(|v| v.channel) else {
        return;
    };
    let mixer: BlockId = Slot::MIXER;
    ui.horizontal(|ui| {
        ui.label(&track.name);
        let gain = format!("ch{}_gain", channel + 1);
        if let Some((mut db, min, max)) = param(project, mixer, &gain) {
            let r = ui
                .add(
                    egui::Slider::new(&mut db, min..=max)
                        .suffix(" dB")
                        .fixed_decimals(1),
                )
                .accessible_name(format!("{} level", track.name));
            actions.extend(edit(&r, || set(mixer, gain, db)));
        }
        let mute = format!("ch{}_mute", channel + 1);
        if let Some((value, _, _)) = param(project, mixer, &mute) {
            let mut muted = value >= 0.5;
            let r = ui
                .toggle_value(&mut muted, "Mute")
                .accessible_name(format!("{} mute", track.name));
            if r.changed() {
                actions.push(Action::Edit(set(
                    mixer,
                    mute,
                    if muted { 1.0 } else { 0.0 },
                )));
            }
        }
    });
}

/// A param's value in the song (its default when unset) and its range.
fn param(project: &Project, block: BlockId, id: &str) -> Option<(f64, f64, f64)> {
    let module = project.topology().blocks().find(|b| b.id == block)?.module;
    let p = descriptor(module)?.params.iter().find(|p| p.id == id)?;
    let value = project
        .param(block, id)
        .unwrap_or_else(|| project.parameter_default(block, p));
    Some((value, f64::from(p.min), f64::from(p.max)))
}

fn set(block: BlockId, id: String, value: f64) -> Command {
    Command::SetParam {
        block,
        id,
        value: Some(value),
    }
}

/// What a control's response asks: while pressed, its gesture, one undo
/// step however long the drag; otherwise an edit when its value changed
/// (a key, an assistive action).
fn edit(r: &Response, command: impl FnOnce() -> Command) -> Option<Action> {
    let command = r.changed().then(command);
    if r.is_pointer_button_down_on() {
        Some(Action::Gesture {
            id: r.id.value(),
            command,
        })
    } else {
        command.map(Action::Edit)
    }
}

/// Acts on the press, not the release, so a transport key sounds when the
/// finger lands. Keyboard and assistive clicks still count.
fn pressed(ui: &Ui, r: &Response) -> bool {
    (r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()))
        || (r.clicked() && !r.clicked_by(PointerButton::Primary))
}
