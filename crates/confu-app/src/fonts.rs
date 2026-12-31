//! The device's fonts and the look of egui's own widgets.

use confu_widgets::style;
use confu_widgets::tokens::Tokens;
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Galley, TextStyle};
use std::sync::Arc;

/// The wordmark's faces, CONFU's and studio's: the brand face, cut down to
/// their letters.
pub const WORDMARK: [&str; 2] = ["wordmark-bold", "wordmark"];

/// The brand face's capitals, on the name plates of the faces.
pub const PLATE: &str = "plate";

/// The dot face the screens' figures light in.
pub const DISPLAY: &str = "display";

/// A face the page fetches once the device runs. Its bytes stay out of the
/// interface, which knows their length and their sum: a face that does not
/// parse would end egui, so only the very file is taken.
struct Later {
    /// The file's name in `assets/fonts`, less its ending.
    name: &'static str,
    family: FontFamily,
    size: usize,
    sum: u64,
    /// A native build brings the file.
    #[cfg(not(target_arch = "wasm32"))]
    file: &'static [u8],
}

impl Later {
    const fn new(name: &'static str, family: FontFamily, file: &'static [u8]) -> Self {
        Self {
            name,
            family,
            size: file.len(),
            sum: sum(file),
            #[cfg(not(target_arch = "wasm32"))]
            file,
        }
    }

    fn is(&self, name: &str, file: &[u8]) -> bool {
        self.name == name && self.size == file.len() && self.sum == sum(file)
    }
}

/// The letters past western Europe's, which few names have.
static LATER: [Later; 2] = [
    Later::new(
        "Saira-Label-latin-ext",
        FontFamily::Proportional,
        include_bytes!("../../../assets/fonts/Saira-Label-latin-ext.ttf"),
    ),
    Later::new(
        "MartianMono-500-latin-ext",
        FontFamily::Monospace,
        include_bytes!("../../../assets/fonts/MartianMono-500-latin-ext.ttf"),
    ),
];

/// Tells whether words laid out earlier and kept still stand in the
/// letters' texture. egui starts that texture again when it is full or a
/// font comes, and forgets every word it laid out: a word kept beside them
/// then comes back as another. One left unused for a frame does too, and
/// costs its owner only a new layout.
#[derive(Clone)]
pub(crate) struct Laid(Arc<Galley>);

impl Laid {
    pub fn now(ctx: &Context) -> Self {
        let font = FontId::proportional(12.0);
        Self(ctx.fonts_mut(|f| f.layout_no_wrap("A".into(), font, Color32::PLACEHOLDER)))
    }

    pub fn stands(&self, ctx: &Context) -> bool {
        Arc::ptr_eq(&self.0, &Self::now(ctx).0)
    }
}

/// FNV-1a over `file`.
const fn sum(file: &[u8]) -> u64 {
    let (mut sum, mut at) = (0xcbf2_9ce4_8422_2325_u64, 0);
    while at < file.len() {
        sum = (sum ^ file[at] as u64).wrapping_mul(0x0100_0000_01b3);
        at += 1;
    }
    sum
}

/// Takes the face `name` in `file`, behind its family's others, from the
/// next frame. False when it is none of [`LATER`], or not the file this
/// build knows.
pub(crate) fn give(ctx: &Context, name: &str, file: &[u8]) -> bool {
    let Some(face) = LATER.iter().find(|face| face.is(name, file)) else {
        return false;
    };
    ctx.add_font(FontInsert::new(
        face.name,
        drawn(FontData::from_owned(file.to_vec()), &face.family),
        vec![InsertFontFamily {
            family: face.family.clone(),
            priority: FontPriority::Lowest,
        }],
    ));
    true
}

/// The faces a device starts with: in the browser those the interface
/// brings, elsewhere every one.
#[cfg(target_arch = "wasm32")]
pub(crate) fn fonts() -> FontDefinitions {
    first()
}

/// The faces a device starts with: in the browser those the interface
/// brings, elsewhere every one.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fonts() -> FontDefinitions {
    let mut fonts = first();
    for face in &LATER {
        let data = Arc::new(drawn(FontData::from_static(face.file), &face.family));
        fonts.font_data.insert(face.name.to_owned(), data);
        let family = fonts.families.entry(face.family.clone()).or_default();
        family.push(face.name.to_owned());
    }
    fonts
}

/// `face` as `family` draws it: only the labels are fitted to the pixels.
/// The other faces hold nothing to fit them by, and keep their drawn shape.
fn drawn(mut face: FontData, family: &FontFamily) -> FontData {
    if *family != FontFamily::Proportional {
        face.tweak.hinting = Some(false);
    }
    face
}

/// The faces the interface brings: labels in Saira at weight 600 and width
/// 125, values in Martian Mono 500, the screens' figures in Doto 700 with
/// its rounded dots. Each is its latin subset, but Doto: its printable
/// ASCII, Martian Mono behind. The Saira and Doto files are static
/// instances of the variable subsets beside them (assets/fonts/licenses).
/// Last come the signs those subsets lack, ∞ and →, from Saira at width 100.
pub(crate) fn first() -> FontDefinitions {
    let faces: [(&str, FontFamily, &'static [u8]); 6] = [
        (
            "Saira Label",
            FontFamily::Proportional,
            include_bytes!("../../../assets/fonts/Saira-Label-latin.ttf"),
        ),
        (
            "Martian Mono",
            FontFamily::Monospace,
            include_bytes!("../../../assets/fonts/MartianMono-500-latin.ttf"),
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
            include_bytes!("../../../assets/fonts/Confu-Wordmark-BoldItalic.ttf"),
        ),
        (
            "Confu Wordmark Italic",
            FontFamily::Name(WORDMARK[1].into()),
            include_bytes!("../../../assets/fonts/Confu-Wordmark-Italic.ttf"),
        ),
        (
            "Confu Plate Bold",
            FontFamily::Name(PLATE.into()),
            include_bytes!("../../../assets/fonts/Confu-Plate-Bold.ttf"),
        ),
    ];
    let mut fonts = FontDefinitions::empty();
    for (name, family, bytes) in faces {
        let face = drawn(FontData::from_static(bytes), &family);
        fonts.font_data.insert(name.to_owned(), Arc::new(face));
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
        (FontFamily::Name(PLATE.into()), "Saira Label"),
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

    /// The page hands the extended latin over once the device runs. Until
    /// then its letters have no shape, and no other file is taken for it.
    #[test]
    fn letters_past_western_europe_come_once_the_device_runs() {
        const FAMILIES: [FontFamily; 2] = [FontFamily::Proportional, FontFamily::Monospace];
        let ctx = Context::default();
        ctx.set_fonts(first());
        let shapes = |sign| {
            let mut has = [false; 2];
            let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
                has = FAMILIES.map(|family| {
                    let font = egui::FontId::new(12.0, family);
                    ui.fonts_mut(|f| f.has_glyph(&font, sign))
                });
            });
            drawn.textures_delta.clear();
            has
        };
        assert_eq!((shapes('é'), shapes('ő')), ([true; 2], [false; 2]));

        for face in &LATER {
            let mut file = face.file.to_vec();
            assert!(!give(&ctx, "Saira", &file), "no such face");
            assert!(!give(&ctx, face.name, &file[1..]), "cut short");
            file[40] ^= 1;
            assert!(!give(&ctx, face.name, &file), "not the file");
            file[40] ^= 1;
            assert!(give(&ctx, face.name, &file));
        }
        assert_eq!((shapes('é'), shapes('ő')), ([true; 2], [true; 2]));
    }
}
