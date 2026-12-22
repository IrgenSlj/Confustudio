//! Which chain a block is in: what the effects rack and the mixer's keys
//! work on when it is selected.

use confu_song::{Block, Chain, Command, Project, TopologyEdit};

/// Each block is in one chain, which the chain's own lookup finds again.
#[test]
fn every_block_but_the_mixer_is_in_a_chain() {
    let mut project = Project::factory();
    let strip = project.fresh_ids().next().unwrap();
    let group = TopologyEdit::GroupTracks {
        tracks: vec![project.tracks()[1].seq],
        strip,
        name: "Group".into(),
    };
    Command::Topology(group).apply(&mut project).unwrap();
    let id = project.fresh_ids().next().unwrap();
    let insert = TopologyEdit::InsertBlock {
        chain: Chain::Group(strip),
        index: 0,
        block: Block::new(id, "confu.fuzz"),
    };
    Command::Topology(insert).apply(&mut project).unwrap();
    let topology = project.topology();
    assert_eq!(topology.chain_of(topology.mixer), None);
    assert_eq!(topology.chain_of(9999), None);
    for id in [topology.bus, topology.limiter] {
        assert_eq!(topology.chain_of(id), Some(Chain::Master));
    }
    for id in [strip, id] {
        assert_eq!(topology.chain_of(id), Some(Chain::Group(strip)));
    }
    for voice in &topology.voices {
        let id = voice.instrument.id;
        assert_eq!(topology.chain_of(id), Some(Chain::Voice(id)));
    }
    for on in &topology.returns {
        let pedal = on.effects[0].id;
        assert_eq!(topology.chain_of(pedal), Some(Chain::Return(on.send)));
    }
    for block in topology.blocks().filter(|b| b.id != topology.mixer) {
        let chain = topology.chain_of(block.id).expect("a chain");
        assert!(topology.chain(chain).is_some(), "{chain:?}");
    }
}
