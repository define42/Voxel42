//! Creature pigments, emissive veins and surface relief. Bake once at startup
//! so an articulated jaw costs no extra noise evaluations while it moves.
use super::WIDTH;
use glam::{Vec2, Vec3, vec2, vec3};

pub const MIRE: u32 = 1;
pub const BILE: u32 = 2;
pub const BASALT: u32 = 3;
pub const OXIDE: u32 = 4;
pub const CHITIN: u32 = 5;
pub const WEB: u32 = 6;
pub const FLESH: u32 = 7;
pub const HORN: u32 = 8;
pub const FANG: u32 = 9;
const SKINS: u32 = FANG;

// The color pages are 48×48. Each also has a normal/roughness page and
// space for a 12×12 and 3×3 filtered copy to tame shimmer at a distance.
const SMALL: usize = WIDTH / 4;
const HEIGHT: usize = 2 * WIDTH + SMALL;

fn rgb(value: u32) -> Vec3 {
    let [_, r, g, b] = value.to_be_bytes();
    vec3(r.into(), g.into(), b.into())
}

fn noise(p: Vec2) -> f32 {
    let x = p.x.floor() as i32 as u32;
    let y = p.y.floor() as i32 as u32;
    let n = x.wrapping_mul(0x61c88647) ^ y.wrapping_mul(0x7f4a7c15);
    let n = (n ^ (n >> 15)).wrapping_mul(0x85ebca6b);
    (n >> 16) as f32 / 65535.
}

// Distance from the center, distance to a seam and a pigment per cell.
fn scales(p: Vec2) -> (f32, f32, f32) {
    let (mut closest, mut next, mut tint) = (4., 4_f32, 0.);
    for y in -1..=1 {
        for x in -1..=1 {
            let at = p.floor() + vec2(x as f32, y as f32);
            let d = at + 0.15 + 0.7 * vec2(noise(at), noise(at + 93.)) - p;
            let r = d.length_squared();
            if r < closest {
                (next, closest, tint) = (closest, r, noise(at + 31.));
            } else {
                next = next.min(r);
            }
        }
    }
    (closest.sqrt(), next.sqrt() - closest.sqrt(), tint)
}

// Albedo in byte space, glow, height, perceptual roughness.
fn texel(kind: u32, p: Vec2) -> (Vec3, f32, f32, f32) {
    let uv = p / WIDTH as f32;
    let v = uv.y;
    let grain = noise(p) - 0.5;
    let patch = noise(p / 3.) - 0.5;
    let grit = 0.12 * grain + 0.14 * patch;
    let wav = (uv.x * 17. + (v * 8.).sin()).sin();
    match kind {
        MIRE | BILE => {
            let (r, gap, seed) = scales(p * vec2(0.135, 0.18));
            let h = (1. - 1.65 * r).max(0.);
            let mut spot = 0.;
            let mut color = if kind == MIRE {
                rgb(0x0c3640).lerp(rgb(0x73c350), 0.34 + seed * 0.4 + h * 0.28 - v * 0.22)
            } else {
                rgb(0x754a21).lerp(rgb(0xe4c455), 0.28 + seed * 0.27 + h * 0.39)
            };
            // A few raised venom glands break up the scale pattern.
            if seed > 0.81 && r < 0.30 {
                color = if r < 0.2 {
                    rgb(0xe9fa42)
                } else {
                    rgb(0x152815)
                };
                spot = (h - 0.64).max(0.) * 1.8;
            }
            let ridge = (gap * 6.).min(1.);
            (
                color * (0.72 + 0.34 * ridge + grit),
                spot,
                h + spot + 0.25 * ridge,
                0.35 - h * 0.08,
            )
        }
        BASALT | OXIDE => {
            let (_, gap, seed) = scales((p + patch * 1.65) * vec2(0.073, 0.094));
            let h = (gap * 3.8).min(1.);
            let coal = kind == BASALT;
            let (a, b) = if coal {
                (0x160f22, 0x635468)
            } else {
                (0x471321, 0xe44521)
            };
            let stone = rgb(a).lerp(rgb(b), seed * 0.43 + h * 0.36 + grit);
            // Branching fissures cool to black between pockets of magma.
            let heat = ((0.09 - gap) * 13.).clamp(0., 1.) * (0.5 + 0.6 * seed - v * 0.24);
            let lava = rgb(0xc51706).lerp(rgb(0xffc634), heat);
            let amount = if coal { heat } else { heat * 0.31 };
            (
                stone.lerp(lava, (amount * 2.8).min(1.)),
                amount,
                h + grit,
                0.57 + grit,
            )
        }
        CHITIN => {
            // Staggered rows of overlapping, ridged violet scutes.
            let x = (p.x + 5. * (p.y / 8.).floor()) / 10.;
            let dx = (x.fract() - 0.5).abs() * 2.;
            let y = (p.y + dx * dx * 3.5) / 8.;
            let h = (1. - dx * 0.6) * y.fract();
            let shade = (0.18 + h * 0.8 + grit - 0.25 * v).max(0.);
            (rgb(0x170e33).lerp(rgb(0xb767e4), shade), 0., h, 0.36 + grit)
        }
        WEB => {
            // Wing fingers fan out from the wrist at UV (1, 0).
            let d = vec2(1. - uv.x, v);
            let r = d.length();
            let angle = d.x.atan2(d.y);
            let vein = angle * 20. + 0.45 * (r * 16.).sin() + 0.22 * patch;
            let fork = (r * 20. + 33. * angle + 0.15 * wav).sin();
            let fold = vein.sin();
            let pulse = ((fold - 0.91) * 12.).clamp(0., 1.) * (1. - 0.63 * v);
            let web = rgb(0x31104b).lerp(rgb(0xd33697), 0.24 + 0.44 * v + 0.13 * fork + grit);
            let color = web.lerp(rgb(0x96a3ff), pulse);
            (color, pulse * 0.85, fold * 0.42 + pulse + 0.23 * fork, 0.44)
        }
        FLESH => {
            let fibre = (p.x * 1.12 + wav * 1.4 + v * 4.).sin();
            let h = (0.43 + fibre * 0.32 + grit + 0.17 * wav).max(0.);
            (rgb(0x390518).lerp(rgb(0xe72437), h), 0., h, 0.27)
        }
        HORN | FANG => {
            // A limb points up in part space, putting the tip at v=0.
            let horn = kind == HORN;
            let line = (p.y * 1.26 + 0.96 * wav).sin();
            let streak = noise(vec2(p.x, (p.y + 2. * wav) / 15.));
            let stain = if horn { v * v * 0.88 } else { v * v * 0.34 };
            let h = 0.45 * streak + if horn { 0.21 * line } else { 0. };
            let mut bone = rgb(0xfff2cc).lerp(rgb(0x763221), stain);
            if !horn && v < 0.15 + streak * 0.22 + 0.08 * wav {
                bone = rgb(0x9f0814).lerp(rgb(0x370011), streak);
            }
            (bone * (0.9 + grit * 0.5 + h * 0.24), 0., h, 0.42)
        }
        _ => unreachable!(),
    }
}

pub fn append(image: &mut Vec<u8>) {
    // Count backwards from the end of the texture, independent of how many
    // terrain rows precede the skins. See creature_surface in voxel.wgsl.
    for kind in (1..=SKINS).rev() {
        let start = image.len();
        image.resize(start + WIDTH * HEIGHT * 4, 0);
        let pixels = image[start..].as_chunks_mut::<4>().0;
        let mut height = [0.; WIDTH * WIDTH];
        let normal = WIDTH * WIDTH;
        for (i, h) in height.iter_mut().enumerate() {
            let p = vec2((i % WIDTH) as f32, (i / WIDTH) as f32) + 0.5;
            let (color, glow, relief, rough) = texel(kind, p);
            pixels[i] = color
                .extend(glow * 255.)
                .round()
                .to_array()
                .map(|x| x as u8);
            *h = relief;
            pixels[normal + i][2] = (rough * 255.) as u8;
            // Tapered, torn cuts lie in the same UV space as the hide.
            // A healthy creature ignores this channel entirely.
            if matches!(kind, MIRE | OXIDE | BASALT | CHITIN | WEB) {
                let uv = p / WIDTH as f32;
                let tear = uv.x + uv.y * 0.55 + 0.054 * noise(p / 3.);
                let taper = (uv.y - 0.47).abs() * 0.15;
                let edge = (tear - 0.68).abs().min((tear - 0.83).abs() + 0.02);
                pixels[normal + i][3] = (255. * (1. - (edge + taper) * 11.5)) as u8;
            }
        }
        for y in 0..WIDTH {
            for x in 0..WIDTH {
                let i = y * WIDTH + x;
                let slope =
                    |step: usize| (128. + 112. * (height[i + step] - height[i - step])) as u8;
                let data = &mut pixels[normal + i];
                data[0] = if (1..WIDTH - 1).contains(&x) {
                    slope(1)
                } else {
                    128
                };
                data[1] = if (1..WIDTH - 1).contains(&y) {
                    slope(WIDTH)
                } else {
                    128
                };
            }
        }
        // Average blocks of four by four, then four by four again.
        let small = 2 * normal;
        for (from, to, side) in [(0, small, SMALL), (small, small + SMALL, SMALL / 4)] {
            for y in 0..side {
                for x in 0..side {
                    let mut sum = [0u16; 4];
                    for j in 0..4 {
                        for i in 0..4 {
                            let pixel = pixels[from + (4 * y + j) * WIDTH + 4 * x + i];
                            for (s, c) in sum.iter_mut().zip(pixel) {
                                *s += u16::from(c);
                            }
                        }
                    }
                    pixels[to + y * WIDTH + x] = sum.map(|v| ((v + 8) / 16) as u8);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creature_maps_follow_terrain_and_have_filtered_color_and_relief() {
        let terrain = super::super::surface_atlas();
        let mut detail = terrain.clone();
        append(&mut detail);
        assert!(detail.starts_with(&terrain));
        let stride = WIDTH * HEIGHT * 4;
        assert_eq!(detail.len(), terrain.len() + SKINS as usize * stride);
        assert_eq!((WIDTH, HEIGHT), (48, 108));
        let mut distinct = std::collections::HashSet::new();
        for kind in 1..=SKINS {
            let at = detail.len() - kind as usize * stride;
            let pixels = detail[at..at + stride].as_chunks::<4>().0;
            let (pigment, rest) = pixels.split_at(WIDTH * WIDTH);
            let (surface, filtered) = rest.split_at(WIDTH * WIDTH);
            assert!(distinct.insert(pigment));
            assert!(surface.iter().any(|p| p[0] != 128 && p[1] != 128));
            assert!(surface.iter().all(|p| p[2] > 0));
            assert_eq!(
                pigment.iter().any(|p| p[3] > 0),
                matches!(kind, MIRE | BILE | BASALT | OXIDE | WEB)
            );
            assert_eq!(
                surface.iter().any(|p| p[3] > 0),
                matches!(kind, MIRE | BASALT | OXIDE | CHITIN | WEB)
            );
            for y in 0..SMALL {
                for x in 0..SMALL {
                    assert_ne!(filtered[y * WIDTH + x], [0; 4]);
                    if x < 3 && y < 3 {
                        assert_ne!(filtered[y * WIDTH + SMALL + x], [0; 4]);
                    }
                }
            }
        }
    }
}
