use super::{Canvas, rasterize};
use std::fmt::Write;

pub(super) fn room(w: i32, h: i32, night: bool, ci: Option<bool>) -> image::RgbaImage {
    let mid = w / 2;
    let (sky, horizon, distant, near, floor, light) = if night {
        ("23366d", "ed93a3", "645d8d", "343b62", "303747", "b3c9ff")
    } else {
        ("6aace0", "fff0cf", "b1c6d3", "748da4", "61584f", "fff4cf")
    };
    let (led, icon) = match ci {
        Some(true) => ("65f4bb", "M-3 0l2 2 4-4"),
        Some(false) => ("fe8494", "M-2-2l4 4m0-4-4 4"),
        None => ("a2b3c9", "M-2 0h4"),
    };

    let mut city = String::new();
    for (layer, color) in [distant, near].into_iter().enumerate() {
        let mut x = 0;
        while x < w {
            let seed = (x + 17 + layer as i32 * 25) * 157;
            let width = 8 + seed % 15;
            let y = 16 + layer as i32 * 16 + seed % 21;
            write!(
                city,
                r##"<path fill="#{color}" d="M{x} 67V{y}h{width}V67"/>
                <path fill="#162844" opacity=".23" d="M{x} 67V{y}h5V67"/>"##
            )
            .unwrap();
            if layer == 1 {
                for col in (x + 2..x + width - 1).step_by(4) {
                    for row in (y + 3..66).step_by(5) {
                        if (col * row + row + seed) % 7 < 2 {
                            write!(city, r##"<path stroke="#{light}" stroke-width="1.5" opacity=".66" d="M{col} {row}v2"/>"##).unwrap();
                        }
                    }
                }
            }
            x += width;
        }
    }

    // Window mullions and their pools of reflected light on the oak floor.
    let mut architecture = String::new();
    for x in (0..w).step_by(49) {
        let skew = (x - mid) / 4;
        write!(
            architecture,
            r##"
            <path d="M{x} 0v67" stroke="#1b2332" stroke-width="3"/>"##
        )
        .unwrap();
        if x > 40 && (x + 24 - mid).abs() > 68 && x < w - 80 {
            write!(
                architecture,
                r##"
                <path d="M{x} 70h45l{skew} 130h-54z" fill="url(#reflection)"/>"##
            )
            .unwrap();
        }
    }
    for i in -13..=13 {
        let x = mid + i * 58;
        let dx = i * h / 6;
        write!(
            architecture,
            r##"<path d="M{x} 70l{dx} {h}" stroke="#171725" opacity=".17" stroke-width=".6"/>"##
        )
        .unwrap();
    }
    let mut y = 72;
    let mut pitch = 8;
    while y < h {
        write!(
            architecture,
            r##"<path d="M0 {y}h{w}" stroke="#1a1924" opacity=".23" stroke-width=".6"/>"##
        )
        .unwrap();
        y += pitch;
        pitch += 2;
    }
    let svg = include_str!("office.svg")
        .replace("$width", &w.to_string())
        .replace("$height", &h.to_string())
        .replace("$center", &mid.to_string())
        .replace("$right", &(w - 90).to_string())
        .replace("$sky", sky)
        .replace("$horizon", horizon)
        .replace("$light", light)
        .replace("$floor", floor)
        .replace("$led", led)
        .replace("$icon", icon)
        .replace("$city", &city)
        .replace("$architecture", &architecture);
    rasterize(&svg)
}

pub(super) fn chair(c: &mut Canvas, x: i32, y: i32) {
    c.sprite(x - 64, y - 34, include_str!("chair.svg"));
}

pub(super) fn desk(c: &mut Canvas, x: i32, y: i32, kind: usize, tick: u64, active: bool) {
    c.sprite(x - 56, y - 30, include_str!("desk.svg"));
    if active {
        c.sprite(x - 47, y - 25, include_str!("screen.svg"));
        c.rect(
            x - 41,
            y - 13,
            2 + (tick % 12) as i32,
            1,
            super::COLORS[kind],
        );
    }
    if kind.is_multiple_of(2) {
        c.sprite(x + 25, y - 20, include_str!("cup.svg"));
    } else {
        c.sprite(x + 24, y - 25, include_str!("succulent.svg"));
    }
}
