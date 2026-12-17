use super::{Action, Canvas};

pub(super) const NAMES: [&str; 8] = [
    "Felix", "Byte", "Otto", "Mochi", "Quack", "Luna", "Chip", "Boo",
];

const INK: u32 = 0x19172c;
const MILK: u32 = 0xfff5dc;
const MINT: u32 = 0x71ffd0;
const GOLD: u32 = 0xffcb58;
const CORAL: u32 = 0xff6782;

// Each scanline goes from the outside of the left ear to the center of the face.
// s = shadow, f = fur, h = highlight, a/d = accessory and its darker edge.
struct Portrait {
    colors: [u32; 5],
    rows: [&'static str; 22],
}

const FACES: [Portrait; 8] = [
    Portrait {
        colors: [0xb74936, 0xff863b, 0xffb856, 0x6fdcff, 0x4156a7],
        rows: [
            "   ###",
            "  #hhf#    ####",
            "  #hfff####aaaa",
            "  #hfssff#ddddd",
            "  #hspksff#hhhh",
            "  #hspkshhhhhff",
            "  #fspfhfffffff",
            "  #ffhfffffffff",
            "  #sfhfffffffff",
            "  ##sffhhhfffff",
            " ##d#ffwwfffffh",
            "#aad#ffffffffff",
            "#ahd#ffkkkfffff",
            "#aad#fw*kkwffff",
            "#aad#wwkkkwwffw",
            "#add#wwkkkwwwww",
            " #dd#wpppwwwwkk",
            "  ##swwwwwwwwwk",
            "   #stwwwwwwkkw",
            "    ##ttwwwwwww",
            "      ##ttttttt",
            "        #######",
        ],
    },
    Portrait {
        colors: [0x22917a, 0x7bdc72, 0xc3fa82, 0x8ddcfe, 0x245480],
        rows: [
            "",
            "",
            "",
            "     #####",
            "    #hhhhh#",
            "   #hhfffff#",
            "  #hhfffffff###",
            "  #hfffffffffhh",
            "  #fffsffffffff",
            "  #ffffffffffff",
            "  #f#######ffff",
            "  ##dwwwwww#fff",
            "  ##wwwkkkw#fff",
            " ##kw*w*kkw####",
            " #f#wwwkkkw#ffk",
            " #f#dwwkkkw#fff",
            " #ff#######ffff",
            " #fsppppffwwkww",
            "  #sffffwwwwwkk",
            "   ##sswwwwwwww",
            "     ##sttttttt",
            "       ########",
        ],
    },
    Portrait {
        colors: [0xad3f88, 0xf777a7, 0xffb4bd, 0xffca61, 0xaf598c],
        rows: [
            "             ##",
            "          ###aa",
            "         #aaaaa",
            "         #adddd",
            "       ####hhhh",
            "     ##hhhhhhff",
            "    #hhhhhfffff",
            "   #hhhffffffff",
            "   #hhfffffffff",
            "  #hhffhhffffff",
            "  #hfffffffffff",
            "  #hfffffffffff",
            "  #ffffkkkfffff",
            "  #ffff*kkfffff",
            "  #ffffkkkfffff",
            "  #ffffkkkfffss",
            "  #fspppffffshh",
            "   #sffffffshff",
            "   #sffffffshkk",
            "  #ffsffffffsff",
            " #fhffssfffffss",
            " #ffhhffssfffff",
        ],
    },
    Portrait {
        colors: [0x9ca5c5, 0xf5ebdf, 0xfffff8, 0x57cfa2, 0x337880],
        rows: [
            "",
            "    #####",
            "   #ddkkk#",
            "  #dkkkkkk#",
            "  #dkddkkk#####",
            "  #kkkk##hhhhhh",
            "  #kk##hhhhhhhh",
            "   ##hhhfffffff",
            "   #hhfffffffff",
            "  #hhffkkkkffff",
            "  #hffkkkkkkfff",
            "  #ffkkkkkkkfff",
            " #hffkkddkkkfff",
            " #hffkk*kkkkfff",
            " #fffkkkkkkffff",
            " #fffkkkkkfffkk",
            " #ffspppkffffff",
            "  #sffffffffffk",
            "   #sffffffffkf",
            "    ##sffffffff",
            "      ##sssssss",
            "        #######",
        ],
    },
    Portrait {
        colors: [0xe89130, 0xffdc50, 0xfff892, 0x55befa, 0x2d5da4],
        rows: [
            "             ##",
            "            #dd",
            "          ####a",
            "        ##aaaaa",
            "       #aaahhaa",
            "      #daaaaaaa",
            "     #ddddddddd",
            "    #f###aaaaaa",
            "   #fhfff######",
            "   #hffffffffff",
            "  #hhffffffffff",
            "  #hfffffffffff",
            "  #ffffkkkfffff",
            "  #ffff*kkfffff",
            "  #ffffkkkff###",
            "  #ffffkkk##ooo",
            "  #ffpppp#ooooo",
            "  #sfffff#sskkk",
            "   #sfffff#oooo",
            "    ##sffff####",
            "      ##ssfffff",
            "        #######",
        ],
    },
    Portrait {
        colors: [0x463979, 0x9384de, 0xc8bcff, 0x44dedb, 0x2c7daa],
        rows: [
            "    ##",
            "   #hh#",
            "   #hff#     ##",
            "  #hfsff#  ##aa",
            "  #hfppff##aadd",
            "  #hfpprff#dshh",
            "  #hfpppffhhffs",
            "  #hfpffhfffffs",
            "  #fhfffffffffs",
            "  #fffsffffffff",
            "  #ffffhhffffff",
            "  #ffffffffffhf",
            "  #ffffkkkfffff",
            "  #ffff*kkfffff",
            "  #ssffkkkfffff",
            " ##ffffkkkffffp",
            "   #ffpppfwwwww",
            " ###sfwwwwwwwkk",
            "   #sswwwwwwkww",
            "  #aa#swwwwwwww",
            "  #dad##swwwwww",
            "   #daad#######",
        ],
    },
    Portrait {
        colors: [0x4470a6, 0x91c4df, 0xe2f8fc, 0x63ffe4, 0x2a415e],
        rows: [
            "             ##",
            "            #oo",
            "            #oo",
            "             ##",
            "              #",
            "    ###########",
            "   #hhhhhhhhhhh",
            "  #hhffffffffff",
            "  #hfssssssssss",
            "  #fs##########",
            " ##f#dddddddddd",
            "#ssf#dkkkkkkkkk",
            "#ffs#dkaaakkkkk",
            "#hfs#dka*akkkkk",
            "#ffs#dkaaakkkkk",
            "#sss#dkaaakkkka",
            " ##f#dkkkkkkaak",
            "  #fs##########",
            "  #ffssssssssss",
            "  #sffffffffffd",
            "   #sssssssssss",
            "    ###########",
        ],
    },
    Portrait {
        colors: [0x8479d8, 0xcac6ff, 0xfbf9ff, 0xffb7e5, 0x9b61a6],
        rows: [
            "",
            "            ###",
            "          ##hhh",
            "        ##hhhhh",
            "       #hhhhhhh",
            "      #hhhhhhhh",
            "     #hhhhhhfff",
            "    #hhhhffffff",
            "    #hhhfffffff",
            "   #hhfffffffff",
            "   #hhfffffffff",
            "   #hffffffffff",
            "   #hffkkkfffff",
            "   #fff*kkfffff",
            "   #fffkkkfffff",
            "   #fffkkkffkkk",
            "   #fppppfffkwk",
            "   #fffffffffka",
            "   #fffffffffkk",
            "  #hfffffffffff",
            "  #hffffffffffd",
            "  #ffffffffffda",
        ],
    },
];

pub(super) fn draw(
    c: &mut Canvas,
    x: i32,
    y: i32,
    kind: usize,
    action: Action,
    tick: u64,
    walking: bool,
) {
    let kind = kind % NAMES.len();
    let face = &FACES[kind];
    let [shade, fur, light, accent, dark] = face.colors;
    let frame = (tick as i32 & 255) + kind as i32 * 3;
    let wave = [0, 1, 2, 1][(frame / 2 % 4) as usize];
    let lift = if walking {
        frame % 2
    } else if kind == 7 {
        2 - wave
    } else if matches!(action, Action::Write | Action::Run) {
        frame / 2 % 2
    } else {
        wave / 2
    };
    let top = y - 32 - lift;
    let blink = frame % 33 == 13;
    for side in [-1, 1] {
        let offset = if side == 1 { 0 } else { -1 };
        let stride = if walking && (frame % 4 - 1) * side > 0 {
            2
        } else {
            0
        };
        let foot = x + side * 5 - 3;
        c.rect(foot, y - 6 - stride - lift, 6, 6 + lift, INK);
        c.rect(
            foot + 1,
            y - 4 - stride - lift,
            4,
            3,
            if kind == 4 { 0xff8138 } else { shade },
        );
        for (row, line) in face.rows.iter().enumerate() {
            for (col, mark) in line.bytes().enumerate() {
                let color = match mark {
                    b'#' | b'k' => INK,
                    b'f' => fur,
                    b's' => shade,
                    b'h' => light,
                    b'd' => dark,
                    b'a' => accent,
                    b'o' => 0xff8138,
                    b'w' => MILK,
                    b't' => 0xf3c9a8,
                    b'p' => 0xff9297,
                    b'r' => 0xdd7199,
                    b'*' => 0xffffff,
                    _ => continue,
                };
                c.pixel(
                    x + offset + side * (14 - col as i32),
                    top + row as i32,
                    color,
                );
            }
        }
        if blink && kind != 3 {
            let eye = x + offset + side * 6 - 1;
            c.rect(
                eye,
                top + 12,
                3,
                4,
                match kind {
                    1 => MILK,
                    6 => INK,
                    _ => fur,
                },
            );
            c.rect(eye, top + 14, 3, 1, if kind == 6 { MINT } else { INK });
        }
    }

    // Jackets, collars and tentacles.
    let jacket = if matches!(kind, 2 | 7) { fur } else { accent };
    c.rect(x - 9, top + 22, 18, 7, INK);
    c.rect(x - 8, top + 22, 16, 6, dark);
    c.rect(x - 7, top + 22, 14, 5, jacket);
    c.rect(x - 2, top + 22, 4, 2, MILK);
    if matches!(kind, 2 | 7) {
        for i in 0..5 {
            let left = x - 12 + 5 * i;
            let height = 6 + (frame / 2 + i) % 3;
            c.rect(left, top + 23, 5, height, INK);
            c.rect(left + 1, top + 23, 3, height - 1, shade);
            c.rect(left + 1, top + 23, 3, height - 2, fur);
        }
    }
    for side in [-1, 1] {
        let up = if walking {
            2 - side * (frame % 3 - 1)
        } else {
            match action {
                Action::Wait if side == 1 => 8 + wave,
                Action::Spawn => 5 + wave,
                Action::Write => 2 + side * (frame % 3 - 1),
                Action::Error => 4,
                Action::Idle | Action::Done if side == 1 => 3 + wave,
                _ => 1,
            }
        };
        let arm = x + side * 10 - 3;
        c.rect(arm, top + 21 - up, 6, 6 + up, INK);
        c.rect(arm + 1, top + 22 - up, 4, 4 + up, shade);
        c.rect(arm + 1, top + 22 - up, 4, 3, light);
    }
    if walking {
        return;
    }
    let h = top - 8;
    match action {
        Action::Wait => {
            c.rect(x + 11, h - wave, 3, 5, GOLD);
            c.rect(x + 11, h + 6 - wave, 3, 2, GOLD);
        }
        Action::Think => {
            for i in 0..3 {
                c.rect(
                    x + 3 + i * 4,
                    h + 2 - i32::from(frame / 2 % 3 == i),
                    2,
                    2,
                    MILK,
                );
            }
        }
        Action::Read => {
            c.rect(x - 9, top + 18, 18, 9, INK);
            for left in [x - 8, x + 1] {
                c.rect(left, top + 19, 7, 7, MILK);
                for i in 0..3 {
                    c.rect(
                        left + 1,
                        top + 20 + i * 2,
                        5,
                        1,
                        if i == frame / 2 % 3 { CORAL } else { 0x9ca5c5 },
                    );
                }
            }
        }
        Action::Run => {
            for i in 0..5_i32 {
                c.rect(x - 3 - (2 - i).abs(), h + i, 2, 1, MINT);
            }
            if frame % 8 < 5 {
                c.rect(x, h + 4, 5, 1, MINT);
            }
        }
        Action::Test => {
            for i in 0..5 {
                c.rect(
                    x - 7 + i * 3,
                    h + 3,
                    2,
                    3,
                    if i <= frame / 2 % 5 { MINT } else { 0x435477 },
                );
            }
        }
        Action::Error => {
            for i in 0..3 {
                let stage = (i * 3 + frame) % 8;
                c.rect(
                    x + 7 + stage / 2,
                    top - stage,
                    3 + stage / 3,
                    3,
                    if i == 0 { CORAL } else { 0xa39baa },
                );
            }
        }
        Action::Spawn => {
            c.rect(x - 1, h + 3, 2, 4, MINT);
            c.rect(x - 6, h + 2, 12, 1, MINT);
            for side in [-1, 1] {
                c.rect(x + side * 6 - 2, h - wave, 4, 4, MILK);
            }
        }
        Action::Done => {
            for i in 0..6 {
                c.rect(
                    x - 13 + 5 * i,
                    h + (frame + i * 5) % 7,
                    2,
                    2,
                    [MINT, GOLD, CORAL][i as usize % 3],
                );
            }
        }
        Action::Idle | Action::Write => {}
    }
    if matches!(action, Action::Idle | Action::Done) {
        c.rect(x + 11, top + 18 - wave, 5, 4, MILK);
        c.rect(x + 12, top + 19 - wave, 3, 2, INK);
        c.rect(x + 6, top + 17 - wave, 7, 6, MILK);
        c.rect(x + 7, top + 17 - wave, 5, 1, 0x904635);
        c.rect(x + 9 + wave, top + 13 - wave, 1, 3, MILK);
    }
}
