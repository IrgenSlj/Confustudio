//! What stands along the window's edges, where a thumb reaches it: the side
//! tabs, the tapes and the keys under the console.

use super::*;

/// The owner's phone, in its browser.
const PHONE: Vec2 = vec2(393.0, 689.0);

/// The keys under the console take a finger from the console down to the
/// window's foot and stand well over it: a phone's browser keeps the taps
/// along the foot of the page for its own bar.
#[test]
fn the_keys_under_the_console_stand_clear_of_the_windows_foot() {
    for window in [PHONE, vec2(390.0, 844.0), vec2(430.0, 760.0)] {
        let mut d = Driver::sized(window);
        d.frame(Vec::new());
        for key in [Text::ZoomIn.name(), Text::DecksView.name()] {
            let takes = d.node(key).bounds().expect("drawn");
            let [top, bottom] = [takes.y0, takes.y1].map(|y| y as f32 * d.scale());
            assert!((bottom - window.y).abs() < 0.5, "{key} to {bottom}");
            assert!(bottom - top >= 48.0, "{key} from {top}");
            // High on it, where the browser lets a tap through.
            let at = pos2(d.centre(key).x, top + 3.0);
            d.down(at);
            d.up(at);
            d.frame(Vec::new());
            let back = [Text::Fit.name(), Text::ConsoleView.name()];
            let back = back.into_iter().find(|k| d.shows(k));
            d.tap(back.unwrap_or_else(|| panic!("{key} does nothing")));
            d.frame(Vec::new());
        }
    }
}

/// The side tabs reach almost to the window's edges, and the console keeps
/// its place and its size.
#[test]
fn the_side_tabs_reach_almost_to_the_windows_edges() {
    for window in [PHONE, vec2(1280.0, 800.0)] {
        let mut d = Driver::sized(window);
        d.frame(Vec::new());
        let one = confu_app::stage::Stage::FIT.scale(window);
        let console = confu_app::stage::Stage::FIT.device(window);
        assert_eq!(d.scale(), one);
        let wide = |name: &str| {
            let at = d.node(name).bounds().expect("drawn");
            [at.x0, at.x1].map(|x| x as f32 * one)
        };
        let tab = wide(Text::ShowMixer.name());
        assert!((tab[0] - console.right()).abs() < 0.5, "{tab:?}");
        let more = confu_app::stage::TABS * one + 6.0;
        assert!(tab[1] - tab[0] >= more - 0.5, "{tab:?}: under {more}");
        let left = wide(Text::PlayTrackPads.name());
        assert!(console.left() - left[0] >= more - 2.0, "{left:?}");
        if window == PHONE {
            assert!(
                window.x - tab[1] <= 2.5 && left[0] <= 3.0,
                "{tab:?} {left:?}"
            );
        }
    }
}
