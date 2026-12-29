use super::{Action, COLORS, Canvas};
use crate::pip;
use image::{RgbaImage, imageops};
use std::sync::LazyLock;

pub(super) const NAMES: [&str; 8] = [
    "Felix", "Byte", "Otto", "Mochi", "Sunny", "Pip", "Chip", "Boo",
];

// The nameplate color is also the lit side of the fur. Pip wears Diffy's blue.
const BASE: [u32; 8] = [
    0xd95317, 0x27854b, 0x8042c5, 0xda477c, 0xd38613, 0x1b62c5, 0x0b8d86, 0x5e54ca,
];

struct CastArt {
    fur: [RgbaImage; 8],
    face: RgbaImage,
    paws: [String; 8],
}

// Use the same fur, lighting and facial features as Pip in the sidebar. Resize
// the two masks just once, at the factory canvas's double resolution.
static ART: LazyLock<CastArt> = LazyLock::new(|| {
    let resize = |mask: RgbaImage| imageops::resize(&mask, 80, 80, imageops::FilterType::Triangle);
    let mask = resize(pip::fur_mask());
    CastArt {
        fur: std::array::from_fn(|i| pip::tint(mask.clone(), BASE[i], COLORS[i])),
        face: resize(pip::face_mask()),
        paws: std::array::from_fn(|i| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <radialGradient id="fur" cx="38%" cy="28%" r="70%">
            <stop stop-color="#{light:06x}"/><stop offset="1" stop-color="#{base:06x}"/></radialGradient>
            <ellipse cx="5" cy="7" rx="4.7" ry="2.4" fill="#121019" opacity=".34"/>
            <ellipse cx="5" cy="4.6" rx="4.2" ry="3.9" fill="url(#fur)"/>
            <path d="M3.3 2.7Q5 1.4 6 2" stroke="white" opacity=".36" stroke-linecap="round" fill="none"/></svg>"##,
                base = BASE[i],
                light = COLORS[i]
            )
        }),
    }
});

// These ornaments are positioned in the same 40 x 40 space as the portrait.
const HEADSET: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
    <path d="M3 22C1 0 39 0 37 22" fill="none" stroke="#1b2032" stroke-width="3"/>
    <path d="M3 21C1 -1 39 -1 37 21" fill="none" stroke="#838ba1"/>
    <g fill="#282d43" stroke="#141828">
        <rect x=".6" y="16" width="6" height="12" rx="3"/>
        <rect x="33.4" y="16" width="6" height="12" rx="3"/>
    </g><path d="M2.5 20v4M37.5 20v4" stroke="#8cffff" stroke-width="1.5" stroke-linecap="round"/>
    </svg>"##;
const GLASSES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
    <g fill="none" stroke="#252437" stroke-width="1.5">
    <circle cx="13.7" cy="22" r="5.6"/><circle cx="26.3" cy="22" r="5.6"/>
    <path d="M19 21q1-1 2 0M8 21l-4-1M32 21l4-1"/>
    </g><path d="M10 21l2-2M23 21l2-2" stroke="#fff" opacity=".8" stroke-linecap="round"/>
    </svg>"##;
const BOW: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
    <g transform="rotate(18 28 9)" stroke="#ab2854" stroke-width=".6">
    <path d="M28 9Q18 -1 21 13Q23 15 28 10Q38 18 35 5Q33 4 28 9" fill="#f34173"/>
    <path d="M23 7l4 2M33 7l-4 2" stroke="#ffbad3" stroke-width="1.6"/>
    <circle cx="28" cy="9.5" r="2.2" fill="#ffb132"/></g></svg>"##;
const SPROUT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
    <path d="M20 10Q19 2 10 2Q11 9 20 8Q28 9 30 0Q20 0 20 8" fill="#a2e567" stroke="#338040"/>
    <path d="M20 11V8L26 3M20 8L14 5" stroke="#338040" fill="none"/></svg>"##;
const STAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
    <path d="M11 5l1.8 3.7 4.2.6-3 3 .7 4-3.7-2-3.7 2 .7-4-3-3 4.2-.6Z" fill="#ffe575" stroke="#d58325" stroke-linejoin="round"/>
    <path d="M8 10l2-.5 1-2" stroke="white" fill="none" stroke-linecap="round"/></svg>"##;
const BLINK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
    <path d="M11 22q3 2 5 0M24 22q3 2 5 0M18.5 24.7q1.5 1.4 3 0" fill="none" stroke="#21152a" stroke-width="1.4" stroke-linecap="round"/></svg>"##;
const HAPPY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
    <path d="M11 22q3-5 5 0M24 22q3-5 5 0M18 24q2 3 4 0" fill="none" stroke="#21152a" stroke-width="1.6" stroke-linecap="round"/></svg>"##;
const WORRIED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
    <path d="M11 18l4-2M25 16l4 2M18.5 25q1.5-2 3 0" fill="none" stroke="#21152a" stroke-width="1.5" stroke-linecap="round"/>
    <g fill="#21152a"><ellipse cx="14" cy="21" rx="2" ry="3"/><ellipse cx="26" cy="21" rx="2" ry="3"/></g></svg>"##;

pub(super) fn draw(
    c: &mut Canvas,
    x: i32,
    y: i32,
    kind: usize,
    action: Action,
    tick: u64,
    walking: bool,
) {
    let stride = (tick % 2) as i32;
    let lift = if walking {
        stride * 2
    } else {
        i32::from(tick % 22 < 9)
    };
    let top = y - 45 - lift;
    let left = x - 20;
    // At a workstation the tabletop hides the feet.
    for side in [-1, 1] {
        let step = if walking && side == 2 * stride - 1 {
            3
        } else {
            0
        };
        c.sprite(x - 5 + side * 6, y - 10 - step, &ART.paws[kind]);
    }
    c.blit(left, top, &ART.fur[kind]);
    let (dx, dy) = match action {
        Action::Think => (1, -2),
        Action::Read => ((tick / 3 % 3) as i32 - 2, 1),
        Action::Write | Action::Run | Action::Test => (-1, 1),
        Action::Wait | Action::Spawn => (1, -1),
        _ => (0, 0),
    };
    let (fx, fy) = (left + dx, top + dy);
    match action {
        Action::Done => c.sprite(fx, fy, HAPPY),
        Action::Error => c.sprite(fx, fy, WORRIED),
        _ if tick % 37 == 23 => c.sprite(fx, fy, BLINK),
        _ => c.blit(fx, fy, &ART.face),
    }
    match kind {
        0 | 7 => c.sprite(left, top, HEADSET),
        2 => c.sprite(left, top, SPROUT),
        3 => c.sprite(left, top, BOW),
        6 => c.sprite(left, top, STAR),
        _ => (),
    }
    if kind == 1 || action == Action::Read {
        c.sprite(fx, fy, GLASSES);
    }
    let (bg, path) = match action {
        Action::Wait => ("ffd15b", "M6 3v3.5M6 9h.01"),
        Action::Think => ("fffaf3", "M3 6h.01M6 6h.01M9 6h.01"),
        Action::Error => ("ff7979", "M4 4l4 4M8 4L4 8"),
        Action::Spawn => ("87eacd", "M6 3v3M3 9V6h6v3"),
        Action::Test => ("87eacd", "M3 8V6M6 8V3M9 8V5"),
        Action::Run => ("87eacd", "M3 4l2 2-2 2M7 8h2"),
        Action::Done => ("87eacd", "M3 6l2 2 4-4"),
        Action::Idle | Action::Write | Action::Read => return,
    };
    let badge = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12">
        <circle cx="6" cy="6" r="5.6" fill="#{bg}" stroke="#293140" stroke-width=".6"/>
        <path d="{path}" fill="none" stroke="#202234" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
    );
    c.sprite(x + 15, top + 1, &badge);
}

// Draw after the desk, so the paws rest on the keyboard.
pub(super) fn draw_paws(c: &mut Canvas, x: i32, y: i32, kind: usize, action: Action, tick: u64) {
    for side in [-1, 1] {
        let lift = match action {
            Action::Write | Action::Run => 1 + side * (2 * (tick % 2) as i32 - 1),
            Action::Wait if side == 1 => 8 + (tick % 3) as i32,
            Action::Done | Action::Spawn => 4 + (tick % 2) as i32,
            _ => 0,
        };
        c.sprite(x - 5 + side * 8, y - 12 - lift, &ART.paws[kind]);
    }
}

#[test]
fn pip_variants_share_a_silhouette_but_have_distinct_colors() {
    let mut colors = std::collections::HashSet::new();
    for fur in &ART.fur {
        assert_eq!(fur.dimensions(), ART.face.dimensions());
        assert_eq!(fur.get_pixel(0, 0)[3], 0);
        let center = fur.get_pixel(40, 40);
        assert_eq!(center[3], 255);
        assert!(colors.insert(center));
    }
}
