//! What a face's screens and lights say in place of their board's examples.

use confu_widgets::board::{Board, Boxed, Faces, Fill, Look, Ring};
use confu_widgets::strings::Text;
use confu_widgets::tokens::{Layer, Rgba};
use egui::{Context, Pos2, Shape, TextureHandle};

use super::deck::Light;
use super::{Console, effects, source};

/// What a board prints as an example, and its deck or its effects set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Print {
    /// The ring light, over the board's white one.
    Light,
    /// The take's tempo, in the wheel.
    Tempo,
    /// How far the fader is from the take's own speed.
    Change,
    /// How far it reaches.
    Range,
    /// A light beside it, by its place down from the middle one: lit from
    /// there to the cap.
    Step(i8),
    /// The take's name, round the wheel's middle.
    Name,
    /// The ring under it: how much of the take has played.
    Lap,
    /// What the wheel weighs, under its knob while it is in use.
    Weight,
    /// What the mixer's beat effect goes by.
    Effect(effects::Print),
    /// The number on a channel's selector, or what it chose instead.
    Source(usize),
}

/// Lights beside the tempo fader, from the middle one either way.
const STEPS: f32 = 8.0;

/// The room from a selector's words to its arrow, in sizes of its type.
const SOURCE: f32 = 1.6;

/// Letters of a name the arc over the wheel's middle holds.
const NAME: usize = 18;

impl Print {
    /// What `look`, of the control `name`, says.
    pub(super) fn of(name: &str, look: &Look) -> Option<Self> {
        if name == "bfx_screen" {
            return effects::Print::of(look).map(Self::Effect);
        }
        if let (Some(strip), Look::Text(_)) = (source::channel(name), look) {
            return Some(Self::Source(strip));
        }
        match look {
            Look::Text(label) => match &*label.text {
                "124.0" => Some(Self::Tempo),
                "+1.92%" => Some(Self::Change),
                "±10%" => Some(Self::Range),
                "JOG WEIGHT" => Some(Self::Weight),
                _ => None,
            },
            Look::Curved(name) if name.text == "TRACK NAME · ARTIST" => Some(Self::Name),
            Look::Ring(ring) if ring.arc.is_some() => Some(Self::Lap),
            _ => None,
        }
    }

    /// `look`, saying what `face`'s deck does; none for nothing.
    pub(super) fn says(self, look: &Look, face: &Console, [red, out]: [Rgba; 2]) -> Option<Look> {
        let mut look = look.clone();
        match (self, &mut look, &face.lap) {
            (Self::Light, Look::Ring(ring), _) => match face.light {
                Light::Off => return None,
                Light::Air => {
                    ring.ink = red;
                    ring.glow = vec![Layer {
                        inset: false,
                        offset: [0.0; 2],
                        blur: 2.0 * ring.width,
                        spread: 0.0,
                        colour: red,
                    }];
                }
                Light::Blink => ring.ink = out,
            },
            (Self::Tempo, Look::Text(label), _) => {
                let speed = f64::from(face.speed());
                label.text = crate::deck::tempo(face.beat.map(f64::from), speed, 1);
            }
            (Self::Change, Look::Text(label), _) => {
                label.text = crate::deck::change(face.speed());
            }
            (Self::Range, Look::Text(label), _) => {
                label.text = face.range().1.to_owned();
            }
            (Self::Weight, Look::Text(label), _) => {
                let turn = face.live.weight.map(|k| face.turns[k])?;
                (face.weigh.1 > 0.0).then_some(())?;
                label.text = format!("{} {:.0}%", label.text, turn * 100.0);
                label.ink.a = (f32::from(label.ink.a) * face.weigh.1) as u8;
            }
            (Self::Step(k), Look::Box(_), _) => {
                let k = f32::from(k);
                let far = -k.signum() * face.up() * STEPS;
                (far > k.abs() - 1.0 && k != 0.0).then_some(())?;
            }
            (Self::Name, Look::Curved(over), Some((name, _))) => {
                let long = name.chars().count() > NAME;
                let shown = name.chars().take(if long { NAME - 1 } else { NAME });
                over.text = shown.flat_map(char::to_uppercase).collect();
                over.text.extend(long.then_some('…'));
            }
            (Self::Lap, Look::Ring(ring), Some((_, done))) => {
                let (start, _) = ring.arc?;
                ring.arc = (*done > 0.0).then_some((start, done * std::f32::consts::TAU));
                ring.arc?;
            }
            (Self::Source(strip), Look::Text(label), _) => {
                if face.hears == Some(strip) {
                    label.text = Text::InputShort.name().to_owned();
                    // Its box is as narrow as the number in it.
                    label.room = label.room.max(SOURCE * label.size);
                }
            }
            (Self::Effect(print), Look::Text(label), _) => label.text = print.says(&face.rack)?,
            _ => return None,
        }
        Some(look)
    }
}

/// The ring light over the board's own: from the edge of the box that glows,
/// the first of the wheel's to be blurred, in to the box on top of it.
fn light(board: &Board, jog: u16) -> Option<Look> {
    let boxes = board.looks.iter().filter(|p| p.control == Some(jog));
    let mut boxes = boxes.filter_map(|p| match &p.look {
        Look::Box(b) => Some(b),
        _ => None,
    });
    boxes.find(|b| b.blur > 0.0)?;
    let (lit, inner) = (boxes.next()?.rect, boxes.next()?.rect);
    let [out, inside] = [lit, inner].map(|r| r.width() / 2.0);
    Some(Look::Ring(Ring {
        centre: lit.center(),
        radius: (out + inside) / 2.0,
        width: out - inside,
        ink: Rgba::default(),
        arc: None,
        glow: Vec::new(),
    }))
}

/// The lights beside the tempo fader, lit: their sockets, the ones in a row
/// down its side, in the colour and glow of the screen that says its reach.
fn steps(board: &Board, looks: &[(Print, Look)]) -> Vec<(Print, Look)> {
    let label = looks.iter().find_map(|(print, look)| match look {
        Look::Text(label) if *print == Print::Range => Some(label),
        _ => None,
    });
    let (Some(label), Some(tempo)) = (label, board.control("tempo")) else {
        return Vec::new();
    };
    let sockets = board.looks.iter().filter_map(|p| match &p.look {
        Look::Box(b) if p.control == Some(tempo) && b.radii[0] >= b.rect.height() / 2.0 => Some(b),
        _ => None,
    });
    let lit = |(k, socket): (i8, &Boxed)| {
        let fills = vec![Fill::Solid(label.ink)];
        let shadows = label.glow.clone();
        let lit = Boxed {
            fills,
            shadows,
            ..socket.clone()
        };
        (Print::Step(k - STEPS as i8), Look::Box(lit))
    };
    (0..).zip(sockets).map(lit).collect()
}

/// The looks that follow a deck or an effect, and what paints them.
pub(super) struct Prints {
    looks: Vec<(Print, Look)>,
    /// The board's ramps, without its looks.
    board: Board,
    faces: Faces,
    at: (Pos2, f32, TextureHandle),
}

impl Prints {
    /// Those of `board`, with their places in its looks.
    pub(super) fn of(
        board: &Board,
        faces: &Faces,
        (origin, ppp, atlas): (Pos2, f32, &TextureHandle),
    ) -> (Self, Vec<usize>) {
        let found = board.looks.iter().enumerate();
        let (places, mut looks): (_, Vec<_>) = found
            .filter_map(|(i, p)| {
                let name = p.control.map_or("", |c| &*board.controls[usize::from(c)]);
                Some((i, (Print::of(name, &p.look)?, p.look.clone())))
            })
            .unzip();
        looks.extend(steps(board, &looks));
        let light = board.control("jog").and_then(|jog| light(board, jog));
        looks.extend(light.map(|look| (Print::Light, look)));
        let prints = Self {
            looks,
            board: Board {
                size: board.size,
                looks: Vec::new(),
                controls: Vec::new(),
                ramps: board.ramps.clone(),
                kinds: Vec::new(),
            },
            faces: faces.clone(),
            at: (origin, ppp, atlas.clone()),
        };
        (prints, places)
    }

    /// The shapes that say what `face`'s deck does, its ring light red or out
    /// in `inks`.
    pub(super) fn show(&self, ctx: &Context, face: &Console, inks: [Rgba; 2]) -> Vec<Shape> {
        let said = (self.looks.iter()).filter_map(|(p, look)| p.says(look, face, inks));
        let said: Vec<Look> = said.collect();
        let (origin, ppp, atlas) = &self.at;
        (self.board).paint(ctx, &self.faces, (*origin, *ppp, atlas), said.iter())
    }
}
