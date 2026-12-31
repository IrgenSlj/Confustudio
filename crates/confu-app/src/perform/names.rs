//! The names of the strip's round parts: they show from the first touch
//! until a while after the last, then fade.

use egui::Ui;

/// How long a name stays after the last touch, and how long it takes to
/// come and to go, in seconds.
const STAYS: f64 = 2.5;
const COMES: f64 = 0.08;
const GOES: f64 = 0.35;

/// When a part's name shows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Name {
    /// When it began to show, and the last touch.
    times: Option<[f64; 2]>,
    /// Where its knob stood in the last frame.
    travel: f32,
}

impl Name {
    /// How strongly it shows at `now`, `touched` or not; `still` without
    /// fades.
    fn strength(&mut self, touched: bool, now: f64, still: bool) -> f32 {
        let left = |last: f64| {
            if still {
                0.0
            } else {
                1.0 - (now - last - STAYS) / GOES
            }
        };
        if touched {
            let seen = self
                .times
                .map_or(0.0, |[_, last]| left(last).clamp(0.0, 1.0));
            // One that is going comes back from where it is.
            let from = self.times.filter(|&[_, last]| now - last <= STAYS);
            let from = from.map_or(now - seen * COMES, |[from, _]| from);
            self.times = Some([from, now]);
        }
        let Some([from, last]) = self.times else {
            return 0.0;
        };
        if now - last > STAYS {
            return left(last).max(0.0) as f32;
        }
        if still {
            1.0
        } else {
            ((now - from) / COMES).min(1.0) as f32
        }
    }

    /// [`Self::strength`] in this frame, and the next frame asked for.
    pub fn show(&mut self, ui: &Ui, touched: bool) -> f32 {
        let now = ui.input(|i| i.time);
        // The device's own still look has no animations.
        let still = ui.style().animation_time == 0.0;
        let shows = self.strength(touched, now, still);
        let Some([_, last]) = self.times else {
            return shows;
        };
        let rests = last + STAYS - now;
        if shows >= 1.0 && rests >= 0.0 {
            ui.ctx().request_repaint_after_secs(rests as f32 + 0.001);
        } else if shows > 0.0 || rests >= 0.0 {
            ui.ctx().request_repaint();
        }
        shows
    }

    /// Whether the knob at `travel` moved since the last frame under a
    /// finger: egui itself knows only of the first one.
    pub fn turned(&mut self, ui: &Ui, travel: f32) -> bool {
        let moved = core::mem::replace(&mut self.travel, travel) != travel;
        moved && ui.input(|i| i.any_touches() || i.pointer.any_down())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::tests::Harness;
    use confu_widgets::strings::Text;
    use egui::accesskit::{Action, ActionRequest, TreeId};
    use egui::{Event, Rect, pos2, vec2};

    #[test]
    fn the_knob_in_use_says_its_value_and_the_other_nothing() {
        let mut h = Harness::new();
        let mut strip = crate::perform::State::default();
        let band = Rect::from_min_size(pos2(0.0, 0.0), vec2(924.0, 104.0));
        h.frame_in(&mut strip, band, Vec::new());
        let says = |h: &Harness, word: &str| h.words.iter().any(|w| w.starts_with(word));
        assert!(says(&h, "FILL"));
        assert!(!says(&h, "BPM") && !says(&h, "SWING"), "{:?}", h.words);
        let focus = Event::AccessKitActionRequest(ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: h.node(Text::Tempo.name()),
            data: None,
        });
        h.frame_in(&mut strip, band, vec![focus]);
        h.frame_in(&mut strip, band, Vec::new());
        let song = h.session.cue().song;
        let tempo = h.session.project().song(song).expect("a song").tempo;
        assert!(says(&h, &format!("BPM {tempo:.0}")), "{:?}", h.words);
        assert!(!says(&h, "SWING"), "only the one in use");
    }

    #[test]
    fn a_name_comes_with_a_touch_and_goes_a_while_after_the_last() {
        let mut name = Name::default();
        assert_eq!(name.strength(false, 5.0, false), 0.0, "at rest");
        assert_eq!(name.strength(true, 10.0, false), 0.0);
        assert!((name.strength(false, 10.04, false) - 0.5).abs() < 0.01);
        assert_eq!(name.strength(true, 11.0, false), 1.0);
        assert_eq!(name.strength(false, 13.4, false), 1.0, "it stays");
        let going = name.strength(false, 13.675, false);
        assert!((going - 0.5).abs() < 0.01, "{going}");
        let back = name.strength(true, 13.675, false);
        assert!((back - going).abs() < 0.01, "back from where it was");
        assert_eq!(name.strength(false, 13.8, false), 1.0);
        assert_eq!(name.strength(false, 20.0, false), 0.0);
        // With less motion it is there or not.
        assert_eq!(name.strength(true, 30.0, true), 1.0);
        assert_eq!(name.strength(false, 32.49, true), 1.0);
        assert_eq!(name.strength(false, 32.51, true), 0.0);
    }
}
