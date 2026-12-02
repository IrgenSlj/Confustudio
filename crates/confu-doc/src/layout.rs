//! Legacy v1–v4 engine slots. Migration keeps the numbers as block IDs in
//! the default song. V5 patches assign engine slots during compilation.

/// Legacy slots and default-song block IDs.
pub struct Slot;

impl Slot {
    /// The five drum tracks' sequencers.
    pub const DRUM_SEQS: [u32; 5] = [0, 1, 2, 3, 4];
    /// The bass track's sequencer.
    pub const BASS_SEQ: u32 = 5;
    /// The lead track's sequencer.
    pub const LEAD_SEQ: u32 = 6;
    /// `confu.drums`.
    pub const DRUMS: u32 = 7;
    /// `confu.synth` for bass.
    pub const BASS: u32 = 8;
    /// `confu.synth` for lead.
    pub const LEAD: u32 = 9;
    /// `confu.mixer`.
    pub const MIXER: u32 = 10;
    /// `confu.delay`.
    pub const DELAY: u32 = 11;
    /// `confu.reverb`.
    pub const REVERB: u32 = 12;
    /// `confu.master`.
    pub const MASTER: u32 = 13;
    /// `confu.punch`: performance effects on the whole mix, after the master
    /// bus (so delay and reverb returns stop, sweep and crush with everything)
    /// and before the limiter.
    pub const PUNCH: u32 = 14;
    /// `confu.limiter`, the last stage (v8 split it out of the master; it
    /// never had a legacy engine slot).
    pub const LIMITER: u32 = 15;

    /// The fixed modules after the sequencers, in patch order.
    pub const FIXED: [(u32, &'static str); 8] = [
        (Self::DRUMS, "confu.drums"),
        (Self::BASS, "confu.synth"),
        (Self::LEAD, "confu.synth"),
        (Self::MIXER, "confu.mixer"),
        (Self::DELAY, "confu.delay"),
        (Self::REVERB, "confu.reverb"),
        (Self::MASTER, "confu.master"),
        (Self::PUNCH, "confu.punch"),
    ];

    /// Module type in `slot`, if the layout has one there. Sequencer slots
    /// are `confu.seq` whether or not a track uses them.
    pub fn module_type(slot: u32) -> Option<&'static str> {
        if slot <= Self::LEAD_SEQ {
            return Some("confu.seq");
        }
        Self::FIXED
            .iter()
            .find(|(s, _)| *s == slot)
            .map(|(_, t)| *t)
    }
}
