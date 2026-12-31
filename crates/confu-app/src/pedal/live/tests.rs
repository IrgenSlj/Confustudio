use super::*;
use crate::mode::tests::Harness;
use crate::mode::{Cx, Mode};
use confu_engine::status::{Playhead, Status};
use confu_song::{Block, Chain, Project, slot_of};

/// A pedal alone on the first track, while the song plays or not and on a
/// device that is held still or not; how many drawings each frame made.
struct Alone {
    block: Block,
    status: Status,
    plays: bool,
    calm: bool,
    live: Live,
    drawn: usize,
}

impl Alone {
    fn new(module: &'static str) -> Self {
        Self {
            block: Block {
                id: 0,
                module,
                bypass: false,
                trails: false,
                key: None,
            },
            status: Status::default(),
            plays: true,
            calm: false,
            live: Live::default(),
            drawn: 0,
        }
    }

    /// Two frames, a hit of the track between them: the drawings of the
    /// second.
    fn hit(&mut self) -> usize {
        let mut h = Harness::new();
        self.block.id = put(&mut h, &self.block);
        for hits in 1..=2 {
            self.report(h.session.project(), hits);
            h.frame_in(self, Rect::EVERYTHING, Vec::new());
        }
        self.drawn
    }

    fn report(&mut self, project: &Project, hits: u16) {
        let slot = slot_of(project, project.tracks()[0].seq).expect("a slot");
        self.status = Status {
            flags: PLAYING,
            ..Status::default()
        };
        self.status.led.tempo = 120.0;
        self.status.playheads.push(Playhead {
            slot: u16::try_from(slot).expect("a small slot"),
            hits,
            ..Playhead::default()
        });
    }
}

impl Mode for Alone {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, _rect: Rect, asks: &mut Asks) {
        ui.style_mut().animation_time = if self.calm { 0.0 } else { 0.1 };
        let cx = Cx {
            engine: self.plays.then_some(&self.status),
            ..*cx
        };
        let painter = ui.painter().clone();
        let count = || {
            let layer = painter.layer_id();
            ui.ctx()
                .graphics(|all| all.get(layer).map_or(0, |list| list.next_idx().0))
        };
        let spot = Spot {
            at: Pos2::ZERO,
            u: 1.0,
            form: Form::Tall,
            height: crate::pedal::TALL,
        };
        let before = count();
        (self.live).under(ui, &painter, spot, (&cx, &self.block), asks);
        self.drawn = count() - before;
    }
}

/// Puts `block` first on the first track's chain.
fn put(h: &mut Harness, block: &Block) -> BlockId {
    let project = h.session.project();
    let id = project.fresh_ids().next().expect("a free id");
    let edit = confu_song::TopologyEdit::InsertBlock {
        chain: Chain::Voice(project.tracks()[0].target),
        index: 0,
        block: Block { id, ..*block },
    };
    let command = confu_song::Command::Topology(edit);
    (h.session
        .apply(confu_session::Actor::User, None, command, 0.0))
    .expect("it goes in");
    id
}

/// A hit sends waves through the Delay's rings and the Reverb's tunnel;
/// with the pedal off, the song stopped or the device held still, only the
/// still picture is drawn.
#[test]
fn a_hit_moves_the_print_unless_the_pedal_is_still() {
    for module in [delay::DESCRIPTOR.id, reverb::DESCRIPTOR.id] {
        assert_eq!(Alone::new(module).hit(), 2, "{module} moves");
        let mut off = Alone::new(module);
        off.block.bypass = true;
        assert_eq!(off.hit(), 1, "{module} is off");
        let mut stopped = Alone::new(module);
        stopped.plays = false;
        assert_eq!(stopped.hit(), 1, "{module}: the song stands");
        let mut calm = Alone::new(module);
        calm.calm = true;
        assert_eq!(calm.hit(), 1, "{module}: the device is held still");
    }
}

/// The Ensemble's lights sway while the song plays, and rest otherwise.
#[test]
fn the_lights_sway_only_while_the_song_plays() {
    let sways = |set: &dyn Fn(&mut Alone)| {
        let mut one = Alone::new(ensemble::DESCRIPTOR.id);
        set(&mut one);
        one.hit();
        one.live.kept[&one.block.id].sway != curtains::REST
    };
    assert!(sways(&|_| {}));
    assert!(!sways(&|one| one.block.bypass = true));
    assert!(!sways(&|one| one.plays = false));
    assert!(!sways(&|one| one.calm = true));
}

/// Only the pedals whose print moves are drawn here.
#[test]
fn other_pedals_draw_nothing_here() {
    assert_eq!(Alone::new("confu.eq").hit(), 0);
}
