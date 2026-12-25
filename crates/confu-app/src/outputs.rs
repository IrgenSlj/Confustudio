//! Where the audio goes: what the page tells of the device's sound, for the
//! settings' audio page. The output the player chose is kept in the
//! settings by the browser's own name for it, and the page moves the audio.

/// What the page tells of the audio's way out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outputs {
    /// Frames a second; 0 before the audio runs.
    pub rate: f32,
    /// From the engine to the ear, in milliseconds.
    pub delay: f32,
    /// Whether the browser lets a page choose the output.
    pub chooses: bool,
    /// The outputs it names, besides the system's: each one's id and name.
    /// None before the person lets the page see them.
    pub list: Vec<(String, String)>,
}

impl Outputs {
    /// The name of the output with this `id`, while it is there.
    pub fn name(&self, id: &str) -> Option<&str> {
        let output = self.list.iter().find(|(own, _)| own == id)?;
        Some(&output.1)
    }

    /// The id of the one after `id`, round by the system's, which is empty.
    pub fn after(&self, id: &str) -> String {
        let at = self.list.iter().position(|(own, _)| own == id);
        let next = self.list.get(at.map_or(0, |at| at + 1));
        next.map(|(id, _)| id.clone()).unwrap_or_default()
    }
}
