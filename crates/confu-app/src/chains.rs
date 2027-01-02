//! What the effects rack and the mixer's keys work on: the return, group
//! or master that is selected, else the focused track's voice; and what a
//! return is called.

use confu_session::Session;
use confu_song::{Block, Chain, MAX_RETURNS, Project, descriptor};
use confu_widgets::strings::Text;

use crate::control::Param;
use crate::seq::Focus;

/// The chain in hand. A voice's is the focused track's, whichever of its
/// blocks is selected.
pub fn current(session: &Session) -> Option<Chain> {
    let topology = session.project().topology();
    let chain = (session.selection().block()).and_then(|id| topology.chain_of(id));
    match chain {
        Some(Chain::Voice(_)) | None => {
            let voice = topology.voice(Focus::of(session)?.track.target)?;
            Some(Chain::Voice(voice.instrument.id))
        }
        chain => chain,
    }
}

/// The focused track's name.
pub fn track(session: &Session) -> Option<String> {
    Focus::of(session).map(|focus| focus.track.name.clone())
}

/// What `chain` is called over its pedals.
pub fn title(session: &Session, chain: Chain) -> Option<String> {
    match chain {
        Chain::Voice(_) => track(session),
        Chain::Group(strip) => {
            (session.project().topology().group(strip)).map(|group| group.name.clone())
        }
        Chain::Return(send) => Some(Text::SlReturn.with(letter(send))),
        Chain::Master => Some(Text::Master.name().to_owned()),
    }
}

/// A send's letter: A to H.
pub fn letter(send: usize) -> char {
    char::from(b'A' + send as u8)
}

/// The first send without a return, unless all have one.
pub fn free(project: &Project) -> Option<usize> {
    (0..MAX_RETURNS).find(|&send| project.topology().return_on(send).is_none())
}

/// What a return is called: its pedal in a word, or its letter while it
/// has none.
pub fn name(send: usize, pedal: Option<&Block>) -> String {
    let Some(pedal) = pedal else {
        return Text::SlReturn.with(letter(send));
    };
    let short = match pedal.module {
        "confu.ensemble" => Text::ShortEnsemble,
        "confu.autopan" => Text::ShortAutopan,
        "confu.multiband" => Text::ShortMultiband,
        "confu.saturator" => Text::ShortSaturator,
        "confu.overdrive" => Text::ShortOverdrive,
        "confu.distortion" => Text::ShortDistortion,
        "confu.compressor" => Text::ShortCompressor,
        "confu.ducker" => Text::ShortDucker,
        "confu.delay" => Text::ShortDelay,
        "confu.reverb" => Text::ShortReverb,
        "confu.echo" => Text::ShortEcho,
        "confu.fuzz" => Text::ShortFuzz,
        "confu.eq" => Text::ShortEq,
        "confu.punch" => Text::ShortPunch,
        module => return descriptor(module).map_or(module, |d| d.name).to_owned(),
    };
    short.name().to_owned()
}

/// The two knobs a pedal has on its return's strip: its first controls
/// past the blend, which a return runs fully wet.
pub fn knobs(project: &Project, pedal: &Block) -> Vec<Param> {
    let controls = descriptor(pedal.module).map_or(&[][..], |d| d.block.controls);
    (controls.iter())
        .filter(|id| !matches!(**id, "mix" | "dry"))
        .filter_map(|id| Param::of(project, pedal.id, id))
        .take(2)
        .collect()
}

/// A knob's name, short enough to stand under it.
pub fn caption(param: &Param) -> String {
    let short = match param.descriptor.id {
        "feedback" => Text::ShortFeedback,
        "intensity" => Text::ShortIntensity,
        "damping" => Text::ShortDamping,
        "suppress" => Text::ShortSuppress,
        id => {
            let cut: String = id.chars().take(5).collect();
            let mut cut = cut.replace('_', " ");
            cut[..1].make_ascii_uppercase();
            return cut;
        }
    };
    short.name().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pedal;

    /// Every pedal a return can hold has a short name and two knobs, whose
    /// names stand under them.
    #[test]
    fn every_pedal_names_its_return_and_gives_it_two_knobs() {
        let mut project = Project::factory();
        let id = project.topology().returns[0].effects[0].id;
        let mut seen = Vec::new();
        for face in pedal::FACES.iter().filter(|f| f.footswitch.is_some()) {
            let block = Block::new(id, face.module);
            let swap = confu_song::Command::Batch(vec![
                confu_song::Command::Topology(confu_song::TopologyEdit::RemoveBlock(id)),
                confu_song::Command::Topology(confu_song::TopologyEdit::InsertBlock {
                    chain: Chain::Return(0),
                    index: 0,
                    block,
                }),
            ]);
            swap.apply(&mut project).expect("a swap");
            let name = name(0, Some(&block));
            assert!(name.len() <= 7 && !seen.contains(&name), "{name}");
            seen.push(name);
            let captions: Vec<String> = knobs(&project, &block).iter().map(caption).collect();
            assert_eq!(captions.len(), 2, "{}", face.module);
            assert!(captions.iter().all(|c| c.len() <= 5), "{captions:?}");
            assert_ne!(captions[0], captions[1]);
        }
        assert_eq!(seen.len(), 14);
        assert_eq!(super::name(2, None), "Return C");
        assert_eq!(free(&project), Some(2));
    }
}
