//! Design tokens (D5): the device's colours, shadows, sizes, motion and
//! type, read from CSS custom-property sheets, the form the design tool
//! exports, so a new design drops in as it comes.
//!
//! A theme is every `:root` block and its own `[data-theme="…"]` blocks,
//! in order, later declarations winning, as in a browser for these
//! sheets. A skin is one more sheet on top: it may override any token,
//! or a palette colour that the roles read, and it may add a theme.
//! Values substitute `var(--name)` first, then parse as their token's
//! kind. Only this subset of CSS is read; anything else is an error with
//! its line, never a guess.

use std::collections::BTreeMap;
use std::fmt;

/// The sheets the device ships with, in reading order.
pub const BUILT_IN: [&str; 2] = [
    include_str!("../../../assets/tokens.css"),
    include_str!("../../../assets/pedal-tokens.css"),
];

/// The light theme, and the default.
pub const STUDIO: &str = "studio";
/// The dark theme.
pub const STAGE: &str = "stage";

/// The longest a value may grow by substitution, so that no skin makes
/// reading slow.
pub const LONGEST: usize = 4096;

/// Text and its background must differ by this contrast ratio at least
/// (WCAG 2.2, 1.4.3, normal text).
pub const TEXT_CONTRAST: f32 = 4.5;
/// Edges, focus rings and other marks that are not text (WCAG 2.2,
/// 1.4.11).
pub const MARK_CONTRAST: f32 = 3.0;

/// A colour in sRGB with straight alpha, as the sheet writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity.
    pub a: u8,
}

impl Rgba {
    /// The colour written `0xRRGGBBAA`.
    pub const fn hex(rgba: u32) -> Self {
        let [r, g, b, a] = rgba.to_be_bytes();
        Self { r, g, b, a }
    }

    /// The colour CSS writes `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
    pub fn css(text: &str) -> Option<Self> {
        Colour::read(text)
    }

    /// Relative luminance of the colour (WCAG 2.2), ignoring opacity.
    pub fn luminance(self) -> f32 {
        let linear = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// The contrast ratio between two opaque colours, 1 to 21.
    pub fn contrast(self, other: Rgba) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

/// One layer of a box shadow, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// Inside the box rather than under it.
    pub inset: bool,
    /// Offset across and down.
    pub offset: [f32; 2],
    /// Blur radius.
    pub blur: f32,
    /// Growth before the blur; negative shrinks.
    pub spread: f32,
    /// Its colour.
    pub colour: Rgba,
}

/// A cubic Bézier timing curve from (0, 0) to (1, 1), as CSS writes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ease {
    /// The first control point.
    pub p1: [f32; 2],
    /// The second control point.
    pub p2: [f32; 2],
}

impl Ease {
    /// Progress at `t` of the time, both 0 to 1; it may overshoot where
    /// the curve does.
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        // Each coordinate is 3(1-s)²s·p1 + 3(1-s)s²·p2 + s³.
        let axis = |p1: f32, p2: f32| {
            let c = 3.0 * p1;
            let b = 3.0 * (p2 - p1) - c;
            [1.0 - c - b, b, c]
        };
        let [ax, bx, cx] = axis(self.p1[0], self.p2[0]);
        let [ay, by, cy] = axis(self.p1[1], self.p2[1]);
        let x = |s: f32| ((ax * s + bx) * s + cx) * s;
        let dx = |s: f32| (3.0 * ax * s + 2.0 * bx) * s + cx;
        // x(s) rises from 0 to 1 because p1 and p2 lie in 0..=1 across:
        // Newton from t, and bisection where the slope flattens.
        let mut s = t;
        for _ in 0..8 {
            let (error, slope) = (x(s) - t, dx(s));
            if error.abs() < 1e-6 {
                return ((ay * s + by) * s + cy) * s;
            }
            if slope.abs() < 1e-6 {
                break;
            }
            s = (s - error / slope).clamp(0.0, 1.0);
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        s = t;
        for _ in 0..32 {
            if x(s) < t {
                lo = s;
            } else {
                hi = s;
            }
            s = 0.5 * (lo + hi);
        }
        ((ay * s + by) * s + cy) * s
    }
}

/// A text style: a face, its size, line height, weight and tracking.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// Font families, preferred first.
    pub family: Vec<String>,
    /// Size in points.
    pub size: f32,
    /// Line height as a multiple of the size.
    pub leading: f32,
    /// Weight, 100 to 900.
    pub weight: u16,
    /// Letter spacing as a multiple of the size.
    pub tracking: f32,
}

/// Where in which sheet, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The sheet, in reading order.
    pub sheet: usize,
    /// The line.
    pub line: u32,
}

/// Why sheets do not make a theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Not the subset of CSS read here.
    Syntax(&'static str),
    /// No sheet names the theme.
    NoTheme(String),
    /// A token the widgets read is not defined.
    Missing(String),
    /// A `var()` names a token no sheet defines.
    Unknown(String),
    /// Tokens that read each other round.
    Cycle(String),
    /// A token whose `var()`s grow it past [`LONGEST`] bytes.
    Grows(String),
    /// A value that is not its token's kind.
    Invalid {
        /// The token.
        token: String,
        /// Its value after substitution.
        value: String,
    },
}

/// A problem, with where it is when it has a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The declaration or the spot in the sheet.
    pub at: Option<Place>,
    /// What is wrong.
    pub problem: Problem,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(at) = self.at {
            write!(f, "sheet {} line {}: ", at.sheet, at.line)?;
        }
        match &self.problem {
            Problem::Syntax(what) => write!(f, "{what}"),
            Problem::NoTheme(theme) => write!(f, "no sheet has the theme {theme}"),
            Problem::Missing(token) => write!(f, "--{token} is not defined"),
            Problem::Unknown(token) => write!(f, "var(--{token}) names no token"),
            Problem::Cycle(token) => write!(f, "--{token} reads itself"),
            Problem::Grows(token) => write!(f, "--{token} grows past {LONGEST} bytes"),
            Problem::Invalid { token, value } => write!(f, "--{token} cannot be {value}"),
        }
    }
}

/// What reads but deserves a look: what a skin says that nothing here
/// reads (a newer skin, or a typo), or colours too close to read.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// A token, a rule's selector, or a type style's property (`.class
    /// property`) that nothing reads.
    Unread(String, Place),
    /// A pair whose contrast is under what its use needs.
    Contrast {
        /// The foreground token.
        fore: &'static str,
        /// The background token.
        back: &'static str,
        /// Their ratio.
        ratio: f32,
    },
}

/// A token's kind: how its value reads.
trait Kind {
    type Out;
    fn read(text: &str) -> Option<Self::Out>;
    /// Scales `value` by `k` where it is a length.
    fn scale(_value: &mut Self::Out, _k: f32) {}
    /// `value` where it is a colour.
    fn rgba(_value: &Self::Out) -> Option<Rgba> {
        None
    }
    /// `value` where it is a shadow.
    fn layers(_value: &Self::Out) -> Option<&[Layer]> {
        None
    }
}

struct Colour;
struct Shadow;
struct Length;
struct Number;
struct Em;
struct Duration;
struct Curve;
struct Fonts;
struct Edges;

impl Kind for Colour {
    type Out = Rgba;
    fn rgba(value: &Rgba) -> Option<Rgba> {
        Some(*value)
    }
    fn read(text: &str) -> Option<Rgba> {
        let digits = (text.strip_prefix('#')?.chars())
            .map(|c| c.to_digit(16))
            .collect::<Option<Vec<u32>>>()?;
        // Each digit is 0 to 15, so every channel fits in a byte.
        let channel = |i: usize| match digits.len() {
            3 | 4 => Some((digits[i] * 17) as u8),
            6 | 8 => Some((digits[2 * i] * 16 + digits[2 * i + 1]) as u8),
            _ => None,
        };
        let alpha = match digits.len() {
            3 | 6 => Some(255),
            _ => channel(3),
        };
        Some(Rgba {
            r: channel(0)?,
            g: channel(1)?,
            b: channel(2)?,
            a: alpha?,
        })
    }
}

impl Kind for Length {
    type Out = f32;
    fn read(text: &str) -> Option<f32> {
        match text.strip_suffix("px") {
            Some(n) => number(n),
            None => (number(text)? == 0.0).then_some(0.0),
        }
    }
    fn scale(value: &mut f32, k: f32) {
        *value *= k;
    }
}

impl Kind for Number {
    type Out = f32;
    fn read(text: &str) -> Option<f32> {
        number(text)
    }
}

impl Kind for Em {
    type Out = f32;
    fn read(text: &str) -> Option<f32> {
        number(text.strip_suffix("em")?)
    }
}

impl Kind for Duration {
    type Out = f32;
    fn read(text: &str) -> Option<f32> {
        match text.strip_suffix("ms") {
            Some(ms) => Some(number(ms)? / 1000.0),
            None => number(text.strip_suffix('s')?),
        }
    }
}

impl Kind for Curve {
    type Out = Ease;
    fn read(text: &str) -> Option<Ease> {
        let args = text.strip_prefix("cubic-bezier(")?.strip_suffix(')')?;
        let n = args
            .split(',')
            .map(|a| number(a.trim()))
            .collect::<Option<Vec<_>>>()?;
        let [x1, y1, x2, y2] = n[..] else { return None };
        ((0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2)).then_some(Ease {
            p1: [x1, y1],
            p2: [x2, y2],
        })
    }
}

impl Kind for Fonts {
    type Out = Vec<String>;
    fn read(text: &str) -> Option<Vec<String>> {
        let names = split(text, ',')
            .map(|name| {
                let name = name.trim();
                let quoted = name
                    .strip_prefix('"')
                    .and_then(|n| n.strip_suffix('"'))
                    .or_else(|| name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')));
                quoted.unwrap_or(name).to_owned()
            })
            .collect::<Vec<_>>();
        names.iter().all(|n| !n.is_empty()).then_some(names)
    }
}

impl Kind for Shadow {
    type Out = Vec<Layer>;
    fn layers(value: &Vec<Layer>) -> Option<&[Layer]> {
        Some(value)
    }
    fn read(text: &str) -> Option<Vec<Layer>> {
        if text == "none" {
            return Some(Vec::new());
        }
        split(text, ',')
            .map(|layer| {
                // `inset`, the colour and the lengths come in any order,
                // the lengths together.
                let (mut inset, mut colour) = (false, None);
                let (mut n, mut first) = (Vec::new(), None);
                for (i, word) in layer.split_whitespace().enumerate() {
                    if word == "inset" && !inset {
                        inset = true;
                    } else if word.starts_with('#') && colour.is_none() {
                        colour = Some(Colour::read(word)?);
                    } else {
                        let first = *first.get_or_insert(i);
                        (first + n.len() == i).then_some(())?;
                        n.push(Length::read(word)?);
                    }
                }
                let colour = colour?;
                let (offset, blur, spread) = match n[..] {
                    [x, y] => ([x, y], 0.0, 0.0),
                    [x, y, blur] => ([x, y], blur, 0.0),
                    [x, y, blur, spread] => ([x, y], blur, spread),
                    _ => return None,
                };
                (blur >= 0.0).then_some(Layer {
                    inset,
                    offset,
                    blur,
                    spread,
                    colour,
                })
            })
            .collect()
    }
    fn scale(value: &mut Vec<Layer>, k: f32) {
        for layer in value {
            layer.offset = layer.offset.map(|n| n * k);
            layer.blur *= k;
            layer.spread *= k;
        }
    }
}

impl Kind for Edges {
    type Out = [f32; 4];
    fn read(text: &str) -> Option<[f32; 4]> {
        let n = text
            .split_whitespace()
            .map(Length::read)
            .collect::<Option<Vec<_>>>()?;
        // Top, right, bottom, left, each side repeating the one across.
        match n[..] {
            [all] => Some([all; 4]),
            [y, x] => Some([y, x, y, x]),
            [top, x, bottom] => Some([top, x, bottom, x]),
            [top, right, bottom, left] => Some([top, right, bottom, left]),
            _ => None,
        }
    }
    fn scale(value: &mut [f32; 4], k: f32) {
        *value = value.map(|n| n * k);
    }
}

fn number(text: &str) -> Option<f32> {
    let ok = !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b'-');
    ok.then(|| text.parse().ok())
        .flatten()
        .filter(|n: &f32| n.is_finite())
}

/// `text` split at `sep` where it is outside brackets and quotes.
fn split(text: &str, sep: char) -> impl Iterator<Item = &str> {
    let mut depth = 0i32;
    let mut quote = None;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, c) if c == sep && depth == 0 => {
                parts.push(&text[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts.into_iter()
}

/// The Rust type a kind reads to.
macro_rules! out {
    (Colour) => { Rgba };
    (Shadow) => { Vec<Layer> };
    (Length) => { f32 };
    (Number) => { f32 };
    (Em) => { f32 };
    (Duration) => { f32 };
    (Curve) => { Ease };
    (Fonts) => { Vec<String> };
    (Edges) => { [f32; 4] };
}

/// Declares the token groups: each field, its kind and its CSS name.
macro_rules! groups {
    ($(
        $(#[$doc:meta])*
        $group:ident { $($field:ident: $kind:ident = $css:literal,)* }
    )*) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Debug, PartialEq)]
            pub struct $group {
                $(
                    #[doc = concat!("`--", $css, "`")]
                    pub $field: out!($kind),
                )*
            }

            impl $group {
                const NAMES: &'static [&'static str] = &[$($css),*];

                fn read(values: &Values) -> Result<Self, Error> {
                    Ok(Self { $($field: values.get::<$kind>($css)?,)* })
                }

                fn scale(&mut self, k: f32) {
                    $(<$kind as Kind>::scale(&mut self.$field, k);)*
                }

                /// The colour token `--css` names, if this group has it.
                #[allow(unreachable_patterns, reason = "a group may hold no colour")]
                fn colour(&self, css: &str) -> Option<Rgba> {
                    match css {
                        $($css => <$kind as Kind>::rgba(&self.$field),)*
                        _ => None,
                    }
                }

                /// The shadow token `--css` names, if this group has it.
                #[allow(dead_code, reason = "a board's shadows are the theme's")]
                #[allow(unreachable_patterns, reason = "a group may hold no shadow")]
                fn layers(&self, css: &str) -> Option<&[Layer]> {
                    match css {
                        $($css => <$kind as Kind>::layers(&self.$field),)*
                        _ => None,
                    }
                }
            }
        )*
    };
}

groups! {
    /// The theme's colours: roles first, then the palette they read.
    Colours {
        surface: Colour = "surface",
        body: Colour = "body",
        faceplate: Colour = "faceplate",
        raised: Colour = "raised",
        raised_side: Colour = "raised-side",
        pad: Colour = "pad",
        pad_ink: Colour = "pad-ink",
        well: Colour = "well",
        recess: Colour = "recess",
        key_bar: Colour = "key-bar",
        dark_key: Colour = "dark-key",
        dark_key_ink: Colour = "dark-key-ink",
        ink: Colour = "ink",
        ink_muted: Colour = "ink-muted",
        edge: Colour = "edge",
        on: Colour = "on",
        on_ink: Colour = "on-ink",
        on_led: Colour = "on-led",
        on_text: Colour = "on-text",
        focus: Colour = "focus",
        focus_ink: Colour = "focus-ink",
        focus_led: Colour = "focus-led",
        accent: Colour = "accent",
        accent_ink: Colour = "accent-ink",
        accent_led: Colour = "accent-led",
        accent_text: Colour = "accent-text",
        track_drums: Colour = "track-drums",
        track_bass: Colour = "track-bass",
        track_lead: Colour = "track-lead",
        track_drums_led: Colour = "track-drums-led",
        track_bass_led: Colour = "track-bass-led",
        track_lead_led: Colour = "track-lead-led",
        track_ink: Colour = "track-ink",
        track_lead_ink: Colour = "track-lead-ink",
        track_ice: Colour = "track-ice",
        track_ice_led: Colour = "track-ice-led",
        track_ice_ink: Colour = "track-ice-ink",
        landmark: Colour = "landmark",
        proposed: Colour = "proposed",
        unresolved: Colour = "unresolved",
        screen: Colour = "screen",
        screen_bezel: Colour = "screen-bezel",
        screen_ink: Colour = "screen-ink",
        led: Colour = "led",
        led_ghost: Colour = "led-ghost",
        led_glow: Colour = "led-glow",
        led_socket: Colour = "led-socket",
        sheen: Colour = "sheen",
        shade: Colour = "shade",
        playhead: Colour = "playhead",
        fog: Colour = "fog",
        settings: Colour = "settings-gear",
        settings_bevel: Colour = "settings-gear-bevel",
        green_deep: Colour = "green-deep",
        green: Colour = "green",
        green_led: Colour = "green-led",
        marine_deep: Colour = "marine-deep",
        marine: Colour = "marine",
        marine_led: Colour = "marine-led",
        orange_deep: Colour = "orange-deep",
        orange: Colour = "orange",
        orange_led: Colour = "orange-led",
        led_red: Colour = "led-red",
        ice_led: Colour = "ice-led",
        grey_100: Colour = "grey-100",
        grey_200: Colour = "grey-200",
        grey_300: Colour = "grey-300",
        grey_400: Colour = "grey-400",
        grey_500: Colour = "grey-500",
        grey_600: Colour = "grey-600",
        grey_700: Colour = "grey-700",
        grey_800: Colour = "grey-800",
        milk_50: Colour = "milk-50",
        milk_100: Colour = "milk-100",
        milk_200: Colour = "milk-200",
        ink_950: Colour = "ink-950",
        ink_900: Colour = "ink-900",
        ink_800: Colour = "ink-800",
        ink_700: Colour = "ink-700",
        ink_600: Colour = "ink-600",
        red: Colour = "red",
        project_tab: Colour = "project-tab",
        kit_piano: Colour = "kit-piano",
        kit_polypragmon: Colour = "kit-polypragmon",
        kit_monoceros: Colour = "kit-monoceros",
        kit_acidlove: Colour = "kit-acidlove",
        pedal_cream: Colour = "pedal-cream",
        fn_column: Colour = "fn-column",
        fn_ink_off: Colour = "fn-ink-off",
        fn_marker_off: Colour = "fn-marker-off",
        screen_tile: Colour = "screen-tile",
        screen_tile_line: Colour = "screen-tile-line",
        screen_icon: Colour = "screen-icon",
        screen_tile_shade: Colour = "screen-tile-shade",
        rec_armed: Colour = "rec-armed",
        rec_armed_line: Colour = "rec-armed-line",
        red_tile_line: Colour = "red-tile-line",
        key_strip: Colour = "key-strip",
        key_strip_side: Colour = "key-strip-side",
        knob_cap: Colour = "knob-cap",
        knob_cap_top: Colour = "knob-cap-top",
        knob_cap_side: Colour = "knob-cap-side",
        knob_pointer: Colour = "knob-pointer",
        knob_dot_on: Colour = "knob-dot-on",
        skin_light: Colour = "skin-light",
        skin_halo: Colour = "skin-halo",
        skin_glow: Colour = "skin-glow",
        pad_dot: Colour = "pad-dot",
        pad_dot_lit: Colour = "pad-dot-lit",
        room_dot: Colour = "room-dot",
        hatch_light: Colour = "hatch-light",
        hatch_shade: Colour = "hatch-shade",
        tab: Colour = "tab",
        add_line: Colour = "add-line",
        strip_dark: Colour = "strip-dark",
        chip_dark: Colour = "chip-dark",
        chip_dark_ring: Colour = "chip-dark-ring",
        band_floor: Colour = "band-floor",
        acid_yellow: Colour = "acid-yellow",
    }

    /// The theme's shadows, outermost layer first.
    Shadows {
        raise: Shadow = "shadow-raise",
        press: Shadow = "shadow-press",
        well: Shadow = "shadow-well",
        device: Shadow = "shadow-device",
        screen: Shadow = "shadow-screen",
        screw: Shadow = "shadow-screw",
    }

    /// Type, spacing, radii and the controls' sizes, in points.
    Sizes {
        text_11: Length = "text-11",
        text_13: Length = "text-13",
        text_16: Length = "text-16",
        text_20: Length = "text-20",
        text_28: Length = "text-28",
        text_40: Length = "text-40",
        text_64: Length = "text-64",
        leading_tight: Number = "leading-tight",
        leading_text: Number = "leading-text",
        tracking_label: Em = "tracking-label",
        space_1: Length = "space-1",
        space_2: Length = "space-2",
        space_3: Length = "space-3",
        space_4: Length = "space-4",
        space_6: Length = "space-6",
        space_8: Length = "space-8",
        space_12: Length = "space-12",
        radius_edge: Length = "radius-edge",
        radius_sm: Length = "radius-sm",
        radius_step: Length = "radius-step",
        radius_fillet: Length = "radius-fillet",
        radius_round: Length = "radius-round",
        touch_min: Length = "touch-min",
        step: Length = "step",
        key_sm: Length = "key-sm",
        knob_sm: Length = "knob-sm",
        knob_md: Length = "knob-md",
        knob_lg: Length = "knob-lg",
        button_lg: Length = "button-lg",
        button_md: Length = "button-md",
        fader_travel: Length = "fader-travel",
        led_size: Length = "led-size",
        stroke: Length = "stroke",
        stroke_bold: Length = "stroke-bold",
        strip: Length = "strip",
        strip_fader: Length = "strip-fader",
        side_panel: Length = "side-panel",
        roll_row: Length = "roll-row",
        speaker_pitch: Length = "speaker-pitch",
        room_dot_pitch: Length = "room-dot-pitch",
        room_dot_size: Length = "room-dot-size",
        pad_dot_pitch: Length = "pad-dot-pitch",
        pad_dot_size: Length = "pad-dot-size",
        hatch_period: Length = "hatch-period",
        hatch_line: Length = "hatch-line",
        dock: Length = "dock",
    }

    /// How long things take, in seconds, and how they ease.
    Motion {
        press: Duration = "dur-press",
        snap: Duration = "dur-snap",
        led: Duration = "dur-led",
        react: Duration = "dur-react",
        pulse: Duration = "dur-pulse",
        sheet: Duration = "dur-sheet",
        fog: Duration = "dur-fog",
        decay: Duration = "dur-decay",
        page: Duration = "dur-page",
        ease_press: Curve = "ease-press",
        ease_snap: Curve = "ease-snap",
        ease_bounce: Curve = "ease-bounce",
        ease_decay: Curve = "ease-decay",
    }

    /// The speaker: its housing's face, its holes' bore, lip and lit rim,
    /// and its LEDs' lens and hot core.
    Speaker {
        face: Colour = "speaker-face",
        hole: Colour = "speaker-hole",
        lip: Colour = "speaker-lip",
        rim: Colour = "speaker-rim",
        led: Colour = "speaker-led",
        core: Colour = "speaker-core",
    }

    /// The four faces by role.
    Faces {
        ui: Fonts = "font-ui",
        label: Fonts = "font-label",
        value: Fonts = "font-value",
        display: Fonts = "font-display",
    }

    /// A pedal: its enclosure, board and cords per theme, and its printed
    /// face, the same in both.
    Pedal {
        shadow: Shadow = "cf-pedal-shadow",
        shadow_lift: Shadow = "cf-pedal-shadow-lift",
        light_top: Colour = "cf-pedal-light-top",
        nut: Colour = "cf-pedal-nut",
        socket: Colour = "cf-pedal-socket",
        cable: Colour = "cf-pedal-cable",
        cable_sheen: Colour = "cf-pedal-cable-sheen",
        tray: Colour = "cf-pedal-tray",
        dash: Colour = "cf-pedal-dash",
        width: Length = "cf-pedal-w",
        height: Length = "cf-pedal-h",
        rim: Length = "cf-pedal-rim",
        radius: Length = "cf-pedal-radius",
        fillet: Length = "cf-pedal-fillet",
        pad: Edges = "cf-pedal-pad",
        gap: Length = "cf-pedal-gap",
        head: Length = "cf-pedal-head-h",
        hit: Length = "cf-pedal-hit",
        knob: Length = "cf-pedal-knob",
        knobs: Length = "cf-pedal-knobs-h",
        screen: Length = "cf-pedal-screen-h",
        foot_row: Length = "cf-pedal-foot-h",
        foot: Length = "cf-pedal-foot",
        screw: Length = "cf-pedal-screw",
        screw_inset: Length = "cf-pedal-screw-inset",
        jack_y: Length = "cf-pedal-jack-y",
        cable_width: Length = "cf-pedal-cable-w",
        board_gap: Length = "cf-pedal-board-gap",
        bypass_saturation: Number = "cf-pedal-bypass-saturation",
        paper: Colour = "paper",
        metal: Colour = "cf-pedal-metal",
        decal: Colour = "cf-pedal-decal",
        decal_shade: Colour = "cf-pedal-decal-shade",
        light: Colour = "cf-pedal-light",
        chrome_hi: Colour = "cf-pedal-chrome-hi",
        chrome: Colour = "cf-pedal-chrome",
        chrome_lo: Colour = "cf-pedal-chrome-lo",
        chrome_edge: Colour = "cf-pedal-chrome-edge",
        piano_cap: Colour = "cf-face-piano-cap",
        poly_cap: Colour = "cf-face-poly-cap",
        mono_cap: Colour = "cf-face-mono-cap",
        acid_cap: Colour = "cf-face-acid-cap",
        piano_sky: Colour = "cf-face-piano-sky",
        poly_sky: Colour = "cf-face-poly-sky",
        mono_sky: Colour = "cf-face-mono-sky",
        acid_sky: Colour = "cf-face-acid-sky",
    }
}

/// Declares the type styles, each by its class in the sheet.
macro_rules! styles {
    ($($field:ident = $class:literal,)*) => {
        /// The type styles: the UI's own text, titles, the device's
        /// labels, values and display.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Styles {
            $(
                #[doc = concat!("`.", $class, "`")]
                pub $field: Text,
            )*
        }

        const STYLES: &[&str] = &[$($class),*];

        impl Styles {
            fn read(values: &Values) -> Result<Self, Error> {
                Ok(Self { $($field: values.style($class)?,)* })
            }

            fn scale(&mut self, k: f32) {
                $(self.$field.size *= k;)*
            }
        }
    };
}

styles! {
    ui_13 = "ui-13",
    ui_16 = "ui-16",
    ui_16_bold = "ui-16-bold",
    title_20 = "title-20",
    title_28 = "title-28",
    label_11 = "label-11",
    value_11 = "value-11",
    value_13 = "value-13",
    value_16 = "value-16",
    value_28 = "value-28",
    display_28 = "display-28",
    display_40 = "display-40",
    display_64 = "display-64",
}

/// The pairs that carry text, and the marks that must stand out.
const TEXT: [(&str, &str); 20] = [
    ("ink", "surface"),
    ("ink", "body"),
    ("ink", "faceplate"),
    ("ink", "raised"),
    ("pad-ink", "pad"),
    ("ink", "well"),
    ("ink-muted", "body"),
    ("ink-muted", "faceplate"),
    ("on-ink", "on"),
    ("on-text", "body"),
    ("focus-ink", "focus"),
    ("accent-ink", "accent"),
    ("accent-text", "body"),
    ("track-ink", "track-drums"),
    ("track-ink", "track-bass"),
    ("track-lead-ink", "track-lead"),
    ("led", "screen"),
    ("dark-key-ink", "dark-key"),
    ("dark-key-ink", "key-bar"),
    ("screen-ink", "screen"),
];
const MARKS: [(&str, &str); 2] = [("edge", "body"), ("focus", "body")];

/// The 64 palette colours by token, in the design's order: eight
/// families of eight, lightest first. Every colour the sheets draw is one
/// of them, as is or with an alpha; Settings recolours from them.
pub const PALETTE: [&str; 64] = [
    "pal-white",
    "pal-milk",
    "pal-paper",
    "pal-linen",
    "pal-chalk",
    "pal-console",
    "pal-room",
    "pal-recess",
    "pal-ice",
    "pal-chrome",
    "pal-socket",
    "pal-pebble",
    "pal-edge",
    "pal-confu-soft",
    "pal-graphite",
    "pal-shade",
    "pal-ink-600",
    "pal-function-key",
    "pal-ink-700",
    "pal-key-bar",
    "pal-ink-800",
    "pal-ink",
    "pal-glass",
    "pal-black",
    "pal-stage-pad",
    "pal-mist",
    "pal-slate",
    "pal-stage-key",
    "pal-stage-key-side",
    "pal-stage-socket",
    "pal-stage-plate",
    "pal-stage-body",
    "pal-marine-led",
    "pal-ultramarine",
    "pal-marine",
    "pal-marine-deep",
    "pal-project",
    "pal-night",
    "pal-deep-night",
    "pal-abyss",
    "pal-pale-blue",
    "pal-sage",
    "pal-green-led",
    "pal-green",
    "pal-green-deep",
    "pal-acid-pink",
    "pal-sand",
    "pal-umber",
    "pal-salmon",
    "pal-led-red",
    "pal-orange-led",
    "pal-speaker-led",
    "pal-confu-orange",
    "pal-oxide-red",
    "pal-red",
    "pal-kiln",
    "pal-screen-ink",
    "pal-cream",
    "pal-amber-led",
    "pal-glow",
    "pal-acid-yellow",
    "pal-poly-gold",
    "pal-ochre",
    "pal-print-gold",
];

/// One theme, every token resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    /// The theme's name.
    pub theme: String,
    /// Colours.
    pub colours: Colours,
    /// Shadows.
    pub shadows: Shadows,
    /// Type, spacing, radii and control sizes.
    pub sizes: Sizes,
    /// Durations and easing.
    pub motion: Motion,
    /// Faces by role.
    pub faces: Faces,
    /// Pedals.
    pub pedal: Pedal,
    /// The speaker.
    pub speaker: Speaker,
    /// The palette, as [`PALETTE`] names it.
    pub palette: [Rgba; 64],
    /// Type styles.
    pub styles: Styles,
}

impl Tokens {
    /// The built-in sheets' `theme`.
    pub fn built_in(theme: &str) -> Result<Tokens, Error> {
        Tokens::read(&BUILT_IN, theme).map(|(tokens, _)| tokens)
    }

    /// The colour token `--name` names, in any group or the palette.
    pub fn colour(&self, name: &str) -> Option<Rgba> {
        (self.colours.colour(name))
            .or_else(|| self.speaker.colour(name))
            .or_else(|| self.pedal.colour(name))
            .or_else(|| self.shadows.colour(name))
            .or_else(|| self.sizes.colour(name))
            .or_else(|| self.motion.colour(name))
            .or_else(|| self.faces.colour(name))
            .or_else(|| {
                PALETTE
                    .iter()
                    .position(|&p| p == name)
                    .map(|i| self.palette[i])
            })
    }

    /// The theme's shadow token `--name` names: a board's shadows take
    /// these, never a pedal's.
    pub fn shadow(&self, name: &str) -> Option<&[Layer]> {
        self.shadows.layers(name)
    }

    /// The names [`Tokens::shadow`] knows.
    pub fn shadow_names() -> &'static [&'static str] {
        Shadows::NAMES
    }

    /// The names a board's colours may take, roles first: the device's
    /// roles, the speaker's and the palette, never a pedal's.
    pub fn colour_names() -> impl Iterator<Item = &'static str> {
        (Colours::NAMES.iter().chain(Speaker::NAMES).chain(&PALETTE)).copied()
    }

    /// The same look with every length `k` times as long: what draws
    /// at the window's own size inside a scaled device.
    pub fn scaled(&self, k: f32) -> Tokens {
        let mut t = self.clone();
        t.colours.scale(k);
        t.shadows.scale(k);
        t.sizes.scale(k);
        t.motion.scale(k);
        t.faces.scale(k);
        t.pedal.scale(k);
        t.speaker.scale(k);
        t.styles.scale(k);
        t
    }

    /// `theme` from `sheets` in order, a skin last, with what deserves a
    /// look.
    pub fn read(sheets: &[&str], theme: &str) -> Result<(Tokens, Vec<Note>), Error> {
        let mut values = Values::default();
        let mut named = false;
        for (index, sheet) in sheets.iter().enumerate() {
            for rule in rules(sheet, index + 1)? {
                named |= rule.selectors.iter().any(|s| is_theme(s, theme));
                values.add(&rule, theme);
            }
        }
        if !named {
            return Err(Error {
                at: None,
                problem: Problem::NoTheme(theme.to_owned()),
            });
        }
        let tokens = Tokens {
            theme: theme.to_owned(),
            colours: Colours::read(&values)?,
            shadows: Shadows::read(&values)?,
            sizes: Sizes::read(&values)?,
            motion: Motion::read(&values)?,
            faces: Faces::read(&values)?,
            pedal: Pedal::read(&values)?,
            speaker: Speaker::read(&values)?,
            palette: values.palette()?,
            styles: Styles::read(&values)?,
        };
        let mut notes = values.unread();
        notes.extend(values.contrast()?);
        Ok((tokens, notes))
    }
}

/// Does `selector` pick `theme`? `:root` is not a theme's own.
fn is_theme(selector: &str, theme: &str) -> bool {
    theme_of(selector) == Some(theme)
}

/// The theme a `[data-theme="…"]` selector picks.
fn theme_of(selector: &str) -> Option<&str> {
    let name = (selector.strip_prefix("[data-theme=")?).strip_suffix(']')?;
    Some(name.trim_matches(|c| c == '"' || c == '\''))
}

/// The properties a type style reads.
const PROPERTIES: [&str; 5] = [
    "font-family",
    "font-size",
    "line-height",
    "font-weight",
    "letter-spacing",
];

/// The declarations a theme sees, last one winning.
#[derive(Default)]
struct Values {
    tokens: BTreeMap<String, (String, Place)>,
    classes: BTreeMap<String, BTreeMap<String, (String, Place)>>,
    /// Selectors nothing reads.
    ignored: Vec<(String, Place)>,
}

impl Values {
    fn add(&mut self, rule: &Rule, theme: &str) {
        let picks = rule
            .selectors
            .iter()
            .any(|s| s == ":root" || is_theme(s, theme));
        for (name, value, at) in &rule.declarations {
            match name.strip_prefix("--") {
                Some(token) if picks => {
                    self.tokens.insert(token.to_owned(), (value.clone(), *at));
                }
                _ => {}
            }
        }
        for selector in &rule.selectors {
            if let Some(class) = selector.strip_prefix('.').filter(|c| STYLES.contains(c)) {
                let style = self.classes.entry(class.to_owned()).or_default();
                for (name, value, at) in &rule.declarations {
                    style.insert(name.clone(), (value.clone(), *at));
                }
            } else if !(selector == ":root" || theme_of(selector).is_some()) {
                self.ignored.push((selector.clone(), rule.at));
            }
        }
    }

    /// The value of `token` with every `var()` substituted.
    fn text(&self, token: &str) -> Result<(String, Option<Place>), Error> {
        let Some((value, at)) = self.tokens.get(token) else {
            return Err(Error {
                at: None,
                problem: Problem::Missing(token.to_owned()),
            });
        };
        Ok((self.substitute(value, *at, token, 0)?, Some(*at)))
    }

    fn substitute(
        &self,
        value: &str,
        at: Place,
        token: &str,
        depth: usize,
    ) -> Result<String, Error> {
        if depth > self.tokens.len() {
            return Err(Error {
                at: Some(at),
                problem: Problem::Cycle(token.to_owned()),
            });
        }
        let mut out = String::new();
        let mut rest = value;
        while let Some(start) = rest.find("var(") {
            out.push_str(&rest[..start]);
            let inner = &rest[start + 4..];
            let end = inner.find(')').ok_or(Error {
                at: Some(at),
                problem: Problem::Syntax("var( is not closed"),
            })?;
            let name = inner[..end].trim();
            let Some(name) = name.strip_prefix("--").filter(|n| !n.contains(',')) else {
                return Err(Error {
                    at: Some(at),
                    problem: Problem::Syntax("var() takes one --name, without a fallback"),
                });
            };
            let Some((next, _)) = self.tokens.get(name) else {
                return Err(Error {
                    at: Some(at),
                    problem: Problem::Unknown(name.to_owned()),
                });
            };
            out.push_str(&self.substitute(next, at, token, depth + 1)?);
            rest = &inner[end + 1..];
            if out.len() > LONGEST {
                return Err(Error {
                    at: Some(at),
                    problem: Problem::Grows(token.to_owned()),
                });
            }
        }
        out.push_str(rest);
        Ok(out)
    }

    fn get<K: Kind>(&self, token: &str) -> Result<K::Out, Error> {
        let (value, at) = self.text(token)?;
        K::read(value.trim()).ok_or(Error {
            at,
            problem: Problem::Invalid {
                token: token.to_owned(),
                value,
            },
        })
    }

    fn style(&self, class: &str) -> Result<Text, Error> {
        let empty = BTreeMap::new();
        let style = self.classes.get(class).unwrap_or(&empty);
        let read = |property: &str| -> Result<(String, Option<Place>), Error> {
            let missing = || Error {
                at: None,
                problem: Problem::Missing(format!("{class} {property}")),
            };
            let (value, at) = style.get(property).ok_or_else(missing)?;
            let value = self.substitute(value, *at, class, 0)?;
            Ok((value.trim().to_owned(), Some(*at)))
        };
        let invalid = |property: &str, (value, at): (String, Option<Place>)| Error {
            at,
            problem: Problem::Invalid {
                token: format!("{class} {property}"),
                value,
            },
        };
        let field = |property: &str, parse: &dyn Fn(&str) -> Option<f32>| {
            let found = read(property)?;
            parse(&found.0).ok_or_else(|| invalid(property, found))
        };
        let family = read("font-family")?;
        let weight = read("font-weight")?;
        Ok(Text {
            family: Fonts::read(&family.0).ok_or_else(|| invalid("font-family", family))?,
            size: field("font-size", &Length::read)?,
            leading: field("line-height", &Number::read)?,
            weight: (weight.0.parse::<u16>().ok())
                .filter(|w| (100..=900).contains(w))
                .ok_or_else(|| invalid("font-weight", weight))?,
            tracking: match style.contains_key("letter-spacing") {
                true => field("letter-spacing", &Em::read)?,
                false => 0.0,
            },
        })
    }

    /// The palette's colours in [`PALETTE`]'s order.
    fn palette(&self) -> Result<[Rgba; 64], Error> {
        let mut colours = [Rgba::hex(0); 64];
        for (colour, name) in colours.iter_mut().zip(PALETTE) {
            *colour = self.get::<Colour>(name)?;
        }
        Ok(colours)
    }

    /// Tokens defined that no group reads.
    fn unread(&self) -> Vec<Note> {
        let known = [
            Colours::NAMES,
            Shadows::NAMES,
            Sizes::NAMES,
            Motion::NAMES,
            Faces::NAMES,
            Pedal::NAMES,
            Speaker::NAMES,
            &PALETTE,
        ];
        let tokens = (self.tokens.iter())
            .filter(|(name, _)| !known.iter().any(|names| names.contains(&name.as_str())))
            .map(|(name, (_, at))| Note::Unread(name.clone(), *at));
        let properties = self.classes.iter().flat_map(|(class, style)| {
            (style.iter())
                .filter(|(name, _)| !PROPERTIES.contains(&name.as_str()))
                .map(move |(name, (_, at))| Note::Unread(format!(".{class} {name}"), *at))
        });
        let rules = (self.ignored.iter()).map(|(selector, at)| Note::Unread(selector.clone(), *at));
        tokens.chain(properties).chain(rules).collect()
    }

    fn contrast(&self) -> Result<Vec<Note>, Error> {
        let mut notes = Vec::new();
        let pairs = TEXT.iter().map(|p| (p, TEXT_CONTRAST));
        for (&(fore, back), least) in pairs.chain(MARKS.iter().map(|p| (p, MARK_CONTRAST))) {
            let ratio = self
                .get::<Colour>(fore)?
                .contrast(self.get::<Colour>(back)?);
            if ratio < least {
                notes.push(Note::Contrast { fore, back, ratio });
            }
        }
        Ok(notes)
    }
}

/// A rule: its selectors and its declarations, each with its place.
struct Rule {
    selectors: Vec<String>,
    at: Place,
    declarations: Vec<(String, String, Place)>,
}

/// The rules of one sheet, comments dropped. An at-rule keeps its name as
/// its one selector and no declarations: `@font-face` is the page's.
fn rules(sheet: &str, index: usize) -> Result<Vec<Rule>, Error> {
    let place = |at: usize| Place {
        sheet: index,
        line: 1 + sheet.as_bytes()[..at]
            .iter()
            .filter(|&&b| b == b'\n')
            .count() as u32,
    };
    let fail = |at: usize, what| Error {
        at: Some(place(at)),
        problem: Problem::Syntax(what),
    };
    // Comments become spaces, so every offset keeps its line.
    let mut text = sheet.as_bytes().to_vec();
    let mut i = 0;
    while let Some(start) = sheet[i..].find("/*").map(|s| s + i) {
        let end = sheet[start + 2..]
            .find("*/")
            .map(|e| start + 2 + e + 2)
            .ok_or_else(|| fail(start, "a comment is not closed"))?;
        for b in &mut text[start..end] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
        i = end;
    }
    let text = String::from_utf8(text).map_err(|_| fail(0, "not UTF-8"))?;

    let mut rules = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find('{').map(|o| o + at) {
        let head = text[at..open].trim();
        let begin = at + (text[at..open].len() - text[at..open].trim_start().len());
        if let Some(stray) = text[at..open].find([';', '}']) {
            return Err(fail(at + stray, "a statement or a } outside a block"));
        }
        let close = text[open..]
            .find('}')
            .map(|c| c + open)
            .ok_or_else(|| fail(open, "a block is not closed"))?;
        let body = &text[open + 1..close];
        if body.contains('{') {
            return Err(fail(open, "blocks do not nest here"));
        }
        if head.is_empty() {
            return Err(fail(open, "a block without a selector"));
        }
        if head.starts_with('@') {
            if head != "@font-face" {
                rules.push(Rule {
                    selectors: vec![head.to_owned()],
                    at: place(begin),
                    declarations: Vec::new(),
                });
            }
        } else {
            let mut declarations = Vec::new();
            let mut start = open + 1;
            for part in split(body, ';') {
                let (name, value) = match part.split_once(':') {
                    Some((name, value)) => (name.trim(), value.trim()),
                    None if part.trim().is_empty() => {
                        start += part.len() + 1;
                        continue;
                    }
                    None => return Err(fail(start, "a declaration without a colon")),
                };
                let line = start + (part.len() - part.trim_start().len());
                if name.is_empty() || value.is_empty() {
                    return Err(fail(line, "an empty name or value"));
                }
                declarations.push((name.to_owned(), value.to_owned(), place(line)));
                start += part.len() + 1;
            }
            rules.push(Rule {
                selectors: split(head, ',').map(|s| s.trim().to_owned()).collect(),
                at: place(begin),
                declarations,
            });
        }
        at = close + 1;
    }
    if !text[at..].trim().is_empty() {
        return Err(fail(at, "text after the last block"));
    }
    Ok(rules)
}
