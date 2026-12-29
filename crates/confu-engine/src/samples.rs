//! The recordings an engine has for its modules: whole, or known by their
//! format alone, their pages coming as the modules want them.

use std::sync::Arc;

use confu_assets::pages::{SLOTS, Want, page_bytes};
use confu_assets::{Header, Key, MAX_PROJECT_BYTES, MAX_PROJECT_SAMPLES, Sample};
use confu_sdk::Module;

use crate::Engine;

pub(crate) enum Asset {
    Whole(Arc<Sample>),
    Paged(Header),
}

impl Asset {
    /// What it takes of the memory for recordings, on one module.
    fn bytes(&self) -> usize {
        match self {
            Self::Whole(sample) => sample.header().pcm_bytes(),
            Self::Paged(header) => SLOTS * page_bytes(*header),
        }
    }

    /// Binds it to `module` if that asks for it and it is whole: pages take
    /// room, which is for [`Engine::wants_page`] to make.
    pub fn bind(&self, key: &Key, module: &mut dyn Module) {
        if let Self::Whole(sample) = self
            && module.sample_keys().contains(key)
        {
            module.bind_sample(key, Arc::clone(sample));
        }
    }
}

impl Engine {
    /// Whether it has this canonical asset, whole or in pages.
    pub fn has_sample(&self, key: &Key) -> bool {
        self.samples.iter().any(|(id, _)| id == key)
    }

    /// Check the sample budget before reserving an upload buffer.
    pub fn can_install_sample(&self, bytes: usize) -> bool {
        let held: usize = self.samples.iter().map(|(_, asset)| asset.bytes()).sum();
        bytes <= MAX_PROJECT_BYTES.saturating_sub(held)
    }

    /// How many sounds the instruments ask for and do not have.
    pub fn missing_samples(&self) -> usize {
        (self.slots.iter().flatten())
            .flat_map(|slot| slot.module.sample_keys())
            .filter(|key| !self.has_sample(key))
            .count()
    }

    /// Publish an immutable asset and bind it to each matching instrument.
    /// Call between engine renders.
    pub fn install_sample(&mut self, key: Key, sample: Sample) -> bool {
        self.add_asset(key, Asset::Whole(Arc::new(sample)))
    }

    /// As [`Engine::install_sample`], for one of `header` whose pages come one
    /// by one, as [`Engine::wants_page`] asks for them.
    pub fn install_pages(&mut self, key: Key, header: Header) -> bool {
        self.add_asset(key, Asset::Paged(header))
    }

    fn add_asset(&mut self, key: Key, asset: Asset) -> bool {
        if self.has_sample(&key) {
            return true;
        }
        if self.samples.len() >= MAX_PROJECT_SAMPLES || !self.can_install_sample(asset.bytes()) {
            return false;
        }
        for slot in self.slots.iter_mut().flatten() {
            asset.bind(&key, slot.module.as_mut());
        }
        self.samples.push((key, asset));
        true
    }

    /// The page the modules need most, of those that `asked` does not say are
    /// on their way. Call between engine renders; may allocate.
    pub fn wants_page(&mut self, asked: impl Fn(&Key, u32) -> bool) -> Option<Want> {
        let paged = |samples: &[(Key, Asset)], key: &Key| {
            let mut paged = samples.iter().filter(|(id, _)| id == key);
            paged.find_map(|(_, asset)| match asset {
                Asset::Paged(header) => Some(*header),
                Asset::Whole(_) => None,
            })
        };
        let mut most: Option<Want> = None;
        for slot in self.slots.iter_mut().flatten() {
            let asks = (slot.module.sample_keys().iter())
                .find_map(|key| Some((*key, paged(&self.samples, key)?)));
            let Some((key, header)) = asks else {
                continue;
            };
            slot.module.bind_pages(&key, header);
            let want = slot.module.wants_page(&asked);
            most = most.into_iter().chain(want).min_by_key(|want| want.rank);
        }
        most
    }

    /// Hands `page` of the asset `key` to the modules that need it; false when
    /// none took it ([`Module::put_page`]). Call between engine renders.
    pub fn put_page(&mut self, key: &Key, page: u32, pcm: &[u8]) -> bool {
        // Each of them: two decks may play the same take.
        let slots = self.slots.iter_mut().flatten();
        slots
            .filter_map(|slot| slot.module.put_page(key, page, pcm).then_some(()))
            .count()
            > 0
    }
}
