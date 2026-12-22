pub(crate) const FG: u32 = 0xededef;
pub(crate) const MUTED: u32 = 0x929298;
pub(crate) const DIM: u32 = 0x858585;
pub(crate) const LINE: u32 = 0x1e1e20;
pub(crate) const GREEN: u32 = 0x3fb950;
pub(crate) const BG: u32 = 0x0b0b0c;
pub(crate) const RED: u32 = 0xf85149;
pub(crate) const GOLD: u32 = 0xd29922;
pub(crate) const SURFACE: u32 = 0x141416;
pub(crate) const HOVER: u32 = 0x1c1c1f;
pub(crate) const ACTIVE: u32 = 0x242428;
pub(crate) const CONTROL_LINE: u32 = 0x333333;
pub(crate) const FOCUS: u32 = 0x858585;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Theme {
    #[default]
    System,
    Dark,
    White,
}
impl Theme {
    pub fn is_white(self, appearance: gpui::WindowAppearance) -> bool {
        match self {
            Self::System => matches!(
                appearance,
                gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
            ),
            Self::Dark => false,
            Self::White => true,
        }
    }
}

// Diffy draws a single window. Resolve colors at paint time so the same
// semantic colors can also be used by text fields, canvases and overlays.
thread_local! {
    static WHITE:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
}
pub(crate) fn set_white(value: bool) {
    WHITE.set(value)
}
pub(crate) fn is_white() -> bool {
    WHITE.get()
}
use crate::settings;
type Fade = (
    Option<(settings::Accent, settings::Accent, f32)>,
    Option<(bool, f32)>,
);
thread_local! { static FADE:std::cell::Cell<Fade>=const {std::cell::Cell::new((None,None))}; }
pub(crate) fn palette_fade(
    wave: Option<(settings::Accent, settings::Accent, f32)>,
    theme: Option<(bool, f32)>,
) {
    FADE.set((wave, theme))
}
/// Colors are blending into a new theme or accent.
pub(crate) fn fading() -> bool {
    let (wave, theme) = FADE.get();
    wave.is_some() || theme.is_some()
}
pub(crate) fn rgb(value: u32) -> gpui::Rgba {
    let resolve = |v, light| gpui::rgb(if light { white_color(v) } else { v });
    let (wave, fade) = FADE.get();
    let mut dst = resolve(value, is_white());
    let from = if let Some((old, new, t)) = wave {
        [
            (new.base, old.base),
            (new.light, old.light),
            (new.hover, old.hover),
            (new.dark, old.dark),
        ]
        .into_iter()
        .find(|p| p.0 == value)
        .map(|p| (resolve(p.1, is_white()), t))
    } else {
        fade.map(|(old, t)| (resolve(value, old), t))
    };
    if let Some((a, t)) = from {
        dst.r = a.r + (dst.r - a.r) * t;
        dst.g = a.g + (dst.g - a.g) * t;
        dst.b = a.b + (dst.b - a.b) * t;
    }
    dst
}

pub(crate) fn tinted(value: u32, alpha: u8) -> gpui::Rgba {
    gpui::Rgba {
        a: f32::from(alpha) / 255.,
        ..rgb(value)
    }
}

fn white_color(value: u32) -> u32 {
    match value {
        FG | 0xe6edf3 => 0x20232a,
        MUTED | 0x8b949e => 0x555d69,
        DIM => 0x636b78,
        BG => 0xffffff,
        SURFACE => 0xf8f9fb,
        LINE => 0xe4e7ec,
        CONTROL_LINE => 0xcdd2da,
        HOVER | 0x171717 => 0xf1f3f6,
        ACTIVE => 0xe8ecf1,
        GREEN => 0x167046,
        RED => 0xbc3445,
        GOLD => 0x895508,
        // Solid accent fills darken on hover against a light surface.
        0x238636 => 0x16794c,
        0x258f40 => 0x11673f,
        0x1b62c5 => 0x2563cf,
        0x2471d6 => 0x1d51b4,
        0x7042c4 => 0x7145cc,
        0x8054d1 => 0x5e35b7,
        0xff8a30 => 0xff923e,
        0xffa052 => 0xf47d25,
        0xffd43b => 0xfaca35,
        0xffe066 => 0xefb921,
        0xb32971 => 0xbd326f,
        0xc2387d => 0xa22560,
        // Accent foregrounds, links and syntax highlighting.
        0x65aaff | 0x54a7ff | 0x4493f8 | 0x58a6ff | 0x79b8ff | 0x79baff => 0x235db1,
        0xb394ff | 0xb493fa | 0xb589fa | 0xd2a8ff => 0x6740b0,
        0xff83bc | 0xdb61a2 => 0xaa2c65,
        0xffa65b | 0xed916c => 0xa7460b,
        0xffde62 => 0x805e05,
        0xff7b72 => 0xb41f38,
        0xa5d6ff => 0x124574,
        0x79c0ff => 0x0057a4,
        // Selected controls.
        0x142718 | 0x102016 => 0xe7f6ee,
        0x11223a => 0xeaf2ff,
        0x271c39 => 0xf2edff,
        0x341828 => 0xffedf5,
        0x351e0c => 0xfff0e3,
        0x302809 => 0xfff6d5,
        // Diff rows and gutters.
        0x102114 => 0xe6ffec,
        0x1f4d28 => 0xcdf5d5,
        0x231211 | 0x191011 => 0xffebe9,
        0x521f1d => 0xffcecb,
        0x0f1723 => 0xecf5ff,
        0x1c4072 => 0xd7e9ff,
        0x142131 => 0xdaebff,
        0x1b314d => 0xbcdcff,
        // Push banner and contribution graph.
        0x1a1608 => 0xfffae7,
        0x4a3b12 => 0xe5ca72,
        0x2a2310 => 0xfff1b9,
        0x191c20 => 0xe9edf1,
        0x0e4429 => 0xaceebb,
        0x006d32 => 0x4ac26b,
        0x26a641 => 0x269449,
        0x39d353 => 0x116329,
        other => other,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use gpui::WindowAppearance::*;
    #[test]
    fn follows_system_only_when_selected() {
        for appearance in [Light, VibrantLight, Dark, VibrantDark] {
            assert_eq!(
                Theme::System.is_white(appearance),
                matches!(appearance, Light | VibrantLight)
            );
            assert!(Theme::White.is_white(appearance));
            assert!(!Theme::Dark.is_white(appearance));
        }
    }
    #[test]
    fn switches_surfaces_and_text_together() {
        for white in [true, false] {
            set_white(white);
            assert_eq!(rgb(BG).r > rgb(FG).r, white);
            assert_eq!(rgb(SURFACE).g > rgb(MUTED).g, white);
            assert_ne!(rgb(BG), rgb(SURFACE));
        }
    }
}
