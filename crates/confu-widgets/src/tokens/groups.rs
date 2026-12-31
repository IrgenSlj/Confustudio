//! Token groups and style declarations.

use super::*;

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
            #[derive(Clone, Debug, Default, PartialEq)]
            pub struct $group {
                $(
                    #[doc = concat!("`--", $css, "`")]
                    pub $field: out!($kind),
                )*
            }

            impl $group {
                pub(super) const NAMES: &'static [&'static str] = &[$($css),*];

                // Filled in place, a group has one way to be dropped, and a
                // boxed error is one word: the many reads stay small.
                pub(super) fn read(values: &Values) -> Result<Self, Box<Error>> {
                    let mut group = Self::default();
                    $(values.put::<$kind>($css, &mut group.$field)?;)*
                    Ok(group)
                }

                pub(super) fn scale(&mut self, k: f32) {
                    $(<$kind as Kind>::scale(&mut self.$field, k);)*
                }

                /// The colour token `--css` names, if this group has it.
                #[allow(unreachable_patterns, reason = "a group may hold no colour")]
                pub(super) fn colour(&self, css: &str) -> Option<Rgba> {
                    match css {
                        $($css => <$kind as Kind>::rgba(&self.$field),)*
                        _ => None,
                    }
                }

                /// This group's colours, to change them.
                #[allow(dead_code, reason = "only the roles' are changed")]
                pub(super) fn colours_mut(&mut self) -> impl Iterator<Item = &mut Rgba> {
                    [$(<$kind as Kind>::rgba_mut(&mut self.$field),)*].into_iter().flatten()
                }

                /// The shadow token `--css` names, if this group has it.
                #[allow(dead_code, reason = "a board's shadows are the theme's")]
                #[allow(unreachable_patterns, reason = "a group may hold no shadow")]
                pub(super) fn layers(&self, css: &str) -> Option<&[Layer]> {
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
        track_drums_ink: Colour = "track-drums-ink",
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
        zero_mark: Colour = "zero-mark",
        project_tab: Colour = "project-tab",
        kit_piano: Colour = "kit-piano",
        kit_polypragmon: Colour = "kit-polypragmon",
        kit_monoceros: Colour = "kit-monoceros",
        kit_acidlove: Colour = "kit-acidlove",
        kit_strings: Colour = "kit-strings",
        pedal_cream: Colour = "pedal-cream",
        fn_column: Colour = "fn-column",
        fn_ink_off: Colour = "fn-ink-off",
        fn_marker_off: Colour = "fn-marker-off",
        screen_tile_line: Colour = "screen-tile-line",
        screen_icon: Colour = "screen-icon",
        screen_tile_shade: Colour = "screen-tile-shade",
        band_low: Colour = "band-low",
        band_mid: Colour = "band-mid",
        band_high: Colour = "band-high",
        screen_key_on: Colour = "screen-key-on",
        screen_key_on_ink: Colour = "screen-key-on-ink",
        screen_key_on_line: Colour = "screen-key-on-line",
        screen_key_rec: Colour = "screen-key-rec",
        screen_key_fixed: Colour = "screen-key-fixed",
        red_tile_line: Colour = "red-tile-line",
        strip_cut: Colour = "strip-cut",
        strip_lip: Colour = "strip-lip",
        knob_flat: Colour = "knob-flat",
        strip_well: Colour = "strip-well",
        strip_lit: Colour = "strip-lit",
        strip_lit_core: Colour = "strip-lit-core",
        key_strip: Colour = "key-strip",
        key_strip_side: Colour = "key-strip-side",
        key_lip: Colour = "key-lip",
        knob_cap: Colour = "knob-cap",
        knob_cap_top: Colour = "knob-cap-top",
        knob_cap_low: Colour = "knob-cap-low",
        knob_cap_lip: Colour = "knob-cap-lip",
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

    /// A player's screen: each band of a wave from its peak to the centre
    /// line, the hot cues, and the veil over what has played.
    Deck {
        wave_low_0: Colour = "wave-low-0",
        wave_low_1: Colour = "wave-low-1",
        wave_low_2: Colour = "wave-low-2",
        wave_mid_0: Colour = "wave-mid-0",
        wave_mid_1: Colour = "wave-mid-1",
        wave_mid_2: Colour = "wave-mid-2",
        wave_high_0: Colour = "wave-high-0",
        wave_high_1: Colour = "wave-high-1",
        wave_high_2: Colour = "wave-high-2",
        cue_a: Colour = "cue-a",
        cue_b: Colour = "cue-b",
        cue_c: Colour = "cue-c",
        cue_d: Colour = "cue-d",
        cue_e: Colour = "cue-e",
        cue_f: Colour = "cue-f",
        cue_g: Colour = "cue-g",
        cue_h: Colour = "cue-h",
        veil: Colour = "played-veil",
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
        strings_cap: Colour = "cf-face-strings-cap",
        piano_sky: Colour = "cf-face-piano-sky",
        poly_sky: Colour = "cf-face-poly-sky",
        mono_sky: Colour = "cf-face-mono-sky",
        acid_sky: Colour = "cf-face-acid-sky",
        strings_sky: Colour = "cf-face-strings-sky",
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

        pub(super) const STYLES: &[&str] = &[$($class),*];

        impl Styles {
            pub(super) fn read(values: &Values) -> Result<Self, Error> {
                Ok(Self { $($field: values.style($class)?,)* })
            }

            pub(super) fn scale(&mut self, k: f32) {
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
