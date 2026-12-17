use super::Canvas;

const INK: u32 = 0x111226;
const STEEL: u32 = 0x515778;
const MINT: u32 = 0x69f3bf;
const GOLD: u32 = 0xffc46a;
const CYAN: u32 = 0x71dafa;

pub(super) fn room(c: &mut Canvas, w: i32, h: i32, tick: u64, night: bool, ci: Option<bool>) {
    let mid = w / 2;
    // Stagger the floorboards, keeping the contrast low behind labels.
    c.rect(0, 0, w, h, 0x19192e);
    for row in 0..(h / 14) {
        let y = 68 + row * 14;
        for i in 0..=(w / 64 + 1) {
            let x = 64 * i - (row * 23 % 64);
            let wood = [0x222239, 0x212137, 0x23233b, 0x24243c][((i + row * 3) % 4) as usize];
            c.rect(x, y, 63, 13, wood);
            c.rect(x, y, 63, 1, 0x2a2a43);
            c.rect(x + (i * 7 + row * 3) % 40, y + 7, 12, 1, 0x25253e);
        }
    }
    for (y, height, color) in [
        (0, 64, 0x323054),
        (0, 3, 0x191932),
        (3, 2, 0x514b76),
        (58, 2, 0x494163),
        (60, 6, 0x211e39),
        (66, 3, 0x15152b),
    ] {
        c.rect(0, y, w, height, color);
    }
    for x in (4..w).step_by(24) {
        c.rect(x, 5, 1, 53, 0x2a294b);
        c.rect(x + 1, 5, 1, 53, 0x393659);
    }
    skyline(c, 85, mid - 157, night, 1);
    skyline(c, mid + 72, w - mid - 170, night, 4);
    for x in [mid - 56, mid + 56] {
        for i in 0..9 {
            c.rect(
                x - 5 - i,
                17 + i * 4,
                11 + i * 2,
                4,
                [
                    0xa76c62, 0x895960, 0x724e60, 0x59415d, 0x4f3d5a, 0x46375a, 0x403558, 0x3c3456,
                    0x383256,
                ][i as usize],
            );
        }
        c.rect(x, 0, 1, 13, INK);
        c.rect(x - 2, 11, 5, 3, INK);
        c.rect(x - 5, 13, 11, 3, 0x22213b);
        c.rect(x - 7, 16, 15, 2, 0xd78d64);
        c.rect(x - 5, 18, 11, 2, 0xffdb89);
        c.rect(x - 2, 19, 5, 2, 0xfff0b5);
    }
    pipeline(c, mid, ci);
    server(c, 12, tick);
    plant(c, 65, 69);
    plant(c, w - 84, 69);
    coffee(c, w - 52, tick);
}

fn skyline(c: &mut Canvas, x: i32, width: i32, night: bool, seed: i32) {
    c.rect(x - 4, 9, width + 8, 44, INK);
    let sky = if night {
        [0x232552, 0x373772, 0x544985, 0x75588d, 0xa3709c]
    } else {
        [0x547cc6, 0x6596da, 0x87b8ed, 0xe3b3cb, 0xffcdac]
    };
    for (i, color) in sky.into_iter().enumerate() {
        c.rect(x, 12 + 7 * i as i32, width, 7, color);
    }
    if night {
        for i in 0..width / 7 {
            c.pixel(
                x + (37 * i + seed * 3) % width,
                14 + (i * i + seed * 2) % 12,
                0xffddb5,
            );
        }
    }
    let sun = x + width * seed / 5;
    c.rect(sun - 3, 16, 7, 9, 0xffedae);
    c.rect(sun - 4, 17, 9, 7, 0xffedae);
    if night {
        c.rect(sun - 1, 15, 6, 6, sky[0]);
        c.rect(sun, 19, 5, 3, sky[1]);
    }
    for layer in 0..2 {
        for i in 0..=(width / 9) {
            let left = x + i * 9;
            let size = (width - i * 9).min(9);
            let k = i * 17 + seed * 11 + layer * 7;
            let top = 24 + layer * 9 + (k * k + 7 * i) % 12;
            let shade = if layer == 0 { 0x444374 } else { 0x26294c };
            c.rect(left, top, size, 47 - top, shade);
            if size > 4 && k % 3 == 0 {
                c.rect(left + 3, top - 5, 1, 5, shade);
                c.pixel(left + 3, top - 5, 0xff909e);
            }
            for j in (top + 2..46).step_by(4) {
                for col in (1..size - 1).step_by(3) {
                    if (col * k + j) % 5 < 2 {
                        c.rect(
                            left + col,
                            j,
                            2,
                            1,
                            if k % 2 == 0 { 0xffbd8c } else { 0x958fea },
                        );
                    }
                }
            }
        }
    }
    for i in 1..=(width / 36) {
        c.rect(x + i * width / (1 + width / 36), 12, 3, 35, INK);
    }
    c.rect(x - 6, 50, width + 12, 2, 0x72658c);
    c.rect(x - 6, 52, width + 12, 2, 0x25223e);
}

fn pipeline(c: &mut Canvas, x: i32, ci: Option<bool>) {
    c.rect(x - 44, 13, 88, 40, 0x24223e);
    c.rect(x - 43, 12, 86, 38, STEEL);
    c.rect(x - 42, 13, 84, 36, INK);
    c.rect(x - 39, 16, 78, 29, 0x172339);
    let led = match ci {
        Some(true) => MINT,
        Some(false) => 0xff778a,
        None => 0x8991ad,
    };
    // CI lettering and build stages
    for dy in [0, 8] {
        c.rect(x - 34, 25 + dy, 6, 2, CYAN);
        c.rect(x - 26, 25 + dy, 6, 2, CYAN);
    }
    c.rect(x - 36, 27, 2, 6, CYAN);
    c.rect(x - 24, 27, 2, 6, CYAN);
    c.rect(x - 16, 20, 1, 21, 0x324463);
    c.rect(x - 7, 29, 35, 2, 0x485676);
    for dx in [-7, 10, 27] {
        let xx = x + dx;
        c.rect(xx - 4, 24, 8, 12, led);
        c.rect(xx - 6, 26, 12, 8, led);
        c.rect(xx - 4, 26, 8, 8, 0x172339);
        match ci {
            Some(true) => {
                for (i, j) in [(-3, 0), (-2, 1), (-1, 2), (0, 1), (1, 0), (2, -1), (3, -2)] {
                    c.pixel(xx + i, 29 + j, led);
                }
            }
            Some(false) => {
                for i in -2..=2 {
                    c.pixel(xx + i, 30 + i, led);
                    c.pixel(xx + i, 30 - i, led);
                }
            }
            None => c.rect(xx - 2, 29, 4, 2, led),
        }
    }
    c.rect(x + 33, 46, 4, 1, led);
}

fn server(c: &mut Canvas, x: i32, tick: u64) {
    c.rect(x - 4, 67, 44, 5, INK);
    c.rect(x, 11, 36, 58, INK);
    c.rect(x + 1, 12, 34, 2, 0x75799c);
    c.rect(x + 1, 14, 34, 52, STEEL);
    for i in 0..6 {
        let y = 16 + i * 8;
        c.rect(x + 3, y, 30, 7, INK);
        c.rect(x + 4, y + 1, 28, 5, 0x282e48);
        for j in 0..6 {
            c.rect(x + 6 + 2 * j, y + 2, 1, 3, INK);
        }
        for j in 0..3 {
            let on = (tick / 2 + (i * 5 + j * 3) as u64) % 7 < 4;
            c.rect(
                x + 20 + 4 * j,
                y + 2,
                2,
                2,
                if on {
                    [CYAN, MINT, GOLD][j as usize]
                } else {
                    STEEL
                },
            );
        }
    }
}

fn plant(c: &mut Canvas, x: i32, y: i32) {
    c.rect(x - 10, y - 2, 20, 4, INK);
    c.rect(x - 1, y - 29, 2, 23, 0x398575);
    for (offset, dir, height) in [(0, 1, 29), (-3, -1, 24), (3, 1, 20), (-3, -1, 16)] {
        for i in 0..7 {
            let a = 1 + i.min(6 - i);
            let left = x + offset + dir * i - a;
            c.rect(left, y - height - i, 2 * a, 2, 0x16615d);
            c.rect(
                left,
                y - height - i,
                2 * a,
                1,
                if dir == 1 { 0x3db799 } else { 0x60dd9b },
            );
        }
    }
    c.rect(x - 6, y - 11, 12, 11, 0x9b5372);
    c.rect(x - 5, y - 10, 8, 9, 0xe48379);
    c.rect(x - 8, y - 13, 16, 4, 0xc16471);
    c.rect(x - 8, y - 13, 13, 2, 0xffac89);
}

fn coffee(c: &mut Canvas, x: i32, tick: u64) {
    c.rect(x - 24, 67, 63, 5, INK);
    c.rect(x - 19, 50, 53, 19, INK);
    for i in [x - 17, x + 8] {
        c.rect(i, 53, 23, 14, 0x855062);
        c.rect(i, 53, 23, 2, 0xb86c67);
        c.rect(i + 8, 56, 7, 2, 0xfcc387);
    }
    c.rect(x - 22, 48, 59, 4, 0x713e4e);
    c.rect(x - 22, 47, 59, 2, 0xffb276);
    c.rect(x - 15, 19, 30, 28, INK);
    c.rect(x - 13, 20, 26, 7, 0xd05d58);
    c.rect(x - 13, 20, 26, 2, 0xff9770);
    c.rect(x + 5, 23, 5, 2, MINT);
    c.rect(x - 10, 23, 9, 2, INK);
    c.rect(x - 10, 29, 20, 14, 0x3d3449);
    c.rect(x - 3, 28, 6, 3, 0xa4a3b7);
    c.rect(x - 12, 43, 24, 2, 0x9992a9);
    mug(c, x, 43, tick);
    for i in 0..3 {
        c.rect(x + 19, 43 - i * 5, 10, 4, 0xb4abc3);
        c.rect(x + 18, 42 - i * 5, 12, 2, 0xffe6cd);
    }
}

fn mug(c: &mut Canvas, x: i32, y: i32, tick: u64) {
    c.rect(x + 3, y - 5, 3, 4, 0xe2c9c4);
    c.rect(x + 3, y - 4, 2, 2, 0x614255);
    c.rect(x - 4, y - 6, 8, 6, 0xd3c2c7);
    c.rect(x - 4, y - 6, 6, 5, 0xffefcf);
    c.rect(x - 3, y - 6, 6, 1, 0x713e4e);
    for i in 0..4 {
        let p = (tick / 2 + i) % 4;
        c.pixel(x - 1 + (p / 2) as i32, y - 8 - i as i32, 0xc09eab);
    }
}

pub(super) fn desk(c: &mut Canvas, x: i32, y: i32, kind: usize, tick: u64, active: bool) {
    let light = [
        CYAN, MINT, 0xff89bf, GOLD, 0xffac78, 0xc3a3ff, 0x82b9ff, 0x95ffe9,
    ][kind % 8];
    // Trestle desk with a small drawer unit.
    c.rect(x - 44, y + 10, 88, 6, 0x171628);
    c.rect(x - 42, y + 2, 18, 13, INK);
    c.rect(x - 40, y + 4, 14, 9, 0x73455b);
    for dy in [5, 10] {
        c.rect(x - 40, y + dy, 14, 3, 0xa65f65);
        c.rect(x - 35, y + dy, 4, 1, 0xf4a97b);
    }
    c.rect(x + 36, y + 3, 6, 12, INK);
    c.rect(x + 37, y + 4, 2, 9, STEEL);
    c.rect(x - 48, y - 1, 96, 6, INK);
    c.rect(x - 47, y, 94, 4, 0x8e4d59);
    for i in 0..5 {
        c.rect(x - 43 - i, y - 9 + i * 2, 86 + i * 2, 2, 0xdb895f);
    }
    c.rect(x - 47, y, 94, 1, 0xffc484);
    c.rect(x - 14, y - 6, 32, 6, 0x75405a);
    c.rect(x - 13, y - 6, 25, 5, 0x343451);
    for i in 0..8 {
        for j in 0..2 {
            c.rect(
                x - 12 + 3 * i,
                y - 5 + j * 2,
                2,
                1,
                if active && (tick % 8) as i32 == i {
                    light
                } else {
                    0x9396ae
                },
            );
        }
    }
    c.rect(x + 14, y - 5, 3, 4, 0xe3d2c2);
    // Offset monitor leaves both the face and the typing animation visible.
    let mx = x - 31;
    c.rect(mx - 7, y - 5, 14, 2, 0x453149);
    c.rect(mx - 2, y - 10, 4, 5, STEEL);
    c.rect(mx - 13, y - 25, 26, 18, INK);
    c.rect(mx - 12, y - 24, 24, 1, 0x79799b);
    c.rect(mx - 11, y - 22, 22, 12, 0x162038);
    c.rect(mx + 8, y - 9, 2, 1, if active { MINT } else { STEEL });
    if active {
        for i in 0..5 {
            let len = [7, 11, 5, 12, 9][i as usize];
            let line = if i == 4 { 1 + (tick % 12) as i32 } else { len };
            c.rect(
                mx - 9 + (i % 3) * 2,
                y - 21 + 2 * i,
                line,
                1,
                [light, 0xaba2ff, MINT][i as usize % 3],
            );
        }
    }
    if kind.is_multiple_of(2) {
        mug(c, x + 31, y - 4, tick);
    } else {
        for (i, color) in [0x545e95, 0xb85d72, light].into_iter().enumerate() {
            let left = x + 24 + i as i32;
            let top = y - 7 - i as i32 * 3;
            c.rect(left, top, 14, 3, color);
            c.rect(left + 2, top + 1, 11, 1, 0xffdfb8);
        }
    }
}
