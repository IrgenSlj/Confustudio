//! GB-1's glass: the screensaver, or the screen with the song, the way
//! through the effects or the track's picture, its lines and its sliders.

use confu_song::{BlockId, Chain};

use super::*;
use crate::card::{self, Foot};
use crate::picture::{self, Scene};

/// What the screen is about.
struct About {
    /// The mixer is in the middle.
    mixer: bool,
    /// PROJECT has the glass to itself.
    song: bool,
    /// So has the way of the sound through these effects.
    chain: Option<Chain>,
    /// The instrument lies over the middle.
    sound: bool,
}

impl Consoles<'_> {
    /// The glass, with the panel `over` the middle, if one is.
    pub(super) fn glass(
        &mut self,
        ui: &mut Ui,
        chassis: &Chassis,
        over: Option<bay::Shows>,
        tokens: &Tokens,
    ) {
        let (now, still) = (self.glass.saver.1, self.glass.saver.2);
        if !self.glass.saver.0.shows() {
            self.screen(ui, chassis, over, tokens);
            self.glass.saver.0.ripple(ui, now, still);
            return;
        }
        let engine = self.glass.engine.as_ref();
        let playing = engine.is_some_and(|s| s.flags & status::PLAYING != 0);
        let at = (&mut *self.glass.saver.0, now, still);
        let stage = (chassis.screen, self.keys.first());
        let band = (self.session, tokens);
        saver::show(ui, stage, band, at, playing, &mut self.asks.actions);
    }

    /// The screen while the screensaver is away.
    fn screen(
        &mut self,
        ui: &mut Ui,
        chassis: &Chassis,
        over: Option<bay::Shows>,
        tokens: &Tokens,
    ) {
        let (session, middle, asks) = (self.session, &mut self.middle, &mut *self.asks);
        let glass = &self.glass;
        let about = About {
            mixer: over.is_none() && middle.views.area == Area::Mixer,
            song: over.is_none() && middle.views.area == Area::Project,
            chain: (over == Some(bay::Shows::Effects))
                .then(|| middle.views.effects.chain(session))
                .flatten(),
            sound: over == Some(bay::Shows::Instrument),
        };
        let asked = middle.views.mixer.asked(session);
        let wide = about.song || about.chain.is_some();
        let display = screen::display(chassis.glass(), wide);
        let hit = |seq| glass.saver.1 - glass.saver.0.hit(seq);
        let scene = scene(middle, glass, (session, tokens), &about, &hit);
        let foot = foot(ui, (middle, glass, asks), (session, &about), &scene);
        if let Some(target) = asked {
            screen::warn(ui, display, (target, session.project()), tokens);
        } else {
            // What is on show, where that is not the track.
            let instead = match about.chain {
                None => about.song.then(|| Text::SongTab.name().to_owned()),
                Some(Chain::Voice(_)) => None,
                Some(chain) => crate::chains::title(session, chain),
            };
            let place = (glass.engine.as_ref(), glass.settings);
            let at = (chassis.glass(), display, instead);
            screen::show(ui, at, session, place, tokens, &mut asks.actions);
            card::lines(ui, display, &foot, tokens, &mut asks.actions);
            let body = screen::body(chassis.glass(), display);
            if about.song {
                let from = (session, glass.engine.as_ref());
                middle.views.project.screen(ui, body, from, tokens, asks);
            } else if let Some(chain) = about.chain {
                bay::way::show(ui, body, (&middle.cx, chain), asks);
            } else {
                picture::show(ui, body, &scene, asks);
            }
        }
        if !wide {
            let held = middle.views.seq.held.filter(|_| !about.mixer);
            let (cx, wheel) = (&middle.cx, middle.views.wheel);
            let state = (wheel, cx.modes, about.mixer, held, cx.scene, glass.touched);
            let wheel = screen::wheel(chassis.glass());
            crate::sliders::show(ui, wheel, session, state, tokens, asks);
        }
        if asked.is_none() {
            card::show(ui, display, &foot, tokens, &mut asks.actions);
        }
    }
}

/// What the picture is drawn from; `hit` is how long ago a track last did.
fn scene<'a>(
    middle: &'a Middle<'_>,
    glass: &'a Glass<'_>,
    (session, tokens): (&'a Session, &'a Tokens),
    about: &About,
    hit: &'a dyn Fn(BlockId) -> f64,
) -> Scene<'a> {
    Scene {
        session,
        engine: glass.engine.as_ref(),
        sound: about.sound,
        area: middle.views.area,
        studies: middle.cx.studies,
        taps: middle.cx.taps,
        modes: middle.cx.modes,
        held: middle.views.seq.held.filter(|_| !about.mixer),
        locking: middle.cx.scene,
        bank: middle.views.wheel.bank,
        touched: glass.touched,
        hit,
        meters: &middle.views.mixer.meters,
        calm: glass.saver.2,
        tokens,
        font: glass.font,
    }
}

/// The screen's last lines: what a finger turns, or what there is to know.
fn foot<'a>(
    ui: &Ui,
    (middle, glass, asks): (&Middle<'_>, &'a Glass<'_>, &Asks),
    (session, about): (&'a Session, &About),
    scene: &Scene<'_>,
) -> Foot<'a> {
    let touched = match glass.touched {
        Some(t) => {
            let project = session.project();
            let value = asks.curves.shown(&t.target, project).0;
            Some(t.target.says(project, value))
        }
        None => reach::says(ui.ctx(), session, middle.cx.scene)
            .or_else(|| middle.views.project.hint(session).filter(|_| about.song)),
    };
    let hint = match about.chain {
        _ if about.song => Some(Text::HintSong),
        Some(_) => None,
        None => picture::hint(ui.ctx(), scene),
    };
    Foot {
        session,
        engine: glass.engine.as_ref(),
        notes: glass.notes,
        on: glass.settings.status,
        touched,
        hint,
        waits: asks.curves.wait(),
        song: about.song,
    }
}
