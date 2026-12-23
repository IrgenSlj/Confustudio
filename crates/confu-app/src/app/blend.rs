//! The resident first blend, alongside the current song and its transport.

use confu_song::blend::{blend_over, compile_blend};
use confu_song::{SampleRef, compile, compile_live};

use super::App;

impl App {
    pub(crate) fn select_take(&mut self, take: SampleRef) -> Result<(), String> {
        compile_blend(self.session.project(), self.session.cue(), &take)?;
        self.prepared = Some(take);
        self.synced = None;
        self.bind_blend();
        self.views.faces.prepare_take();
        self.ctx.request_repaint();
        Ok(())
    }

    pub(super) fn bind_blend(&mut self) {
        let slots = self.prepared.as_ref().and_then(|_| self.set.blend_slots());
        self.views.faces.bind_blend(slots);
    }

    /// Compiles on song or topology edits. Live face gestures only update
    /// the addressed params and keep their values in the recovery patch.
    pub(super) fn sync(&mut self) {
        let track = self.session.selection().track();
        self.link.select(track, &mut self.out);
        let metronome = &self.settings.metronome;
        self.link
            .click(metronome.on, metronome.click, &mut self.out);
        self.link.prefader(self.settings.prefader, &mut self.out);
        let inputs = self.rig.inputs(&self.settings.midi);
        self.link.inputs(inputs, &mut self.out);
        let live = self.settings.live;
        let now = (self.session.rev(), self.session.cue(), live);
        let controls = self.views.faces.blend_controls();
        if self.synced != Some(now) {
            self.silence(None);
            let compile = if live { compile_live } else { compile };
            let patch = compile(self.session.project(), now.1);
            let blend =
                controls
                    .as_ref()
                    .zip(self.prepared.as_ref())
                    .and_then(|(controls, take)| {
                        let mut blend = blend_over(patch.clone(), take).ok()?;
                        blend.patch.cue = Some((blend.mixer, "phones_l", "phones_r"));
                        for (slot, id, value) in controls.params(blend.slots()) {
                            blend.patch.modules[slot as usize]
                                .params
                                .insert(id.to_owned(), value);
                        }
                        Some(blend)
                    });
            if let Some(blend) = blend {
                self.link.sync_blend(blend, &mut self.out);
            } else {
                self.link.sync(patch, &mut self.out);
            }
            self.synced = Some(now);
        }
        if let (Some(controls), Some(slots)) = (controls, self.link.blend_slots()) {
            for (slot, id, value) in controls.params(slots) {
                self.link.live_param(slot, id, value, &mut self.out);
            }
            if controls.seek {
                self.link.seek_deck(&mut self.out);
            }
        }
        self.perform();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_song::Project;

    #[test]
    fn studio_blend_attaches_resident_take_without_restarting_gb1() {
        let mut app = App::new(Project::factory());
        app.out.take();
        app.select_take(SampleRef {
            hash: "b0".repeat(32),
            name: "Take".to_owned(),
            bytes: 48,
        })
        .unwrap();
        app.sync();
        let patch = app.link.patch().unwrap();
        let mixer = patch
            .modules
            .iter()
            .find(|module| module.kind == "confu.clubmixer")
            .unwrap();
        assert_eq!(patch.cue, Some((mixer.slot, "phones_l", "phones_r")));
        assert_eq!(mixer.params["ch2_cue"], 1.0);
        assert_eq!(mixer.params["ch2_fader"], 0.0);
        let messages = app.out.take();
        assert!(messages.iter().any(
            |message| matches!(message, crate::Message::Load(json) if json.contains("\"carry\""))
        ));
        app.sync();
        assert!(app.out.is_empty());
    }
}
