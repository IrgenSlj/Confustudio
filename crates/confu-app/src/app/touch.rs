//! What a finger lands on: the frame's controls as the kernel's zones, the
//! double tap that zooms, and egui kept on the control the kernel chose.

use confu_surface::{FINGER, SLOP, landing};
use egui::LayerId;

use super::*;
use crate::asks::{DOUBLE_TAP_MS, near_keys};

/// The two taps of a double tap land this near each other, in the page's
/// pixels: a fingertip apart.
const NEAR: f32 = 48.0;

/// How far egui is to see a finger from where it is. The kernel gives a
/// finger beside a knob or a slider to it, so egui sees it there too, from
/// its press to its release, and scrolls nothing. So it does beside a key
/// drawn as [`near`]; any other key is pressed only where it is.
#[derive(Debug, Default)]
pub(super) struct Nudge {
    /// The fingers that landed beside a knob or a slider since the last
    /// frame: where, and how far off it.
    landed: Vec<(Point, Vec2)>,
    /// How far off is the finger that egui follows.
    by: Vec2,
}

impl Nudge {
    /// Follows `event`, still in the page's pixels, and moves it.
    pub(super) fn follow(&mut self, event: &mut Event) {
        match event {
            Event::PointerMoved(at) => *at += self.by,
            Event::PointerButton { pos, pressed, .. } => {
                if *pressed {
                    let on = |l: &&(Point, Vec2)| l.0 == Point::new(pos.x, pos.y);
                    self.by = (self.landed.iter().find(on)).map_or(Vec2::ZERO, |l| l.1);
                }
                *pos += self.by;
                if !*pressed {
                    self.by = Vec2::ZERO;
                }
            }
            Event::PointerGone => self.by = Vec2::ZERO,
            _ => {}
        }
    }

    /// Forgets the fingers that landed: their events are in.
    pub(super) fn settle(&mut self) {
        self.landed.clear();
    }
}

impl App {
    /// Follows a finger, a pen, or the mouse while it is pressed, at a point
    /// in the page's pixels. What it does shows on the next frame. Two
    /// taps on bare space zoom in there, or fit the device again; on or
    /// beside anything that takes a finger they do not.
    ///
    /// Zoomed in, what lies beside a control moves the view: a control is on
    /// it only from [`App::reach`], and a key not at all, though a tap
    /// there still presses a small one.
    pub fn touch(&mut self, mut touch: Touch, now_ms: f64) {
        let at = pos2(touch.at.x, touch.at.y);
        touch.reach = self.reach(touch.reach);
        let mut rest: Option<Vec<Zone>> = None;
        let pads = touch.phase == Phase::Down
            && landing(&self.zones, touch.at, touch.reach)
                .is_some_and(|zone| self.views.seq.owns(zone.owner));
        self.aside.follow(touch, pads, now_ms);
        if touch.phase == Phase::Down {
            // A finger ends the wheel's turn, as a press does.
            self.rest();
            // And wakes the screen, unless it taps the Band.
            self.saver.stir(now_ms);
            if !self.saver.covers(at / self.scale) && self.saver.stirred(now_ms) {
                self.ctx.request_repaint();
            }
            // The console it lands on is the one in hand, where it stands.
            if let Some(tab) = self.console_at(at / self.scale)
                && self.set.change(Change::Show(tab))
            {
                self.ctx.request_repaint();
            }
            if let Some(zone) = landing(&self.zones, touch.at, touch.reach)
                && !zone.rect.contains(touch.at)
                && (self.near.contains(&zone.rect) && !self.scrolls(touch.at)
                    || zone.policy == Policy::Newest
                        && self.controls.iter().any(|c| c.owner == zone.owner))
            {
                let on = Rect::from_min_max(
                    pos2(zone.rect.min.x, zone.rect.min.y),
                    pos2(zone.rect.max.x, zone.rect.max.y),
                );
                // Inside its edge, by a tenth of the way to its middle.
                let to = on.clamp(at).lerp(on.center(), 0.1);
                self.nudge.landed.push((touch.at, to - at));
            }
            // Zoomed in, one that lands beside a key is on what else is
            // there: a knob, what scrolls, or the bench.
            let key = |zone: &Zone| self.is_key(zone);
            if !self.stage.fitted()
                && landing(&self.zones, touch.at, touch.reach)
                    .is_some_and(|zone| key(zone) && !zone.rect.contains(touch.at))
            {
                rest = Some(self.zones.iter().filter(|z| !key(z)).copied().collect());
            }
        }
        if self.tapped_twice(touch, now_ms) {
            let mut stage = self.stage.refit();
            if self.stage.fitted() {
                self.zoom_bench(&mut stage, view::ZOOM_IN, at);
            }
            if self.view(stage) {
                self.ctx.request_repaint();
            }
        }
        let mut out = Vec::new();
        let zones = rest.as_deref().unwrap_or(&self.zones);
        self.surface.touch(touch, zones, &mut out);
        if touch.phase == Phase::Cancel && self.surface.contacts() == 0 {
            // egui keeps its drag until a button lifts, and none will. Here,
            // between frames, no widget takes it for a drop.
            self.ctx.stop_dragging();
        }
        if self.grip(out, now_ms) {
            self.ctx.request_repaint();
        }
    }

    /// How far beside a control a finger is still on it, of the `reach` it
    /// has over the whole device: zoomed in the controls are larger, so
    /// they need less, and what is between them is there to pan.
    fn reach(&self, reach: f32) -> f32 {
        reach / self.stage.zoom().max(1.0).powi(2)
    }

    /// Whether `zone` is pressed, not turned: a key, a pad or a track.
    fn is_key(&self, zone: &Zone) -> bool {
        zone.owner == 0 && zone.policy != Policy::Ground
            || self.views.seq.owns(zone.owner)
            || self.strip_zones.iter().any(|k| k.0 == zone.owner)
    }

    /// Who takes a finger that lands at `at`, in the page's pixels; 0 for a
    /// key and for what keeps it off the bench.
    pub fn lands_on(&self, at: Pos2) -> Option<u64> {
        landing(&self.zones, Point::new(at.x, at.y), 0.0).map(|zone| zone.owner)
    }

    /// Whether what `at` lies on scrolls under a finger.
    fn scrolls(&self, at: Point) -> bool {
        let on = |z: &Zone| z.policy == Policy::Slides && z.rect.contains(at);
        self.zones.iter().any(on)
    }

    /// Whether a finger landing `at`, in the page's pixels, holds a key or the
    /// bench's joystick while others play: it then leaves egui's pointer to
    /// them.
    pub(crate) fn rests_on(&self, at: Point) -> bool {
        landing(&self.zones, at, self.reach(FINGER)).is_some_and(|zone| {
            crate::perform::holds(zone.owner) || zone.owner == super::glide::id().value()
        })
    }

    /// Whether `touch` lands the second of two quick taps on bare space. A
    /// tap that slides is none, nor is one while another finger is down.
    fn tapped_twice(&mut self, touch: Touch, now_ms: f64) -> bool {
        match touch.phase {
            Phase::Down => {
                let last = self.tapped.take();
                let beside = self.reach(FINGER);
                if self.surface.contacts() > 0 || landing(&self.zones, touch.at, beside).is_some() {
                    return false;
                }
                let twice = last.is_some_and(|(then, at, _)| {
                    now_ms - then < DOUBLE_TAP_MS && at.distance(touch.at) < NEAR
                });
                self.tapped = (!twice).then_some((now_ms, touch.at, touch.contact));
                twice
            }
            Phase::Move => {
                self.tapped = self.tapped.filter(|&(_, at, contact)| {
                    contact != touch.contact || at.distance(touch.at) < SLOP
                });
                false
            }
            Phase::Up | Phase::Cancel => false,
        }
    }

    /// Maps what the frame drew at `scale` pixels a point for the next
    /// fingers, layer on layer as it shows. Everything a finger can press
    /// keeps it off the bench. On a layer over the device, what its controls
    /// lie on also keeps the finger off what is under it.
    pub(super) fn map(&mut self, asks: &mut Asks, scale: f32) {
        if self.scale != scale {
            self.scale = scale;
            // egui calls a press a click for as long as the kernel does.
            self.ctx
                .options_mut(|o| o.input_options.max_click_dist = SLOP / scale);
        }
        let zone = |owner: u64, rect: Rect, policy: Policy| Zone {
            owner,
            rect: confu_surface::Rect {
                min: Point::new(rect.min.x * scale, rect.min.y * scale),
                max: Point::new(rect.max.x * scale, rect.max.y * scale),
            },
            policy,
        };
        let device = LayerId::background();
        let mut layers: Vec<LayerId> =
            (self.ctx).viewport(|v| v.prev_pass.widgets.layer_ids().collect());
        if !layers.contains(&device) {
            layers.push(device);
        }
        self.ctx.memory(|m| {
            layers.retain(|&l| l == device || m.allows_interaction(l));
            // Back to front, as egui stacks them.
            let stack: Vec<LayerId> = m.layer_ids().collect();
            let place = |l: &LayerId| (l.order, stack.iter().position(|s| s == l));
            confu_widgets::sort_few_by(&mut layers, |a, b| place(a) > place(b));
        });
        let pressed = self.ctx.memory(|m| m.allows_interaction(device));
        self.zones.clear();
        self.near.clear();
        let near = near_keys(&self.ctx);
        for layer in layers {
            let grounds = || asks.over.iter().filter(|o| o.0 == layer);
            self.zones.extend(
                grounds()
                    .filter(|g| g.2.is_none())
                    .map(|g| zone(0, g.1, Policy::Ground)),
            );
            // What the views drag themselves: what scrolls, over the panel
            // it is in, then the rest as drawn.
            let mut slides: Vec<(u64, Rect)> = grounds()
                .filter_map(|g| Some((g.2?.value(), g.1)))
                .collect();
            self.zones
                .extend((slides.iter()).map(|&(owner, rect)| zone(owner, rect, Policy::Slides)));
            // A widget that holds a ground is that ground.
            let ground = |rect: Rect| grounds().any(|g| rect.expand(1.0).contains_rect(g.1));
            if layer != device || pressed {
                self.ctx.viewport(|v| {
                    let widgets = v.prev_pass.widgets.get_layer(layer);
                    for w in widgets.filter(|w| w.enabled && w.sense.interactive()) {
                        let (id, rect) = (w.id.value(), w.interact_rect);
                        if !rect.is_positive() || !rect.is_finite() || ground(rect) {
                            continue;
                        }
                        let drags = w.sense.senses_drag();
                        if drags && !asks.controls.iter().any(|c| c.owner == id) {
                            slides.push((id, rect));
                        }
                        // A finger on a key slides what the key lies on.
                        let on = slides.iter().rfind(|s| s.1.contains(rect.center()));
                        let zone = match on {
                            Some(&(owner, _)) => zone(owner, rect, Policy::Newest),
                            None => zone(0, rect, Policy::First),
                        };
                        if near.contains(&w.id) {
                            self.near.push(zone.rect);
                        }
                        self.zones.push(zone);
                    }
                });
            }
            self.zones.extend(
                (asks.controls.iter())
                    .filter(|c| c.layer == layer)
                    .map(|c| zone(c.owner, c.rect, c.policy)),
            );
            if layer == device {
                // Every finger is its own on the pads, on a board-drawn
                // face's controls and on the track keys.
                let pads = asks.pads.iter().map(|&(owner, rect, _)| (owner, rect));
                let keys = asks.strip.iter().map(|&(owner, rect, ..)| (owner, rect));
                self.zones.extend(
                    pads.chain(asks.zones.iter().copied())
                        .chain(keys)
                        .map(|(owner, rect)| zone(owner, rect, Policy::EachFinger)),
                );
            }
        }
        if let Some(rect) = asks.glide {
            (self.zones).push(zone(super::glide::id().value(), rect, Policy::First));
        }
        // What is out of the window takes no finger.
        self.zones
            .retain(|z| z.rect.min.x < z.rect.max.x && z.rect.min.y < z.rect.max.y);
        self.dials = core::mem::take(&mut asks.dials);
        self.controls.clear();
        self.controls
            .extend(asks.controls.drain(..).map(|c| c.scaled(scale)));
        self.views.seq.zones = core::mem::take(&mut asks.pads);
        self.strip_zones = core::mem::take(&mut asks.strip);
        self.views.seq.keys = asks.keys;
    }
}
