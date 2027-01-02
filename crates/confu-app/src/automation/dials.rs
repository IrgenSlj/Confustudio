//! The LFO's own dials, under its wave: its clock, rate and depth, where it
//! starts and what starts it again, and how it comes in.

use confu_sdk::Curve;
use confu_widgets::strings::Text;
use egui::{Id, Rect, Ui};

use super::*;
use crate::bar::Look;
use crate::black;
use crate::control::Param;
use crate::dial::{self, Dial};

/// Points of drag that turn a dial of many places by one, and of a few.
const MANY: f32 = 2.0;
const FEW: f32 = 14.0;

/// The lengths of a wave the rate dial offers, in steps.
const RATES: [(f64, &str); 7] = [
    (1.0, "1/16"),
    (2.0, "1/8"),
    (4.0, "1/4"),
    (8.0, "1/2"),
    (16.0, "1 BAR"),
    (32.0, "2 BAR"),
    (64.0, "4 BAR"),
];

/// The dials in `row`, on a ribbon of their own.
pub(super) fn show(ui: &Ui, row: Rect, track: &Track, lfo: BlockId, look: &Look, asks: &mut Asks) {
    black::ribbon(ui.painter(), row, look.tokens);
    let look = &Look {
        ribbon: row,
        ..*look
    };
    let project = track.session.project();
    let param = |id: &str| Param::of(project, lfo, id);
    let synced = param("sync").is_none_or(|p| p.value(project) >= 0.5);
    let rate = if synced { "rate" } else { "hz" };
    let cells = [
        (Text::LfoSync, Text::SyncBox, "sync"),
        (Text::LfoRate, Text::RateBox, rate),
        (Text::LfoDepth, Text::DepthBox, ""),
        (Text::LfoPhase, Text::PhaseBox, "phase"),
        (Text::LfoRestart, Text::RestartBox, "restart"),
        (Text::LfoFade, Text::FadeBox, "fade"),
        (Text::LfoSlew, Text::SlewBox, "slew"),
    ];
    let wide = row.width() / cells.len() as f32;
    for (i, (name, caption, id)) in cells.into_iter().enumerate() {
        let left = row.left() + i as f32 * wide;
        let cell = Rect::from_x_y_ranges(left..=left + wide, row.y_range());
        let at = (black::inset(cell), Id::unique(("automation lfo", name)));
        let Some(param) = param(id) else {
            depth(ui, at, track, lfo, look, asks);
            continue;
        };
        let scale = Scale::of(&param);
        let dial = Dial {
            name,
            caption,
            value: Some(scale.place(&param, param.value(project))),
            range: 0..=scale.last(),
            rest: Some(scale.place(&param, f64::from(param.descriptor.default))),
            unit: if scale.last() < 20 { FEW } else { MANY },
            stride: 10,
            shown: &|v| {
                let read = scale.reads(&param, v);
                (read.to_uppercase(), read)
            },
            dim: false,
        };
        let turn = |v: i32| Some(param.set(scale.value(&param, v)));
        dial::show(ui, at, &dial, &turn, look, asks);
    }
}

fn depth(ui: &Ui, at: (Rect, Id), track: &Track, lfo: BlockId, look: &Look, asks: &mut Asks) {
    let route = track.route(lfo);
    let percent = |v: i32| (format!("{v}%"), format!("{v}%"));
    let dial = Dial {
        name: Text::LfoDepth,
        caption: Text::DepthBox,
        value: route.map(|r| (r.amount / FINE).round() as i32),
        range: -100..=100,
        rest: Some(0),
        unit: MANY,
        stride: 10,
        shown: &percent,
        dim: false,
    };
    let turn = |v: i32| {
        let route = route?;
        Some(Command::SetRoute {
            from: lfo,
            output: route.output,
            to: route.to,
            param: route.param.clone(),
            amount: Some(f64::from(v) * FINE),
        })
    };
    dial::show(ui, at, &dial, &turn, look, asks);
}

/// The places a dial of an LFO's param has.
#[derive(Clone, Copy)]
enum Scale {
    /// One a choice.
    Choices(i32),
    /// The [`RATES`].
    Rates,
    /// One a whole number up to this.
    Whole(i32),
    /// A hundredth of its travel each.
    Travel,
}

impl Scale {
    fn of(param: &Param) -> Self {
        let d = param.descriptor;
        match d.curve {
            Curve::Stepped(n) => Self::Choices(n as i32 - 1),
            _ if d.id == "rate" => Self::Rates,
            _ if d.id == "fade" => Self::Whole(d.max as i32),
            _ => Self::Travel,
        }
    }

    fn last(self) -> i32 {
        match self {
            Self::Choices(last) | Self::Whole(last) => last,
            Self::Rates => RATES.len() as i32 - 1,
            Self::Travel => 100,
        }
    }

    /// The place nearest `value`.
    fn place(self, param: &Param, value: f64) -> i32 {
        match self {
            Self::Choices(_) | Self::Whole(_) => {
                (value - f64::from(param.descriptor.min)).round() as i32
            }
            Self::Rates => {
                let off = |r: &(f64, &str)| (r.0.max(value) / r.0.min(value)).abs();
                let near =
                    (0..RATES.len()).min_by(|&a, &b| off(&RATES[a]).total_cmp(&off(&RATES[b])));
                near.unwrap_or(0) as i32
            }
            Self::Travel => (param.descriptor.to_normalized(value as f32) * 100.0).round() as i32,
        }
    }

    fn value(self, param: &Param, place: i32) -> f64 {
        match self {
            Self::Choices(_) | Self::Whole(_) => f64::from(param.descriptor.min) + f64::from(place),
            Self::Rates => RATES[(place.max(0) as usize).min(RATES.len() - 1)].0,
            Self::Travel => f64::from(param.descriptor.from_normalized(place as f32 / 100.0)),
        }
    }

    fn reads(self, param: &Param, place: i32) -> String {
        match self {
            Self::Rates => RATES[(place.max(0) as usize).min(RATES.len() - 1)]
                .1
                .to_owned(),
            _ => param.reads(self.value(param, place)),
        }
    }
}
