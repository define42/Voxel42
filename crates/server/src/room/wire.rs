//! One little-endian packet per WebSocket message. A server packet consists
//! of a header with the global population, then records up to the frame end.
use super::{Action, Edit, Kind};
use glam::{I64Vec2, I64Vec3};
use voxel42_world::{
    combat::{Fighter, Monster},
    in_bounds,
    player::Position,
};

// Version 19 uses all 48 shape codes. An older client would silently drop
// unknown pieces and disagree with the server on collisions and picking.
const VERSION: u8 = 19;
const MIN_RADIUS: u8 = 2;
pub const MAX_RADIUS: u8 = 8;

#[derive(Clone, Copy, Debug)]
pub struct Hello {
    pub radius: u8,
    pub visit: Option<I64Vec2>,
}

impl Default for Hello {
    fn default() -> Self {
        Self {
            radius: 4,
            visit: None,
        }
    }
}

fn read<const N: usize>(bytes: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = bytes.split_first_chunk()?;
    *bytes = rest;
    Some(*head)
}

fn read_cell(bytes: &mut &[u8]) -> Option<I64Vec3> {
    Some(I64Vec3::new(
        i64::from_le_bytes(read(bytes)?),
        i64::from_le_bytes(read(bytes)?),
        i64::from_le_bytes(read(bytes)?),
    ))
}

pub fn hello(mut bytes: &[u8]) -> Option<Hello> {
    let [1, VERSION, radius @ MIN_RADIUS..=MAX_RADIUS] = read(&mut bytes)? else {
        return None;
    };
    let visit = if bytes.is_empty() {
        None
    } else {
        let x = i64::from_le_bytes(read(&mut bytes)?);
        let z = i64::from_le_bytes(read(&mut bytes)?);
        // Match Game::visit when a URL lies outside the playable world.
        in_bounds(I64Vec3::new(x, 0, z)).then_some(I64Vec2::new(x, z))
    };
    bytes.is_empty().then_some(Hello { radius, visit })
}

/// Check framing and field widths here. Room::apply validates the position,
/// block value and reach against the authoritative world.
pub fn action(mut bytes: &[u8]) -> Option<Action> {
    let [tag, radius @ MIN_RADIUS..=MAX_RADIUS] = read(&mut bytes)? else {
        return None;
    };
    let block = read_cell(&mut bytes)?;
    let feet = [
        f32::from_le_bytes(read(&mut bytes)?),
        f32::from_le_bytes(read(&mut bytes)?),
        f32::from_le_bytes(read(&mut bytes)?),
    ];
    let yaw = f32::from_le_bytes(read(&mut bytes)?);
    let deaths = u32::from_le_bytes(read(&mut bytes)?);
    let kind = match tag {
        2 => Kind::Move,
        3 => Kind::Edit {
            pitch: f32::from_le_bytes(read(&mut bytes)?),
            cell: read_cell(&mut bytes)?,
            value: u32::from_le_bytes(read(&mut bytes)?),
        },
        4 => Kind::Strike {
            pitch: f32::from_le_bytes(read(&mut bytes)?),
        },
        _ => return None,
    };
    bytes.is_empty().then_some(Action {
        block,
        feet,
        yaw,
        deaths,
        radius,
        kind,
    })
}

pub fn welcome(id: u32, seed: u32, side: bool, count: usize, clock_ms: u32) -> Vec<u8> {
    let mut out = vec![0x11, VERSION];
    out.extend(id.to_le_bytes());
    out.extend(seed.to_le_bytes());
    out.push(u8::from(side));
    out.extend((count as u16).to_le_bytes());
    out.extend(clock_ms.to_le_bytes());
    out
}

pub fn batch(count: usize) -> Vec<u8> {
    let mut out = vec![0x12];
    out.extend((count as u16).to_le_bytes());
    out
}

fn write_cell(out: &mut Vec<u8>, cell: I64Vec3) {
    for n in cell.to_array() {
        out.extend(n.to_le_bytes());
    }
}

/// Delta blocks are relative to the last position sent to *this viewer*.
/// A new sighting or a large jump always carries the full signed coordinates.
pub fn player(out: &mut Vec<u8>, id: u32, feet: Position, yaw: f32, previous: Option<I64Vec3>) {
    let delta = previous
        .map(|from| feet.block.saturating_sub(from))
        .filter(|d| d.min_element() >= -128 && d.max_element() <= 127);
    out.push(if delta.is_some() { 2 } else { 1 });
    out.extend(id.to_le_bytes());
    if let Some(d) = delta {
        out.extend(d.to_array().map(|n| n as u8));
    } else {
        write_cell(out, feet.block);
    }
    for n in feet.offset.to_array() {
        out.extend(n.to_le_bytes());
    }
    out.extend(yaw.to_le_bytes());
}

pub fn leave(out: &mut Vec<u8>, id: u32) {
    out.push(3);
    out.extend(id.to_le_bytes());
}

// Shape, orientation, state and ID all fit in the 32-bit value. Only
// offset grain needs the extended record.
fn write_edit(out: &mut Vec<u8>, edit: &Edit) {
    write_cell(out, edit.cell);
    out.extend(edit.value.to_le_bytes());
    if edit.grain != 0 {
        out.extend(edit.grain.to_le_bytes());
    }
}

pub(super) fn snapshot(out: &mut Vec<u8>, edit: &Edit) {
    out.push(if edit.grain == 0 { 4 } else { 7 });
    write_edit(out, edit);
}

pub(super) fn edit(out: &mut Vec<u8>, id: u32, edit: &Edit) {
    out.push(if edit.grain == 0 { 5 } else { 8 });
    out.extend(id.to_le_bytes());
    write_edit(out, edit);
}

pub fn harvest(out: &mut Vec<u8>, plant: u16) {
    out.push(9);
    out.extend(plant.to_le_bytes());
}

// A complete nearby roster allows despawns and out-of-view changes to
// share the same record. Animation phases need only one byte each.
pub(super) fn combat<'a>(
    out: &mut Vec<u8>,
    fighter: &Fighter,
    monsters: impl Iterator<Item = &'a Monster>,
) {
    out.extend([11, fighter.hearts]);
    out.extend(fighter.kills.to_le_bytes());
    out.extend(fighter.deaths.to_le_bytes());
    let start = out.len();
    out.extend([0, 0]);
    let mut count = 0u16;
    for m in monsters.take(usize::from(u16::MAX)) {
        out.extend(m.id.to_le_bytes());
        // Two species bits, five appearance bits, and a projectile flag.
        out.extend([
            m.kind | (m.variant << 2) | (u8::from(m.projectile) << 7),
            m.health,
            (m.hurt * 255.).round() as u8,
            (m.attack * 255.).round() as u8,
        ]);
        write_cell(out, m.feet.block);
        for f in m.feet.offset.to_array() {
            out.extend(f.to_le_bytes());
        }
        // A small head turn would otherwise resend the entire visible
        // roster. Snap regular headings to 128 directions. Positions,
        // attacks and damage still keep their full precision.
        let yaw = if m.attack > 0. || m.hurt > 0. || m.health == 0 || m.projectile {
            m.yaw
        } else {
            const TURN: f32 = std::f32::consts::TAU / 128.;
            let heading = (m.yaw / TURN).round() as i32;
            heading.rem_euclid(128) as f32 * TURN
        };
        out.extend(yaw.to_le_bytes());
        count += 1;
    }
    out[start..start + 2].copy_from_slice(&count.to_le_bytes());
}

pub(super) fn hit(out: &mut Vec<u8>, kind: u8) {
    out.extend([12, kind]);
}

pub fn clock(out: &mut Vec<u8>, ms: u32) {
    out.push(10);
    out.extend(ms.to_le_bytes());
}

pub fn error(out: &mut Vec<u8>, message: &str) {
    let len = message.floor_char_boundary(usize::from(u16::MAX));
    out.push(6);
    out.extend((len as u16).to_le_bytes());
    out.extend_from_slice(&message.as_bytes()[..len]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;
    use voxel42_world::{Block, HORIZONTAL_LIMIT, Shape};

    const FAR: i64 = (1 << 53) + 1;

    #[test]
    fn handshake_requires_version_radius_and_complete_optional_visit() {
        let short = hello(&[1, VERSION, 2]).unwrap();
        assert_eq!(short.radius, 2);
        assert_eq!(short.visit, None);
        for invalid in [
            [1, VERSION - 1, 4],
            [1, VERSION + 1, 4],
            [2, VERSION, 4],
            [1, VERSION, 1],
            [1, VERSION, 9],
        ] {
            assert!(hello(&invalid).is_none());
        }
        let mut bytes = vec![1, VERSION, 8];
        bytes.extend(FAR.to_le_bytes());
        bytes.extend((-HORIZONTAL_LIMIT).to_le_bytes());
        for n in 0..bytes.len() {
            assert_eq!(hello(&bytes[..n]).is_some(), n == 3);
        }
        let long = hello(&bytes).unwrap();
        assert_eq!(long.radius, 8);
        assert_eq!(long.visit, Some(I64Vec2::new(FAR, -HORIZONTAL_LIMIT)));
        bytes[3..11].copy_from_slice(&i64::MIN.to_le_bytes());
        assert_eq!(hello(&bytes).unwrap().visit, None);
        bytes.push(0);
        assert!(hello(&bytes).is_none());
    }

    #[test]
    fn actions_keep_signed_cells_offsets_life_and_packed_value() {
        let mut bytes = vec![2, 8];
        for n in [FAR, -32768, -FAR] {
            bytes.extend(n.to_le_bytes());
        }
        for n in [0.25_f32, 0.75, 0.5, -1.75] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(37_u32.to_le_bytes());
        assert_eq!(bytes.len(), 46);
        let a = action(&bytes).unwrap();
        assert_eq!(a.radius, 8);
        assert_eq!(a.deaths, 37);
        assert_eq!(a.block, I64Vec3::new(FAR, -32768, -FAR));
        assert_eq!(a.feet, [0.25, 0.75, 0.5]);
        assert_eq!(a.yaw, -1.75);
        assert!(matches!(a.kind, Kind::Move));

        bytes[0] = 4;
        bytes.extend(0.125_f32.to_le_bytes());
        assert!(matches!(
            action(&bytes).unwrap().kind,
            Kind::Strike { pitch: 0.125 }
        ));
        bytes[0] = 3;
        for n in [FAR + 1, -32767, -FAR - 1] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(0x25df_0003_u32.to_le_bytes());
        assert_eq!(bytes.len(), 78);
        let Kind::Edit { pitch, cell, value } = action(&bytes).unwrap().kind else {
            panic!("expected edit")
        };
        assert_eq!(pitch, 0.125);
        assert_eq!(cell, I64Vec3::new(FAR + 1, -32767, -FAR - 1));
        assert_eq!(
            Block::from_raw(value).unwrap(),
            Block::shaped(Block::WOOD.id(), 31, 14, Shape::HighOuter).unwrap()
        );
    }

    #[test]
    fn rejects_truncated_extra_and_unrecognized_actions() {
        let mut packet = [0; 79];
        packet[1] = 4;
        for (tag, len) in [(2, 46), (3, 78), (4, 50)] {
            packet[0] = tag;
            for n in 0..=packet.len() {
                assert_eq!(action(&packet[..n]).is_some(), n == len);
            }
            packet[1] = 9;
            assert!(action(&packet[..len]).is_none());
            packet[1] = 4;
            packet[0] = 5;
            assert!(action(&packet[..len]).is_none());
        }
    }

    #[test]
    fn position_deltas_only_when_every_axis_fits_in_one_signed_byte() {
        let p = Position::new(I64Vec3::new(FAR, 6, -FAR), vec3(0.5, 0., 0.25));
        let mut out = Vec::new();
        player(&mut out, 257, p, -1., None);
        assert_eq!(out.len(), 45);
        assert_eq!(out[..5], [1, 1, 1, 0, 0]);
        assert_eq!(out[5..13], FAR.to_le_bytes());
        assert_eq!(out[21..29], (-FAR).to_le_bytes());
        assert_eq!(out[41..], (-1_f32).to_le_bytes());

        let mut delta = Vec::new();
        let from = p.block - I64Vec3::new(127, 0, -128);
        player(&mut delta, 257, p, -1., Some(from));
        assert_eq!(delta.len(), 24);
        assert_eq!(delta[..8], [2, 1, 1, 0, 0, 127, 0, 128]);
        assert_eq!(delta[8..], out[29..]);
        for base in [
            from - I64Vec3::X,
            from + I64Vec3::Z,
            I64Vec3::splat(i64::MIN),
        ] {
            delta.clear();
            player(&mut delta, 257, p, -1., Some(base));
            assert_eq!(delta, out);
        }
    }

    #[test]
    fn combat_retains_distant_coordinates_and_quantizes_animation() {
        let feet = Position::new(I64Vec3::new(FAR, 6, -FAR), vec3(0.5, 0., 0.25));
        let mut viewer = Fighter::new(1, feet);
        viewer.kills = 257;
        viewer.deaths = 7;
        let flier = Monster {
            id: 258,
            kind: 2,
            variant: 31,
            projectile: false,
            health: 4,
            feet,
            yaw: 1.25,
            hurt: 0.5,
            attack: 1.,
        };
        let mut out = vec![];
        combat(&mut out, &viewer, [&flier].into_iter());
        assert_eq!(out.len(), 12 + 48);
        assert_eq!(out[..12], [11, 10, 1, 1, 0, 0, 7, 0, 0, 0, 1, 0]);
        assert_eq!(out[12..20], [2, 1, 0, 0, 126, 4, 128, 255]);
        assert_eq!(out[20..28], FAR.to_le_bytes());
        assert_eq!(out[36..44], (-FAR).to_le_bytes());
        assert_eq!(out[56..], flier.yaw.to_le_bytes());

        let shot = Monster {
            id: 259,
            projectile: true,
            ..flier
        };
        let body = Monster {
            health: 0,
            attack: 0.,
            hurt: 0.,
            ..flier
        };
        out.clear();
        combat(&mut out, &viewer, [&body, &shot].into_iter());
        assert_eq!(out.len(), 12 + 2 * 48);
        assert_eq!(out[16..20], [126, 0, 0, 0]);
        assert_eq!(out[56..60], flier.yaw.to_le_bytes());
        assert_eq!(out[64..68], [254, 4, 128, 255]);

        let resting = |yaw| {
            let mut out = vec![];
            let m = Monster {
                attack: 0.,
                hurt: 0.,
                yaw,
                ..flier
            };
            combat(&mut out, &viewer, [&m].into_iter());
            out
        };
        assert_eq!(resting(0.01), resting(-0.01));
        assert_ne!(resting(0.01), resting(0.10));
    }

    #[test]
    fn server_headers_and_variable_record_boundaries_match_the_wire() {
        let change = Edit {
            cell: I64Vec3::new(-FAR, 1, FAR),
            value: Block::shaped(Block::WOOD.id(), 31, 14, Shape::HighOuter)
                .unwrap()
                .raw(),
            grain: 0,
        };
        let mut start = welcome(42, u32::MAX, true, 256, 0x010203);
        assert_eq!(
            start,
            [17, 19, 42, 0, 0, 0, 255, 255, 255, 255, 1, 0, 1, 3, 2, 1, 0]
        );
        snapshot(&mut start, &change);
        assert_eq!(start.len(), 46);
        assert_eq!(start[17], 4);
        let cell = &start[18..];
        assert_eq!(cell[..8], (-FAR).to_le_bytes());
        assert_eq!(cell[16..24], FAR.to_le_bytes());
        assert_eq!(cell[24..], [3, 0, 0xdf, 0x25]);

        let mut updates = batch(255);
        edit(&mut updates, 42, &change);
        leave(&mut updates, 7);
        error(&mut updates, "é");
        clock(&mut updates, 0x010203);
        harvest(&mut updates, Block::CROP.id());
        assert_eq!(updates[..8], [18, 255, 0, 5, 42, 0, 0, 0]);
        assert_eq!(&updates[8..36], cell);
        assert_eq!(
            updates[36..],
            [3, 7, 0, 0, 0, 6, 2, 0, 0xc3, 0xa9, 10, 3, 2, 1, 0, 9, 22, 0]
        );

        let timber = Edit {
            grain: 0xffff_0001,
            ..change
        };
        let mut wood = Vec::new();
        snapshot(&mut wood, &timber);
        edit(&mut wood, 42, &timber);
        assert_eq!(wood[0], 7);
        assert_eq!(&wood[1..29], cell);
        assert_eq!(wood[29..33], [1, 0, 255, 255]);
        assert_eq!(wood[33..38], [8, 42, 0, 0, 0]);
        assert_eq!(wood[38..], wood[1..33]);
    }
}
