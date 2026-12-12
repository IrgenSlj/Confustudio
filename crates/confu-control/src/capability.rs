//! What a host can do (F2). A host declares its capabilities once, by name;
//! a feature asks for the one it needs and never tests the platform. The
//! names, in order, are pinned by `tests/protocol/capabilities.txt`, which
//! the browser host's list matches too.

/// One thing a host may be able to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    /// Choose the output device.
    OutputSelect,
    /// Record from an audio input.
    AudioInput,
    /// MIDI in and out.
    Midi,
    /// Open a library folder and save over the file that was opened; a
    /// host without it imports through a picker and exports a download.
    Files,
    /// Hand a rendered file to the system's share sheet.
    Share,
    /// Keep playing while hidden or locked.
    BackgroundAudio,
    /// Keep the screen on while a set plays.
    WakeLock,
    /// Play and stop from the device's media keys and lock screen.
    MediaKeys,
}

impl Capability {
    /// Every capability, in the fixture's order.
    pub const ALL: [Self; 8] = [
        Self::OutputSelect,
        Self::AudioInput,
        Self::Midi,
        Self::Files,
        Self::Share,
        Self::BackgroundAudio,
        Self::WakeLock,
        Self::MediaKeys,
    ];

    /// Its name, as a host declares it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::OutputSelect => "output-select",
            Self::AudioInput => "audio-input",
            Self::Midi => "midi",
            Self::Files => "files",
            Self::Share => "share",
            Self::BackgroundAudio => "background-audio",
            Self::WakeLock => "wake-lock",
            Self::MediaKeys => "media-keys",
        }
    }

    /// The capability with this name.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// The capabilities a host declared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities(u16);

impl Capabilities {
    /// None: what a feature may assume of an unknown host.
    pub const NONE: Self = Self(0);

    /// Whether the host has `capability`.
    pub const fn has(self, capability: Capability) -> bool {
        self.0 & capability.bit() != 0
    }

    /// This set and `capability`.
    pub const fn with(self, capability: Capability) -> Self {
        Self(self.0 | capability.bit())
    }

    /// The set a host declared by name. A name this build does not know is
    /// left out: a newer host may offer what this one cannot use.
    pub fn declared<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        names
            .into_iter()
            .filter_map(Capability::named)
            .fold(Self::NONE, Self::with)
    }

    /// The capabilities in the set, in the fixture's order.
    pub fn iter(self) -> impl Iterator<Item = Capability> {
        Capability::ALL.into_iter().filter(move |c| self.has(*c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_the_fixture_in_order() {
        let fixture = include_str!("../../../tests/protocol/capabilities.txt");
        let names: alloc::vec::Vec<&str> = Capability::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(fixture.lines().collect::<alloc::vec::Vec<_>>(), names);
    }

    #[test]
    fn every_capability_has_its_own_bit_and_name() {
        for (i, a) in Capability::ALL.into_iter().enumerate() {
            assert_eq!(Capability::named(a.name()), Some(a));
            let one = Capabilities::NONE.with(a);
            for b in Capability::ALL {
                assert_eq!(one.has(b), a == b, "{a:?} and {b:?}");
            }
            assert_eq!(one.iter().collect::<alloc::vec::Vec<_>>(), [a]);
            assert_eq!(a.bit(), 1 << i);
        }
        assert_eq!(Capability::named("teleport"), None);
    }

    #[test]
    fn a_host_declares_by_name_and_unknown_names_are_left_out() {
        let set = Capabilities::declared(["midi", "hologram", "wake-lock", "midi"]);
        assert!(set.has(Capability::Midi) && set.has(Capability::WakeLock));
        assert_eq!(
            set.iter().collect::<alloc::vec::Vec<_>>(),
            [Capability::Midi, Capability::WakeLock]
        );
        assert_eq!(Capabilities::declared([]), Capabilities::NONE);
        assert_eq!(Capabilities::default(), Capabilities::NONE);
        assert!(!Capabilities::NONE.has(Capability::Files));
    }
}
