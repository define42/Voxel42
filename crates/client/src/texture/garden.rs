//! Cutout art for the garden and toolbar. Each row has an upright view,
//! a canopy seen from above and a second upright view for extra depth.
use super::{Mask, SIZE};
use voxel42_world::Block;

const FLOWER: Mask = [
    b".......YY.......",
    b"....YY.YY.YY....",
    b"....YOOYYOOY....",
    b".....OOFFOO.....",
    b"...YYOFaaFOYY...",
    b"...YOOrarrOOY...",
    b".....OrrarO.....",
    b"....OOrOOrOO....",
    b".......vd....LL.",
    b"..LL...vd..LLgg.",
    b"..ggLL.vd.Lggd..",
    b"...vgLLvd.gd....",
    b"....dvgvdd......",
    b".gg...dvd..ggLL.",
    b"..vgg..vd.vgvv..",
    b"....vvdvdvv.....",
];

const MUSHROOM: Mask = [
    b"......ROOO......",
    b"....ORFFFFRR....",
    b"...OORRFFRRRR...",
    b"..ROORRRRRRFFR..",
    b"..RFRRRRFRRFFa..",
    b".ORFFRRRFRRaaaa.",
    b".RRRRRaRaaRaaFa.",
    b"aaaararaaraaarrr",
    b".EeEeeEEEEeeEee.",
    b"...eeeEFFeeet...",
    b"......EFFE......",
    b"......FFFe......",
    b".....EFFFEe.....",
    b"..g..EFFFee..g..",
    b"..vggeEEeeggv...",
    b"....vveetvvv....",
];

const BUSH: Mask = [
    b".......LL.......",
    b"....Lg.ggvLL....",
    b"..LLggvvgLLgvgg.",
    b".gggvvLLvvvgvgv.",
    b"..vvvFggvggFRvv.",
    b".LLvFRRvgvRRRdgL",
    b"ggvvrRavvgvarvgg",
    b"vvdgvvgLgvvgvvv.",
    b".vLLgvvgvddvgvgv",
    b".gvggvvdFRvgvggv",
    b"dvvgvdvRRRvvFRvd",
    b".vFRvvvaarvgRav.",
    b".vRavddvvddvvd..",
    b"..vdddvtetdvd...",
    b".....vttttv.....",
    b".......tt.......",
];

const WHEAT: Mask = [
    b".......Y........",
    b"......Y.Y...Y...",
    b"....Y.YOY..YY...",
    b".Y....OYO.Y.O...",
    b".YY...YOY.YOY.Y.",
    b".YOY...O..OYO.Y.",
    b"..YOY..Y...OY.YY",
    b"..OYO..Y...O.YOY",
    b"Y..YO.LY.Y.Y.OYO",
    b".O..O.LY.YYY.O..",
    b".YO.Y.YO.YO.Y..L",
    b"..O.YLYO.O..Y.Lg",
    b"...OOLYO.O.YOgg.",
    b"..L.OOYOLOYggv..",
    b"...ggOLYggvv....",
    b".....vgYgvv.....",
];

const LONG_GRASS: Mask = [
    b"........L.......",
    b"........Ll..L...",
    b"..L.....lg.Ll...",
    b"..Ll...Llg.lg...",
    b"...Ll..lgv.lg...",
    b"L..lg..lgvlgv.LL",
    b"lL..lg.lgvlg.Ll.",
    b".lg.lg.lgvgv.lg.",
    b".lgv.lglgvgvlgv.",
    b"..gv.glLlgvglg.L",
    b"L.lgv.glggvvgLl.",
    b".Llgvvgllgvlggv.",
    b"..ggvvgllglggv..",
    b"...vggvglggvv...",
    b"....vvggvgvd....",
    b".....vdvvvd.....",
];

const SHOOT: Mask = [
    b"...........LLgg.",
    b".........LLLggg.",
    b".........LLgggv.",
    b"........LLggvv..",
    b"........ggvvv...",
    b".LLggg..ggv.....",
    b".gLLggg.gd......",
    b"..ggLggvgd......",
    b"...vvvgggd......",
    b".....vvggd......",
    b".......vgd......",
    b".......vgd......",
    b".......vgd......",
    b".......vgd......",
    b".......vdd......",
    b".......vd.......",
];

// A button mushroom, tightly closed bud, green berries or young grain
// keeps the species recognizable before it is ready to pick.
fn upright(kind: Block, stage: u8, x: usize, y: usize) -> u8 {
    if stage == 0 && !matches!(kind, Block::MUSHROOM | Block::LONG_GRASS) {
        return SHOOT[y][x];
    }
    let mask = match kind {
        Block::FLOWER => FLOWER,
        Block::MUSHROOM => MUSHROOM,
        Block::BUSH => BUSH,
        Block::CROP => WHEAT,
        Block::LONG_GRASS => LONG_GRASS,
        _ => unreachable!(),
    };
    let p = mask[y][x];
    if stage == 3 {
        return p;
    }
    match kind {
        Block::LONG_GRASS if x.abs_diff(7) > 2 + 2 * usize::from(stage) => b'.',
        Block::LONG_GRASS if stage < 2 && p == b'L' => b'l',
        Block::FLOWER if y < 8 => {
            if x.abs_diff(7) + y.abs_diff(4) < 5 {
                if stage == 2 && y < 5 { b'O' } else { b'g' }
            } else {
                b'.'
            }
        }
        Block::MUSHROOM if y < 8 && p != b'.' => match stage {
            0 | 1 => b'E',
            _ => b'a',
        },
        Block::BUSH if matches!(p, b'R' | b'F' | b'a' | b'r') => {
            if stage == 1 {
                b'v'
            } else {
                b'L'
            }
        }
        Block::CROP if p == b'Y' => {
            if stage == 1 {
                b'g'
            } else {
                b'L'
            }
        }
        Block::CROP if p == b'O' => {
            if stage == 1 {
                b'v'
            } else {
                b'g'
            }
        }
        _ => p,
    }
}

fn canopy(kind: Block, stage: u8, x: usize, y: usize) -> u8 {
    let (a, b) = (x.abs_diff(7), y.abs_diff(7));
    let r = a.max(b) + a.min(b) / 2;
    let fleck = (x * 7 + y * 13 + x * y) % 17;
    match kind {
        Block::FLOWER if stage == 3 => match (a, b) {
            _ if r < 2 => b'a',
            _ if r < 3 => b'F',
            _ if r < 8 && (a.min(b) < 2 || a.abs_diff(b) < 3) => {
                if r < 6 {
                    b'O'
                } else {
                    b'Y'
                }
            }
            _ => b'.',
        },
        Block::MUSHROOM => match r {
            7.. => b'.',
            _ if stage < 2 => b'F',
            _ if stage == 2 => b'R',
            _ if (a == 2 && b == 3) || fleck == 0 => b'F',
            0..=3 => b'R',
            _ => b'a',
        },
        Block::CROP if stage > 0 => {
            // Clusters where the ears meet the overhead slice.
            let d = a.min(a.abs_diff(4)) + b.min(b.abs_diff(4));
            if a.min(b) >= 2 || d > 2 {
                b'.'
            } else if stage < 3 {
                b'L'
            } else if d == 2 {
                b'O'
            } else {
                b'Y'
            }
        }
        Block::LONG_GRASS => match r {
            0..=2 => b'v',
            3..=7 if a.min(b) < 1 || a.abs_diff(b) < 2 => {
                if r > 5 {
                    b'L'
                } else {
                    b'g'
                }
            }
            _ => b'.',
        },
        Block::BUSH if stage >= 1 => match r {
            8.. => b'.',
            _ if stage == 3 && fleck < 2 => b'R',
            _ => b"ggvgLgvLvvg"[fleck % 11],
        },
        _ => match (a, b) {
            _ if r < 7 && (a.min(b) < 2 || a.abs_diff(b) < 2) => {
                if fleck < 8 {
                    b'g'
                } else {
                    b'L'
                }
            }
            _ => b'.',
        },
    }
}

pub(super) fn pixel(block: Block, column: usize, x: usize, y: usize) -> [u8; 4] {
    let kind = block.kind();
    let stage = block.state();
    let code = match column {
        0 => upright(kind, stage, x, y),
        1 => canopy(kind, stage, x, y),
        _ => upright(kind, stage, SIZE - 1 - x, y),
    };
    let color: u32 = match code {
        b'.' => return [0; 4],
        b'd' => 0x12464c,
        b'v' => 0x177153,
        b'g' => 0x50ac53,
        b'l' => 0x88cc42,
        b'L' => 0xb9e766,
        b'Y' => 0xffe569,
        b'O' => 0xff9931,
        b'F' => 0xfff3c9,
        b'E' => 0xeec98c,
        b'e' => 0xba7954,
        b't' => 0x704350,
        b'r' => 0x841d40,
        b'a' => 0xc32e44,
        b'R' => 0xff5040,
        _ => unreachable!(),
    };
    let [_, r, g, b] = color.to_be_bytes();
    [r, g, b, 255]
}
