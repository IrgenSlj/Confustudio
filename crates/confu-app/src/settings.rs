//! The device's own settings (E4): how it shows itself on this machine,
//! kept apart from every song. The page keeps them as one versioned JSON
//! text and hands it back at start. A text from a newer version keeps what
//! this one knows; a field that is missing or of the wrong kind, or a text
//! that is not JSON, reads as the default.

use confu_json::Value;

/// The version this build writes. A change to a field's meaning bumps it
/// and adds a step to [`Settings::read`].
pub const VERSION: u32 = 1;

/// The device's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Whether the engine's load shows small on the screen.
    pub cpu: bool,
    /// Whether the metronome clicks every beat while playing.
    pub click: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cpu: true,
            click: false,
        }
    }
}

impl Settings {
    /// The settings `text` keeps.
    pub fn read(text: &str) -> Self {
        let mut settings = Self::default();
        let Ok(value) = confu_json::parse(text) else {
            return settings;
        };
        if let Some(&Value::Bool(cpu)) = value.get("cpu") {
            settings.cpu = cpu;
        }
        if let Some(&Value::Bool(click)) = value.get("click") {
            settings.click = click;
        }
        settings
    }

    /// The text that keeps them.
    pub fn write(&self) -> String {
        format!(
            "{{\"version\":{VERSION},\"cpu\":{},\"click\":{}}}",
            self.cpu, self.click
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_back_what_they_write() {
        let off = Settings {
            cpu: false,
            click: true,
        };
        assert_eq!(Settings::read(&off.write()), off);
        assert_eq!(off.write(), r#"{"version":1,"cpu":false,"click":true}"#);
        assert_eq!(
            Settings::read(&Settings::default().write()),
            Settings::default()
        );
    }

    #[test]
    fn settings_keep_what_they_know_and_default_the_rest() {
        let newer = r#"{"version":9,"cpu":false,"dazzle":true}"#;
        let kept = Settings {
            cpu: false,
            ..Settings::default()
        };
        assert_eq!(Settings::read(newer), kept);
        // A text from before the click keeps it off.
        assert_eq!(Settings::read(r#"{"version":1,"cpu":false}"#), kept);
        for broken in ["", "{", "[]", r#"{"cpu":"no"}"#, r#"{"version":1}"#] {
            assert_eq!(Settings::read(broken), Settings::default(), "{broken}");
        }
    }
}
