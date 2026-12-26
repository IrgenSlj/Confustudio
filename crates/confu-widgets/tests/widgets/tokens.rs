//! The design tokens read from the sheets the design tool exports.

use confu_widgets::style::{self, colour};
use confu_widgets::tokens::{
    BUILT_IN, Ease, Error, Note, Place, Problem, Rgba, STAGE, STUDIO, Tokens,
};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: (hex >> 16) as u8,
        g: (hex >> 8) as u8,
        b: hex as u8,
        a: 255,
    }
}

/// The built-in sheets with `skin` on top.
fn skinned(skin: &str, theme: &str) -> Result<(Tokens, Vec<Note>), Error> {
    Tokens::read(&[BUILT_IN[0], BUILT_IN[1], skin], theme)
}

/// D5: both themes read every token in the sheets, and every token there
/// is read; their text meets its contrast.
#[test]
fn pattern_d5_both_themes_read_every_token() {
    for theme in [STUDIO, STAGE] {
        let (tokens, notes) = Tokens::read(&BUILT_IN, theme).expect(theme);
        assert_eq!(notes, [], "{theme}");
        assert_eq!(tokens.theme, theme);
    }
    let studio = Tokens::built_in(STUDIO).expect("studio");
    let stage = Tokens::built_in(STAGE).expect("stage");
    assert_eq!(studio.colours.surface, rgb(0xc0bdb9), "pal-room");
    assert_eq!(stage.colours.surface, rgb(0x0b152d), "a darker navy");
    assert_eq!(stage.colours.body, rgb(0x15203c), "navy");
    for (a, b) in [
        (studio.colours.key_bar, stage.colours.key_bar),
        (studio.colours.dark_key, stage.colours.dark_key),
    ] {
        assert_eq!(a, b, "the near-black keys are the same in both");
    }
    assert_eq!(studio.colours.led_ghost.a, 0x1a);
    assert_eq!(studio.sizes, stage.sizes, "sizes are the same in both");

    let raise = &studio.shadows.raise;
    assert_eq!(raise.len(), 5);
    assert!(raise[0].inset && !raise[4].inset);
    assert_eq!(
        (raise[4].offset, raise[4].blur, raise[4].spread),
        ([0.0, 14.0], 20.0, -9.0)
    );
    assert_eq!(studio.sizes.touch_min, 48.0);
    assert_eq!(studio.motion.press, 0.05);
    assert_eq!(studio.pedal.pad, [10.0, 14.0, 14.0, 14.0]);
    assert_eq!(studio.pedal.light, studio.colours.led, "read through var()");

    let label = &studio.styles.label_11;
    assert_eq!(label.family, ["Saira", "system-ui", "sans-serif"]);
    assert_eq!(
        (label.size, label.weight, label.tracking),
        (11.0, 600, 0.07)
    );
    assert_eq!(studio.styles.ui_13.family[0], "Atkinson Hyperlegible Next");
    assert_eq!(studio.styles.value_13.family[0], "Martian Mono");
    assert_eq!(studio.styles.display_64.family[0], "Doto");
}

/// Design round 3: every colour the built-in sheets write is one of the
/// 128 palette colours, as is or with an alpha, in both themes.
#[test]
fn pattern_d5_every_colour_is_a_palette_colour() {
    let studio = Tokens::built_in(STUDIO).expect("studio");
    let stage = Tokens::built_in(STAGE).expect("stage");
    assert_eq!(studio.palette, stage.palette, "one palette");
    let rgb_of = |c: Rgba| (c.r, c.g, c.b);
    let palette: Vec<_> = studio.palette.iter().map(|&c| rgb_of(c)).collect();
    for sheet in BUILT_IN {
        for (at, _) in sheet.match_indices('#') {
            let digits: String = (sheet[at + 1..].chars())
                .take_while(char::is_ascii_hexdigit)
                .collect();
            if digits.len() != 6 && digits.len() != 8 {
                continue;
            }
            let v = u32::from_str_radix(&digits[..6], 16).expect("hex");
            let line = sheet[..at].lines().count();
            assert!(palette.contains(&rgb_of(rgb(v))), "line {line}: #{digits}");
        }
    }
}

/// D5: a skin that changes a palette colour retints every role that reads
/// it, may add a theme of its own, and is told about names nothing reads.
#[test]
fn pattern_d5_a_skin_retints_through_the_palette() {
    let skin = ":root {\n  --pal-green: #123456;\n  --halo: #fff;\n}\n";
    let (tokens, notes) = skinned(skin, STUDIO).expect("skin");
    assert_eq!(tokens.colours.on, rgb(0x123456));
    assert_eq!(tokens.colours.track_drums, rgb(0x123456));
    assert_eq!(tokens.colours.green, rgb(0x123456), "the scale too");
    let at = Place { sheet: 3, line: 3 };
    assert_eq!(notes, [Note::Unread("halo".into(), at)]);

    let neon = "[data-theme='neon'] { --surface: var(--ink-950); --ink: #f0f; }";
    let (tokens, _) = skinned(neon, "neon").expect("neon");
    assert_eq!(tokens.colours.surface, rgb(0x0f0c0b));
    assert_eq!(tokens.colours.ink, rgb(0xff00ff));
    assert_eq!(
        tokens.colours.body,
        Tokens::built_in(STUDIO).expect("studio").colours.body
    );
    let missing = skinned(neon, "dusk").expect_err("no such theme");
    assert_eq!(missing.problem, Problem::NoTheme("dusk".into()));
}

/// A theme is `:root` and its own blocks in order, the last declaration
/// winning, whatever mix a skin brings.
#[test]
fn later_declarations_win_for_their_themes() {
    const NAMES: [&str; 4] = ["surface", "ink", "screen", "playhead"];
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let studio = Tokens::built_in(STUDIO).expect("studio");
    let stage = Tokens::built_in(STAGE).expect("stage");
    for _ in 0..200 {
        let mut skin = String::new();
        let mut want = [
            NAMES.map(|n| pick(&studio, n)),
            NAMES.map(|n| pick(&stage, n)),
        ];
        for _ in 0..rng.below(8) {
            let block = rng.below(3);
            let selector = [":root", "[data-theme=\"studio\"]", "[data-theme=\"stage\"]"][block];
            skin.push_str(selector);
            skin.push_str(" {");
            for _ in 0..rng.below(4) {
                let token = rng.below(NAMES.len());
                let colour = rgb(rng.next() as u32 & 0xff_ffff);
                let Rgba { r, g, b, .. } = colour;
                skin.push_str(&format!(" --{}: #{r:02x}{g:02x}{b:02x};", NAMES[token]));
                for (theme, values) in want.iter_mut().enumerate() {
                    if block == 0 || block == theme + 1 {
                        values[token] = colour;
                    }
                }
            }
            skin.push_str(" }\n");
        }
        for (theme, values) in [STUDIO, STAGE].iter().zip(want) {
            let (tokens, _) = skinned(&skin, theme).expect("skin");
            assert_eq!(NAMES.map(|n| pick(&tokens, n)), values, "{theme}:\n{skin}");
        }
    }
}

fn pick(tokens: &Tokens, name: &str) -> Rgba {
    let c = &tokens.colours;
    match name {
        "surface" => c.surface,
        "ink" => c.ink,
        "screen" => c.screen,
        _ => c.playhead,
    }
}

/// What does not read says why and where, and nothing is guessed.
#[test]
fn a_broken_sheet_says_where() {
    let fails = |skin: &str| skinned(skin, STUDIO).expect_err(skin);
    let at = |line| Some(Place { sheet: 3, line });

    let e = fails(":root {\n  --ink: #12345;\n}");
    assert_eq!(e.at, at(2));
    assert!(matches!(e.problem, Problem::Invalid { ref token, .. } if token == "ink"));
    assert_eq!(e.to_string(), "sheet 3 line 2: --ink cannot be #12345");

    let e = fails(":root { --surface: var(--nowhere); }");
    assert_eq!(
        (e.at, e.problem),
        (at(1), Problem::Unknown("nowhere".into()))
    );

    let e = fails(":root {\n --surface: var(--x);\n --x: var(--surface);\n}");
    assert_eq!(e.problem, Problem::Cycle("surface".into()));

    let e = fails(":root { --surface: var(--ink, #fff); }");
    assert!(matches!(e.problem, Problem::Syntax(_)));
    for broken in [
        ":root { --ink: #fff;",
        "/* open",
        "{ --ink: #fff; }",
        ":root { ink }",
        "x",
    ] {
        assert!(
            matches!(fails(broken).problem, Problem::Syntax(_)),
            "{broken}"
        );
    }
    let e = fails("\n\n@media (x) { :root { --ink: #fff; } }");
    assert_eq!(
        (e.at, e.problem),
        (at(3), Problem::Syntax("blocks do not nest here"))
    );
}

/// A skin that puts text on a colour too close to read is told so.
#[test]
fn a_skin_that_hides_text_is_noted() {
    let (_, notes) = skinned(":root { --ink: var(--grey-200); }", STUDIO).expect("reads");
    let fores = notes.iter().filter_map(|n| match n {
        Note::Contrast { fore, back, ratio } => Some((*fore, *back, *ratio)),
        Note::Unread(..) => None,
    });
    let body = fores
        .clone()
        .find(|(_, back, _)| *back == "body")
        .expect("ink on body");
    assert_eq!((body.0, body.2), ("ink", 1.0));
    assert!(
        fores
            .clone()
            .all(|(fore, _, ratio)| fore == "ink" && ratio < 4.5)
    );
}

/// No sheet, however mangled, makes the reader panic.
#[test]
fn mangled_sheets_never_panic() {
    let pieces = [
        "{", "}", ";", ":", "/*", "*/", "(", ")", "#", "--", "\"", "'", "é", "\n", "var(", ",",
    ];
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for _ in 0..1000 {
        let mut sheet = String::from(BUILT_IN[1]);
        for _ in 0..1 + rng.below(4) {
            let mut at = rng.below(sheet.len());
            while !sheet.is_char_boundary(at) {
                at -= 1;
            }
            if rng.below(2) == 0 {
                sheet.insert_str(at, pieces[rng.below(pieces.len())]);
            } else {
                let mut end = (at + rng.below(12)).min(sheet.len());
                while !sheet.is_char_boundary(end) {
                    end -= 1;
                }
                sheet.replace_range(at..end, "");
            }
        }
        let _ = Tokens::read(&[BUILT_IN[0], &sheet], STUDIO);
    }
}

/// Contrast as WCAG 2.2 measures it.
#[test]
fn contrast_runs_from_one_to_twenty_one() {
    let (black, white) = (rgb(0), rgb(0xff_ffff));
    assert!((black.contrast(white) - 21.0).abs() < 1e-4);
    assert_eq!(white.contrast(white), 1.0);
    assert!((rgb(0x777777).contrast(white) - 4.48).abs() < 0.01);
}

/// The timing curves run as CSS runs them.
#[test]
fn curves_ease_as_css_does() {
    let ease = Ease {
        p1: [0.25, 0.1],
        p2: [0.25, 1.0],
    };
    assert!((ease.at(0.5) - 0.802_403).abs() < 1e-4);
    assert_eq!((ease.at(0.0), ease.at(1.0)), (0.0, 1.0));
    let motion = Tokens::built_in(STUDIO).expect("studio").motion;
    assert!(
        (motion.ease_bounce.at(0.3) - 1.074_169).abs() < 1e-4,
        "it overshoots"
    );
    let mut last = 0.0;
    for i in 0..=100 {
        let y = motion.ease_press.at(i as f32 / 100.0);
        assert!(y >= last - 1e-6, "press never goes back");
        last = y;
    }
}

/// A shadow reads in any order CSS allows, and only those.
#[test]
fn shadows_read_as_css_writes_them() {
    let raise = |value: &str| {
        let skin = format!(":root {{ --shadow-raise: {value}; }}");
        skinned(&skin, STUDIO).map(|(tokens, _)| tokens.shadows.raise)
    };
    let want = raise("inset 0 1px 2px #000").expect("inset first");
    for same in [
        "#000 inset 0 1px 2px",
        "0 1px 2px #000 inset",
        "inset #000 0 1px 2px",
    ] {
        assert_eq!(raise(same).as_ref(), Ok(&want), "{same}");
    }
    assert_eq!(raise("none"), Ok(Vec::new()));
    for broken in [
        "0 inset 1px #000",
        "inset 0 1px inset #000",
        "0 1px",
        "0 #000 1px",
        "0 1px -2px #000",
    ] {
        let e = raise(broken).expect_err(broken);
        assert!(matches!(e.problem, Problem::Invalid { .. }), "{broken}");
    }
}

/// What a skin says that nothing reads is noted, with its line: a token,
/// a rule, a style's property, a misspelt theme.
#[test]
fn what_nothing_reads_is_noted() {
    let skin = ".knob { color: #fff; }\n\
                [data-theme = \"stage\"] { --ink: #000; }\n\
                .label-11 { text-transform: uppercase; }\n\
                @page { margin: 0; }\n\
                @font-face { font-family: \"Face\"; src: url('a.woff2'); }";
    let (_, notes) = skinned(skin, STUDIO).expect("reads");
    let at = |line| Place { sheet: 3, line };
    assert_eq!(
        notes,
        [
            Note::Unread(".label-11 text-transform".into(), at(3)),
            Note::Unread(".knob".into(), at(1)),
            Note::Unread("[data-theme = \"stage\"]".into(), at(2)),
            Note::Unread("@page".into(), at(4)),
        ]
    );
}

/// A statement outside a block is an error, not the next rule lost.
#[test]
fn a_statement_outside_a_block_is_an_error() {
    let e = skinned("@charset \"utf-8\";\n:root { --ink: #fff; }", STUDIO).expect_err("charset");
    assert_eq!(e.at, Some(Place { sheet: 3, line: 1 }));
    assert!(matches!(e.problem, Problem::Syntax(_)));
    let e = skinned(":root { --ink: #fff; } }\n:root { }", STUDIO).expect_err("stray");
    assert!(matches!(e.problem, Problem::Syntax(_)));
}

/// `var()`s that double at every step are refused before they grow.
#[test]
fn a_value_that_grows_without_end_is_refused() {
    let mut skin = String::from(":root { --b0: #fff;");
    for i in 1..64 {
        skin.push_str(&format!(" --b{i}: var(--b{}) var(--b{});", i - 1, i - 1));
    }
    skin.push_str(" --ink: var(--b63); }");
    let e = skinned(&skin, STUDIO).expect_err("grows");
    assert_eq!(e.problem, Problem::Grows("ink".into()));
}

/// D5: egui's own widgets wear the theme: the page, the keys, what is on,
/// the finger's least target and the type sizes.
#[test]
fn pattern_d5_egui_wears_the_theme() {
    for theme in [STUDIO, STAGE] {
        let tokens = Tokens::built_in(theme).expect(theme);
        let mut s = egui::Style::default();
        style::apply(&mut s, &tokens);
        let (c, v) = (&tokens.colours, &s.visuals);
        assert_eq!(v.panel_fill, colour(c.surface));
        assert_eq!(v.widgets.inactive.bg_fill, colour(c.raised));
        assert_eq!(v.widgets.active.bg_fill, colour(c.raised_side));
        assert_eq!(v.widgets.inactive.fg_stroke.color, colour(c.ink));
        assert_eq!(
            (v.selection.bg_fill, v.selection.stroke.color),
            (colour(c.on), colour(c.on_ink))
        );
        assert_eq!(v.dark_mode, theme == STAGE);
        assert_eq!(s.spacing.interact_size, egui::vec2(48.0, 48.0));
        assert_eq!(s.text_styles[&egui::TextStyle::Monospace].size, 13.0);
    }
}

#[test]
fn scaled_tokens_stretch_lengths_alone() {
    let tokens = Tokens::built_in("stage").expect("built in");
    let big = tokens.scaled(2.0);
    assert_eq!(big.sizes.space_3, tokens.sizes.space_3 * 2.0);
    assert_eq!(big.styles.ui_13.size, tokens.styles.ui_13.size * 2.0);
    assert_eq!(big.styles.ui_13.leading, tokens.styles.ui_13.leading);
    let (a, b) = (&tokens.shadows.device[0], &big.shadows.device[0]);
    assert_eq!((b.blur, b.offset[1]), (a.blur * 2.0, a.offset[1] * 2.0));
    assert_eq!(big.colours, tokens.colours);
    assert_eq!(big.motion, tokens.motion);
}
