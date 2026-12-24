//! The device's fonts and the look of egui's own widgets.

use confu_widgets::style;
use confu_widgets::tokens::Tokens;
use egui::{Context, FontData, FontDefinitions, FontFamily, TextStyle};
use std::sync::Arc;

/// The wordmark's faces, CONFU's and studio's: the brand face, cut down to
/// their letters.
pub const WORDMARK: [&str; 2] = ["wordmark-bold", "wordmark"];

/// The dot face the screens' figures light in.
pub const DISPLAY: &str = "display";

/// The device's faces: labels in Saira at weight 600 and width 125,
/// values in Martian Mono 500, the screens' figures in Doto 700 with its
/// rounded dots. Each is its latin subset with the extended latin behind
/// it, but Doto: its printable ASCII, Martian Mono behind. The Saira and
/// Doto files are static instances of the variable subsets beside them
/// (assets/fonts/licenses). Last come the signs those subsets lack, ∞ and
/// →, from Saira at width 100.
pub(crate) fn fonts() -> FontDefinitions {
    let faces: [(&str, FontFamily, &'static [u8]); 7] = [
        (
            "Saira Label",
            FontFamily::Proportional,
            include_bytes!("../../../assets/fonts/Saira-Label-latin.ttf"),
        ),
        (
            "Saira Label Ext",
            FontFamily::Proportional,
            include_bytes!("../../../assets/fonts/Saira-Label-latin-ext.ttf"),
        ),
        (
            "Martian Mono",
            FontFamily::Monospace,
            include_bytes!("../../../assets/fonts/MartianMono-500-latin.ttf"),
        ),
        (
            "Martian Mono Ext",
            FontFamily::Monospace,
            include_bytes!("../../../assets/fonts/MartianMono-500-latin-ext.ttf"),
        ),
        (
            "Doto",
            FontFamily::Name(DISPLAY.into()),
            include_bytes!("../../../assets/fonts/Doto-700-ascii.ttf"),
        ),
        // The wordmark's own letters only.
        (
            "Confu Wordmark Bold Italic",
            FontFamily::Name(WORDMARK[0].into()),
            include_bytes!("../../../assets/fonts/Confu-Wordmark-BoldItalic.otf"),
        ),
        (
            "Confu Wordmark Italic",
            FontFamily::Name(WORDMARK[1].into()),
            include_bytes!("../../../assets/fonts/Confu-Wordmark-Italic.otf"),
        ),
    ];
    let mut fonts = FontDefinitions::empty();
    for (name, family, bytes) in faces {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        fonts
            .families
            .entry(family)
            .or_default()
            .push(name.to_owned());
    }
    let signs = include_bytes!("../../../assets/fonts/Saira-Signs.ttf");
    let signs = Arc::new(FontData::from_static(signs));
    fonts.font_data.insert("Saira Signs".to_owned(), signs);
    for (family, behind) in [
        (FontFamily::Name(DISPLAY.into()), "Martian Mono"),
        (FontFamily::Name(DISPLAY.into()), "Saira Signs"),
        (FontFamily::Monospace, "Saira Signs"),
        (FontFamily::Proportional, "Saira Signs"),
    ] {
        let faces = fonts.families.entry(family).or_default();
        faces.push(behind.to_owned());
    }
    fonts
}

/// Styles egui's own widgets from `tokens`; `still`, nothing of theirs
/// moves.
pub(crate) fn dress(ctx: &Context, tokens: &Tokens, still: bool) {
    let moving = egui::Style::default();
    ctx.all_styles_mut(|s| {
        style::apply(s, tokens);
        // Figures that change under a finger keep their width.
        s.drag_value_text_style = TextStyle::Monospace;
        (s.animation_time, s.scroll_animation) = if still {
            (0.0, egui::style::ScrollAnimation::none())
        } else {
            (moving.animation_time, moving.scroll_animation)
        };
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_widgets::strings::Text;

    /// A value, a name and a banner write signs that no keyboard has: each
    /// has a shape in the faces that write it.
    #[test]
    fn every_sign_the_device_writes_has_a_shape() {
        let ctx = Context::default();
        ctx.set_fonts(fonts());
        let words = Text::ALL.iter().flat_map(|t| t.name().chars());
        let signs: std::collections::BTreeSet<char> = words.chain("−∞→×°·–‹›".chars()).collect();
        let mut missing = Vec::new();
        let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
            for family in [FontFamily::Monospace, FontFamily::Proportional] {
                let font = egui::FontId::new(12.0, family);
                for &sign in &signs {
                    if !ui.fonts_mut(|f| f.has_glyph(&font, sign)) {
                        missing.push((font.family.clone(), sign));
                    }
                }
            }
        });
        drawn.textures_delta.clear();
        assert_eq!(missing, []);
    }
}
