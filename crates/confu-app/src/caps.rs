//! The caps a person puts on the knobs (Settings, Swap knobs). The page
//! draws each cap once and hands its picture over, so the app knows none by
//! name; what is worn where is a setting. A knob keeps its value, its
//! lights and its feel: only what turns on it changes.

use std::sync::Arc;

use egui::epaint::{Mesh, Vertex};
use egui::{
    Color32, ColorImage, Context, Id, Painter, Pos2, TextureHandle, TextureOptions, pos2, vec2,
};

use confu_widgets::strings::Text;

use crate::fittings::knob::SWEEP;

/// Where one cap is worn: on every knob of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The console's tempo.
    Tempo,
    /// The console's swing.
    Swing,
    /// Every strip of the mixer.
    Mixer,
    /// Every instrument's face.
    Instruments,
    /// Every pedal.
    Pedals,
}

impl Place {
    /// All of them, the console's first.
    pub const ALL: [Self; 5] = [
        Self::Tempo,
        Self::Swing,
        Self::Mixer,
        Self::Instruments,
        Self::Pedals,
    ];

    /// Its key in the settings.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Tempo => "bpm",
            Self::Swing => "swing",
            Self::Mixer => "mixer",
            Self::Instruments => "instruments",
            Self::Pedals => "pedals",
        }
    }

    /// Its name on its key.
    pub const fn text(self) -> Text {
        match self {
            Self::Tempo => Text::CapTempo,
            Self::Swing => Text::CapSwing,
            Self::Mixer => Text::CapMixer,
            Self::Instruments => Text::CapInstruments,
            Self::Pedals => Text::CapPedals,
        }
    }
}

/// What is worn at each place, by the caps' ids; empty for the knob's own.
pub type Chosen = [String; Place::ALL.len()];

/// A cap as the page draws it: `frames` pictures of one size in rows of
/// `cols`, from its least value to its most.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    /// What the settings keep it by.
    pub id: String,
    /// What people call it.
    pub name: String,
    /// Frames in a row.
    pub cols: u32,
    /// Frames in all.
    pub frames: u32,
    /// Whether it turns with the value.
    pub turns: bool,
    /// Its number, if it is the person's own; 0 for one of ours.
    pub own: u32,
    /// Whether the person just chose its file: it goes on at once.
    pub fresh: bool,
    /// Its body's radius and centre, as shares of a frame: the body fits
    /// the knob, and what hangs over it hangs over the lights.
    pub radius: f32,
    /// The body's centre, across and down.
    pub centre: [f32; 2],
    /// All its frames.
    pub image: ColorImage,
}

/// A cap ready to paint.
pub struct Cap {
    /// What the settings keep it by.
    pub id: String,
    /// What people call it.
    pub name: String,
    /// Its number, if it is the person's own; 0 for one of ours.
    pub own: u32,
    drawn: [u32; 2],
    turns: bool,
    radius: f32,
    centre: Pos2,
    picture: TextureHandle,
}

impl Cap {
    /// Paints it `travel` of its way round, its body `radius` wide about
    /// `at`.
    pub fn paint(&self, painter: &Painter, (at, radius): (Pos2, f32), travel: f32) {
        let [cols, frames] = self.drawn;
        let frame = (travel.clamp(0.0, 1.0) * (frames - 1) as f32).round() as u32;
        let cell = vec2(1.0 / cols as f32, 1.0 / frames.div_ceil(cols) as f32);
        let first = vec2((frame % cols) as f32, (frame / cols) as f32);
        let angle = if self.turns {
            SWEEP * (2.0 * travel - 1.0)
        } else {
            0.0
        };
        let turn = egui::emath::Rot2::from_angle(angle);
        let mut mesh = Mesh::with_texture(self.picture.id());
        mesh.vertices = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
            .map(|[x, y]| Vertex {
                pos: at + turn * ((pos2(x, y) - self.centre) * (radius / self.radius)),
                uv: ((first + vec2(x, y)) * cell).to_pos2(),
                color: Color32::WHITE,
            })
            .to_vec();
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        painter.add(mesh);
    }
}

/// What the knobs find in the context as they draw.
#[derive(Clone, Default)]
struct Worn(Arc<[Option<Arc<Cap>>; Place::ALL.len()]>);

/// Paints the cap worn at `place`, if any; else the knob draws its own.
pub(crate) fn wear(painter: &Painter, place: Place, at: (Pos2, f32), travel: f32) -> bool {
    let worn = (painter.ctx()).data(|d| d.get_temp::<Worn>(Id::NULL).unwrap_or_default());
    let cap = worn.0[place as usize].as_ref();
    cap.inspect(|cap| cap.paint(painter, at, travel)).is_some()
}

/// The caps the page has handed over: ours by name, then the person's.
#[derive(Default)]
pub struct Caps(pub(crate) Vec<Arc<Cap>>);

impl Caps {
    /// Takes `cap`, over an older one of its id.
    pub fn take(&mut self, ctx: &Context, cap: Drawn) {
        let cap = Arc::new(Cap {
            picture: ctx.load_texture(&cap.id, cap.image, TextureOptions::LINEAR),
            id: cap.id,
            name: cap.name,
            own: cap.own,
            drawn: [cap.cols, cap.frames],
            turns: cap.turns,
            radius: cap.radius,
            centre: cap.centre.into(),
        });
        self.0.retain(|kept| kept.id != cap.id);
        // Put in its place: a sort would weigh kilobytes more.
        let before = |kept: &&Arc<Cap>| (kept.own > 0, &kept.name) < (cap.own > 0, &cap.name);
        let at = self.0.iter().filter(before).count();
        self.0.insert(at, cap);
    }

    /// Takes away the person's cap of number `own`.
    pub fn delete(&mut self, own: u32) -> Option<Arc<Cap>> {
        let at = self.0.iter().position(|cap| cap.own == own && own > 0)?;
        Some(self.0.remove(at))
    }

    /// Dresses the knobs drawn in `ctx` as `chosen`; one whose cap is not
    /// here wears its own.
    pub fn dress(&self, ctx: &Context, chosen: &Chosen) {
        let of = |id: &String| self.0.iter().find(|cap| cap.id == *id).cloned();
        let worn = Worn(Arc::new(chosen.each_ref().map(of)));
        ctx.data_mut(|d| d.insert_temp(Id::NULL, worn));
    }
}
