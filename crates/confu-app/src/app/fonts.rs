//! The device's fonts and the look of egui's own widgets.

use super::*;

/// The device's faces: labels in Saira at weight 600 and width 125,
/// values in Martian Mono 500, the screens' figures in Doto 700 with its
/// rounded dots. Each is its latin subset with the extended latin behind
/// it, but Doto: its printable ASCII, Martian Mono behind. The Saira and
/// Doto files are static instances of the variable subsets beside them
/// (assets/fonts/licenses).
pub(super) fn fonts() -> FontDefinitions {
    let faces: [(&str, FontFamily, &'static [u8]); 7] = [
        (
            "Saira Label",
            FontFamily::Proportional,
            include_bytes!("../../../../assets/fonts/Saira-Label-latin.ttf"),
        ),
        (
            "Saira Label Ext",
            FontFamily::Proportional,
            include_bytes!("../../../../assets/fonts/Saira-Label-latin-ext.ttf"),
        ),
        (
            "Martian Mono",
            FontFamily::Monospace,
            include_bytes!("../../../../assets/fonts/MartianMono-500-latin.ttf"),
        ),
        (
            "Martian Mono Ext",
            FontFamily::Monospace,
            include_bytes!("../../../../assets/fonts/MartianMono-500-latin-ext.ttf"),
        ),
        (
            "Doto",
            FontFamily::Name(view::DISPLAY.into()),
            include_bytes!("../../../../assets/fonts/Doto-700-ascii.ttf"),
        ),
        // The wordmark's own letters only.
        (
            "Confu Wordmark Bold Italic",
            FontFamily::Name(view::WORDMARK[0].into()),
            include_bytes!("../../../../assets/fonts/Confu-Wordmark-BoldItalic.otf"),
        ),
        (
            "Confu Wordmark Italic",
            FontFamily::Name(view::WORDMARK[1].into()),
            include_bytes!("../../../../assets/fonts/Confu-Wordmark-Italic.otf"),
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
    (fonts
        .families
        .entry(FontFamily::Name(view::DISPLAY.into()))
        .or_default())
    .push("Martian Mono".to_owned());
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
