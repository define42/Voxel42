use super::*;
use glam::i64vec3;
use voxel42_world::combat::{Monster, SPAWN_RADIUS};
use voxel42_world::{Biome, HORIZONTAL_LIMIT, MAX_Y, MIN_Y, Shape, climate};

fn travel(block: I64Vec3, radius: u8) -> Action {
    Action {
        deaths: 0,
        block,
        radius,
        feet: [0.5, 0., 0.5],
        yaw: 0.,
        kind: Kind::Move,
    }
}

fn batch(session: &mut Session) -> Vec<u8> {
    session.events.try_recv().expect("expected an update")
}

fn welcome_cells(session: &Session) -> Vec<Edit> {
    let mut records = &session.welcome[17..];
    let mut cells = Vec::new();
    while !records.is_empty() {
        let coord = |offset| i64::from_le_bytes(records[offset..offset + 8].try_into().unwrap());
        cells.push(Edit {
            cell: i64vec3(coord(1), coord(9), coord(17)),
            value: u32::from_le_bytes(records[25..29].try_into().unwrap()),
            grain: match records[0] {
                4 => 0,
                7 => u32::from_le_bytes(records[29..33].try_into().unwrap()),
                tag => panic!("unexpected snapshot record {tag}"),
            },
        });
        records = &records[if records[0] == 4 { 29 } else { 33 }..];
    }
    cells
}

fn place(cell: [i64; 3], block: Block) -> Action {
    let feet = Position::from(spawn(false));
    Action {
        deaths: 0,
        radius: 4,
        block: feet.block,
        feet: feet.offset.to_array(),
        yaw: 0.,
        kind: Kind::Edit {
            pitch: -0.65,
            value: block.raw(),
            cell: cell.into(),
        },
    }
}

#[test]
fn idle_players_receive_one_shared_clock_even_outside_each_others_view() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join(wire::Hello::default());
    let mut b = room.join(wire::Hello {
        visit: Some(I64Vec2::splat(5000)),
        ..Default::default()
    });
    room.flush();
    assert_eq!(batch(&mut a), wire::batch(2));
    assert!(b.events.is_empty());

    room.last_sync -= CLOCK_INTERVAL;
    room.flush();
    let update = batch(&mut a);
    assert_eq!(batch(&mut b), update);
    assert_eq!(update[..4], [0x12, 2, 0, 10]);
    let ms = u32::from_le_bytes(update[4..].try_into().unwrap());
    assert!(ms < DAY_MS);
    // The correction is a server-only record, never a valid client action.
    assert!(wire::action(&update[3..]).is_none());
    room.flush();
    assert!(a.events.is_empty() && b.events.is_empty());
}

#[test]
fn joins_edits_and_departures_are_ordered() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join(wire::Hello::default());
    let mut b = room.join(wire::Hello::default());
    for (client, side, count) in [(&a, false, 1), (&b, true, 2)] {
        let ms = u32::from_le_bytes(client.welcome[13..17].try_into().unwrap());
        assert!(ms < DAY_MS);
        assert_eq!(
            client.welcome,
            wire::welcome(client.id, 42, side, count, ms)
        );
    }
    room.flush();
    for (client, other) in [(&mut a, 2), (&mut b, 1)] {
        let peer = &room.peers[&other];
        let mut expected = wire::batch(2);
        wire::player(&mut expected, other, peer.fighter.feet, peer.yaw, None);
        assert_eq!(batch(client), expected);
    }
    let mut expected = wire::batch(2);
    let cell = i64vec3(0, 6, 8);
    for block in [Block::AMBER, Block::AIR, Block::WOOD] {
        room.apply(a.id, place(cell.to_array(), block)).unwrap();
        wire::edit(
            &mut expected,
            a.id,
            &Edit {
                cell,
                value: block.raw(),
                grain: 0,
            },
        );
    }
    room.flush();
    assert_eq!(batch(&mut a), expected);
    let peer = &room.peers[&a.id];
    wire::player(
        &mut expected,
        a.id,
        peer.fighter.feet,
        peer.yaw,
        Some(peer.fighter.feet.block),
    );
    assert_eq!(batch(&mut b), expected);
    room.leave(a.id);
    room.flush();
    let mut left = wire::batch(1);
    wire::leave(&mut left, a.id);
    assert_eq!(batch(&mut b), left);
    let later = room.join(wire::Hello::default());
    assert_eq!(
        welcome_cells(&later),
        [Edit {
            cell,
            value: Block::WOOD.raw(),
            grain: 0,
        }]
    );
    assert!(!room.peers[&later.id].side);
}

#[test]
fn rejects_stale_out_of_range_occupied_and_invalid_edits() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join(wire::Hello::default());
    let b = room.join(wire::Hello::default());
    let p = [0, 6, 8];
    assert!(
        room.apply(a.id, place([i64::MIN, 5, 10], Block::GRASS))
            .is_err()
    );
    assert!(room.apply(a.id, place([0, 5, 100], Block::AIR)).is_err());
    assert!(
        room.apply(
            a.id,
            Action {
                deaths: 0,
                radius: 4,
                block: I64Vec3::ZERO,
                feet: [f32::NAN; 3],
                yaw: 0.,
                kind: Kind::Move,
            }
        )
        .is_err()
    );
    room.apply(
        b.id,
        Action {
            deaths: 0,
            radius: 4,
            block: i64vec3(0, 6, 8),
            feet: [0.5, 0., 0.5],
            yaw: PI,
            kind: Kind::Move,
        },
    )
    .unwrap();
    assert_eq!(
        room.apply(a.id, place(p, Block::GRASS)),
        Err("A player is in the way")
    );
    assert!(snapshot(&room.db).unwrap().is_empty());
    room.leave(b.id);
    room.apply(a.id, place(p, Block::GRASS)).unwrap();
    assert!(room.apply(a.id, place(p, Block::WOOD)).is_err());
    room.apply(a.id, place(p, Block::AIR)).unwrap();
    assert_eq!(
        snapshot(&room.db).unwrap(),
        [Edit {
            cell: p.into(),
            value: Block::AIR.raw(),
            grain: 0,
        }]
    );
}

#[test]
fn slope_edits_check_the_actual_surface_and_player_footprint() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join(wire::Hello::default());
    let b = room.join(wire::Hello::default());
    let ramp = Block::GRASS.with_shape(Shape::Ramp).unwrap();
    let cell = [0, 6, 8];
    // Standing over the low end blocks placement of a cube but clears the ramp.
    room.apply(
        b.id,
        Action {
            deaths: 0,
            radius: 4,
            block: cell.into(),
            feet: [0.5, 0.5, 0.95],
            yaw: 0.,
            kind: Kind::Move,
        },
    )
    .unwrap();
    assert_eq!(
        room.apply(a.id, place(cell, Block::STONE)),
        Err("A player is in the way")
    );
    room.apply(a.id, place(cell, ramp)).unwrap();
    room.leave(b.id);
    // A hit on the incline must place above it, not out from its low edge.
    assert!(room.apply(a.id, place([0, 6, 9], Block::WOOD)).is_err());
    room.apply(a.id, place([0, 7, 8], Block::WOOD)).unwrap();
    assert_eq!(room.world.get(cell.into()), ramp);
    assert_eq!(room.world.get(i64vec3(0, 7, 8)), Block::WOOD);
}

#[test]
fn malformed_and_unavailable_block_values_are_rejected() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join(wire::Hello::default());
    for bad in [
        Block::SOIL.raw(), // terrain outside the palette
        Block::SAND.with_shape(Shape::Outer).unwrap().raw(),
        Block::SNOW.raw(),
        Block::CACTUS.raw(),
        Block::SANDSTONE.with_shape(Shape::HighOuter).unwrap().raw(),
        Block::WATER.raw(),           // only the generator creates still water
        Block::WATER.raw() | 2 << 16, // only the solver creates flowing water
        Block::SPRING.raw() | 4 << 21,
        (1 << 26) | (1 << 21) | 1,  // tilted slope
        (2 << 26) | (16 << 21) | 1, // upward facing corner
        (4 << 26) | (5 << 21) | 4,  // sideways shallow ramp
        (9 << 26) | (18 << 21) | 4, // upside-down corner facing up
        (1 << 26) | Block::SPRING.raw(),
        (1 << 26) | Block::FLOWER.raw(),
        1 << 26,         // shaped air
        (10 << 26) | 1,  // unassigned shape
        (63 << 26) | 1,  // reserved extension
        94,              // obsolete amber corner ID
        u16::MAX as u32, // unknown ID
        1 << 16,         // air with state
        (24 << 21) | 1,  // unused orientation
        u32::MAX,
    ] {
        let mut action = place([0, 6, 8], Block::WOOD);
        let Kind::Edit { ref mut value, .. } = action.kind else {
            unreachable!()
        };
        *value = bad;
        assert_eq!(room.apply(a.id, action), Err("Invalid block"));
    }
    assert!(!room.world.solid(i64vec3(0, 6, 8)));
    assert!(snapshot(&room.db).unwrap().is_empty());
}

#[test]
fn incompatible_saves_are_rejected_without_writing() {
    let path = std::env::temp_dir().join(format!("voxel42-format-{}.sqlite3", std::process::id()));
    for version in [WORLD_VERSION - 1, WORLD_VERSION + 1] {
        let room = Room::open(&path, 123).unwrap();
        // A grass ramp in version 7 has the same value as snow in version 8.
        // The format guard must fire before interpreting this valid ID.
        room.db
            .execute("INSERT INTO edits(x,y,z,value) VALUES (0, 6, 8, 11)", [])
            .unwrap();
        room.db
            .execute("UPDATE world SET version=?1", [version])
            .unwrap();
        drop(room);

        let before = std::fs::read(&path).unwrap();
        let error = Room::open(&path, 42).err().unwrap().to_string();
        assert!(error.contains("VOXEL42_DB"));
        assert!(error.contains(&format!("version {version}")));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn invalid_packed_blocks_in_saves_are_rejected() {
    let path = std::env::temp_dir().join(format!("voxel42-invalid-{}.sqlite3", std::process::id()));
    for bad in [
        u16::MAX as u32,
        (24 << 21) | 1,
        (10 << 26) | 1,
        (32 << 26) | 1,
        (63 << 26) | 1,
        (1 << 26) | Block::LONG_GRASS.raw(),
        (1 << 26) | Block::WATER.raw(),
        (1 << 26) | (1 << 21) | Block::STONE.raw(),
        Block::WATER.raw() | 9 << 16,
    ] {
        let room = Room::open(&path, 123).unwrap();
        room.db
            .execute("INSERT INTO edits(x,y,z,value) VALUES (0, 6, 8, ?1)", [bad])
            .unwrap();
        drop(room);
        let error = Room::open(&path, 42).err().unwrap().to_string();
        assert!(error.contains("Invalid block in save"));
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn incomplete_schema_is_rejected_without_writing() {
    let path = std::env::temp_dir().join(format!("voxel42-schema-{}.sqlite3", std::process::id()));
    let room = Room::open(&path, 123).unwrap();
    room.db
        .execute("ALTER TABLE edits DROP COLUMN grain", [])
        .unwrap();
    drop(room);

    let before = std::fs::read(&path).unwrap();
    let error = Room::open(&path, 42).err().unwrap().to_string();
    assert!(error.contains("VOXEL42_DB"));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn saves_reject_grain_on_non_wood() {
    let path = std::env::temp_dir().join(format!(
        "voxel42-invalid-grain-{}.sqlite3",
        std::process::id()
    ));
    let room = Room::open(&path, 123).unwrap();
    room.db
        .execute(
            "INSERT INTO edits(x,y,z,value,grain) VALUES (0,6,8,1,1)",
            [],
        )
        .unwrap();
    drop(room);
    let error = Room::open(&path, 42).err().unwrap().to_string();
    assert!(error.contains("Unexpected grain"));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failed_write_never_publishes_or_mutates_a_cell() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join(wire::Hello::default());
    room.db.execute_batch("PRAGMA query_only=ON;").unwrap();
    assert!(room.apply(a.id, place([0, 6, 8], Block::GRASS)).is_err());
    room.flush();
    assert!(a.events.is_empty());
    assert!(!room.world.solid(i64vec3(0, 6, 8)));
    assert!(snapshot(&room.db).unwrap().is_empty());
}

// Look straight down at the centre of a small plant, or at the ground
// beneath it. Build the bed above generated terrain to avoid wild plants.
const BED: I64Vec3 = i64vec3(0, 24, 8);

fn garden(block: Block) -> Action {
    Action {
        deaths: 0,
        block: BED + I64Vec3::Y,
        feet: [0.5, 0., 0.5],
        yaw: 0.,
        radius: 4,
        kind: Kind::Edit {
            pitch: -FRAC_PI_2,
            cell: BED,
            value: block.raw(),
        },
    }
}

#[test]
fn scoop_stops_at_the_first_visible_water_cell_and_cannot_reach_through_a_wall() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join(wire::Hello::default());
    let lower = BED - I64Vec3::Y;
    let bed = lower - I64Vec3::Y;
    for cell in [BED, lower] {
        room.world.set(cell, Block::WATER);
    }
    room.world.set(bed, Block::SAND);
    let dig = |target| Action {
        kind: Kind::Edit {
            pitch: -FRAC_PI_2,
            cell: target,
            value: 0,
        },
        ..garden(Block::AIR)
    };
    assert!(room.apply(a.id, dig(lower)).is_err());
    // The usual digging ray passes through water to the solid bed.
    room.apply(a.id, dig(bed)).unwrap();
    assert_eq!(room.world.get(bed), Block::AIR);
    room.apply(a.id, dig(BED)).unwrap();
    assert_eq!(room.world.get(BED), Block::AIR);
    assert_eq!(room.world.get(lower), Block::WATER);
    room.world.set(BED, Block::STONE);
    assert!(room.apply(a.id, dig(lower)).is_err());
    assert_eq!(room.world.get(lower), Block::WATER);
}

#[test]
fn a_failed_flow_write_rolls_back_the_source_and_all_other_cells() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let session = room.join(wire::Hello::default());
    // Force a failure on a derived flow cell in the same transaction.
    room.db
        .execute_batch(
            "CREATE TRIGGER reject_flow BEFORE INSERT ON edits
             WHEN ((NEW.value >> 16) & 31) >= 2
             BEGIN SELECT RAISE(ABORT, 'rejected flow'); END;",
        )
        .unwrap();
    let spring = || place([0, 6, 8], Block::SPRING);
    assert_eq!(
        room.apply(session.id, spring()),
        Err("Server could not save the edit")
    );
    room.flush();
    assert!(snapshot(&room.db).unwrap().is_empty());
    assert!(session.events.is_empty());
    assert_eq!(room.world.get(i64vec3(0, 6, 8)), Block::AIR);
    assert_eq!(room.world.get(i64vec3(-1, 6, 8)), Block::AIR);
    room.db.execute_batch("DROP TRIGGER reject_flow;").unwrap();
    room.apply(session.id, spring()).unwrap();
    let flow = room.world.get(i64vec3(-1, 6, 8));
    assert!(flow.is_flowing());
    assert!(snapshot(&room.db).unwrap().contains(&Edit {
        cell: i64vec3(-1, 6, 8),
        value: flow.raw(),
        grain: 0,
    }));
}

#[test]
fn only_the_source_can_be_scooped_and_building_over_it_drains_the_stream() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let session = room.join(wire::Hello::default());
    room.apply(session.id, place([0, 6, 8], Block::SPRING))
        .unwrap();
    let flowing = i64vec3(-1, 6, 8);
    let mut scoop = place(flowing.to_array(), Block::AIR);
    scoop.block.x = -1;
    assert!(room.apply(session.id, scoop).is_err());
    assert!(room.world.get(flowing).is_flowing());

    room.apply(session.id, place([0, 6, 8], Block::STONE))
        .unwrap();
    assert_eq!(room.world.get(flowing), Block::AIR);
    assert_eq!(room.world.get(i64vec3(0, 6, 8)), Block::STONE);
    for edit in snapshot(&room.db).unwrap() {
        assert!(!Block::from_raw(edit.value).unwrap().is_water());
    }
}

#[test]
fn growth_survives_restart_and_only_the_harvester_gets_credit() {
    let path = std::env::temp_dir().join(format!("voxel42-plants-{}.sqlite3", std::process::id()));
    let crop = |stage| Block::new(Block::CROP.id(), stage, 0).unwrap();
    let plant = |stage| Edit {
        cell: BED,
        value: crop(stage).raw(),
        grain: 0,
    };
    {
        let mut room = Room::open(&path, 42).unwrap();
        room.commit(vec![(BED - I64Vec3::Y, Block::GRASS, 0)], None)
            .unwrap();
        let mut farmer = room.join(wire::Hello::default());
        let mut neighbor = room.join(wire::Hello::default());
        room.apply(farmer.id, garden(Block::CROP)).unwrap();
        room.flush();
        batch(&mut farmer);
        batch(&mut neighbor);

        room.advance_growth(14).unwrap();
        room.flush();
        assert!(farmer.events.is_empty() && neighbor.events.is_empty());
        room.advance_growth(1).unwrap();
        room.flush();
        let mut update = wire::batch(2);
        wire::snapshot(&mut update, &plant(1));
        assert_eq!(batch(&mut farmer), update);
        assert_eq!(batch(&mut neighbor), update);
        assert!(snapshot(&room.db).unwrap().contains(&plant(1)));
    }

    let mut room = Room::open(&path, 888).unwrap();
    // Nothing is loaded and no players are online yet.
    room.advance_growth(15).unwrap();
    let mut farmer = room.join(wire::Hello::default());
    assert!(welcome_cells(&farmer).contains(&plant(2)));
    let mut neighbor = room.join(wire::Hello::default());
    room.advance_growth(15).unwrap();
    assert_eq!(room.world.get(BED), crop(3));
    room.flush();
    batch(&mut farmer);
    batch(&mut neighbor);

    let old = room.peers[&farmer.id].fighter.feet.block;
    room.apply(farmer.id, garden(Block::AIR)).unwrap();
    room.flush();
    let mut change = wire::batch(2);
    wire::edit(
        &mut change,
        farmer.id,
        &Edit {
            cell: BED,
            value: 0,
            grain: 0,
        },
    );
    let mut reward = change.clone();
    wire::harvest(&mut reward, Block::CROP.id());
    assert_eq!(batch(&mut farmer), reward);
    let peer = &room.peers[&farmer.id];
    wire::player(
        &mut change,
        farmer.id,
        peer.fighter.feet,
        peer.yaw,
        Some(old),
    );
    assert_eq!(batch(&mut neighbor), change);
    assert!(room.apply(neighbor.id, garden(Block::AIR)).is_err());
    assert_eq!(room.world.get(BED - I64Vec3::Y), Block::GRASS);
    assert!(
        snapshot(&room.db)
            .unwrap()
            .iter()
            .any(|e| e.cell == BED && e.value == 0)
    );
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn mining_generated_snow_saves_only_the_removed_cell() {
    let path = std::env::temp_dir().join(format!("voxel42-snow-{}.sqlite3", std::process::id()));
    let site = I64Vec2::new(3584, 1026);
    let region = climate(42, site);
    assert_eq!(region.biome, Biome::Snowlands);
    let cell = i64vec3(site.x, region.elevation, site.y);
    let visit = wire::Hello {
        visit: Some(site),
        radius: 2,
    };
    let mined = Edit {
        cell,
        value: Block::AIR.raw(),
        grain: 0,
    };
    {
        let mut room = Room::open(&path, 42).unwrap();
        let miner = room.join(visit);
        room.load_near(cell);
        assert_eq!(room.world.get(cell), Block::SNOW);
        assert!(welcome_cells(&miner).is_empty());
        let dig = Action {
            kind: Kind::Edit {
                pitch: -FRAC_PI_2,
                cell,
                value: mined.value,
            },
            ..travel(cell + I64Vec3::Y, visit.radius)
        };
        room.apply(miner.id, dig).unwrap();
        assert_eq!(snapshot(&room.db).unwrap(), std::slice::from_ref(&mined));
    }
    let mut room = Room::open(&path, 999).unwrap();
    let visitor = room.join(visit);
    assert_eq!(room.seed, 42);
    assert_eq!(welcome_cells(&visitor), [mined]);
    room.load_near(cell);
    assert_eq!(room.world.get(cell), Block::AIR);
    assert_eq!(room.world.get(cell - I64Vec3::Z), Block::SNOW);
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn mowing_wild_grass_syncs_one_air_edit_and_survives_restart() {
    let path = std::env::temp_dir().join(format!("voxel42-mow-{}.sqlite3", std::process::id()));
    let cell = i64vec3(-5, 6, -5);
    let clump = Block::new(Block::LONG_GRASS.id(), 3, 0).unwrap();
    let cleared = Edit {
        cell,
        value: 0,
        grain: 0,
    };
    {
        let mut room = Room::open(&path, 42).unwrap();
        let mut farmer = room.join(wire::Hello::default());
        let mut neighbor = room.join(wire::Hello::default());
        assert_eq!(room.world.get(cell), clump);
        assert!(welcome_cells(&farmer).is_empty());
        let old = room.peers[&farmer.id].fighter.feet.block;
        room.flush();
        batch(&mut farmer);
        batch(&mut neighbor);

        let mow = || Action {
            kind: Kind::Edit {
                pitch: -FRAC_PI_2,
                cell,
                value: 0,
            },
            ..travel(cell, 4)
        };
        room.apply(farmer.id, mow()).unwrap();
        room.flush();
        let mut change = wire::batch(2);
        wire::edit(&mut change, farmer.id, &cleared);
        let mut reward = change.clone();
        wire::harvest(&mut reward, Block::LONG_GRASS.id());
        assert_eq!(batch(&mut farmer), reward);
        let peer = &room.peers[&farmer.id];
        wire::player(
            &mut change,
            farmer.id,
            peer.fighter.feet,
            peer.yaw,
            Some(old),
        );
        assert_eq!(batch(&mut neighbor), change);
        // A simultaneous second cut must never remove the underlying turf.
        assert!(room.apply(neighbor.id, mow()).is_err());
        assert_eq!(snapshot(&room.db).unwrap(), std::slice::from_ref(&cleared));
    }
    let mut room = Room::open(&path, 42).unwrap();
    let returning = room.join(wire::Hello::default());
    assert_eq!(welcome_cells(&returning), [cleared]);
    assert_eq!(room.world.get(cell), Block::AIR);
    assert_eq!(room.world.get(cell - I64Vec3::Y), Block::GRASS);
    assert_eq!(room.world.get(cell + I64Vec3::Z), clump);
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn planting_checks_support_and_removing_a_seedling_gives_no_credit() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join(wire::Hello::default());
    room.world.set_edit(BED - I64Vec3::Y, Block::STONE);
    assert!(room.apply(a.id, garden(Block::BUSH)).is_err());
    room.world.set_edit(BED - I64Vec3::Y, Block::SOIL);
    for kind in Block::PLANTS {
        for state in 1..=3 {
            let forged = Block::new(kind.id(), state, 0).unwrap();
            assert_eq!(room.apply(a.id, garden(forged)), Err("Invalid block"));
        }
        room.apply(a.id, garden(kind)).unwrap();
        assert!(room.apply(a.id, garden(kind)).is_err());
        room.flush();
        batch(&mut a);
        room.apply(a.id, garden(Block::AIR)).unwrap();
        room.flush();
        let mut expected = wire::batch(1);
        wire::edit(
            &mut expected,
            a.id,
            &Edit {
                cell: BED,
                value: 0,
                grain: 0,
            },
        );
        assert_eq!(batch(&mut a), expected);
    }
    room.advance_growth(45).unwrap();
    room.flush();
    assert!(a.events.is_empty());
    assert!(room.world.get(BED).is_air());
}

#[test]
fn removing_the_bed_uproots_the_plant_without_a_harvest() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut player = room.join(wire::Hello::default());
    let ground = BED - I64Vec3::Y;
    room.world.set_edit(ground, Block::GRASS);
    room.apply(player.id, garden(Block::MUSHROOM)).unwrap();
    room.advance_growth(45).unwrap();
    room.flush();
    batch(&mut player);
    assert!(room.world.get(BED).is_mature());

    // Aim beside the cap to hit the underlying grass directly.
    let mut remove = garden(Block::AIR);
    remove.feet[0] = 0.05;
    if let Kind::Edit { cell, .. } = &mut remove.kind {
        *cell = ground;
    }
    room.apply(player.id, remove).unwrap();
    room.flush();
    let air = |cell| Edit {
        cell,
        value: 0,
        grain: 0,
    };
    let mut expected = wire::batch(1);
    wire::edit(&mut expected, player.id, &air(ground));
    wire::snapshot(&mut expected, &air(BED));
    assert_eq!(batch(&mut player), expected);
    let saved = snapshot(&room.db).unwrap();
    assert!(saved.contains(&air(ground)) && saved.contains(&air(BED)));
}

#[test]
fn failed_writes_cannot_publish_growth_or_award_a_harvest() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join(wire::Hello::default());
    room.world.set_edit(BED - I64Vec3::Y, Block::GRASS);
    room.apply(a.id, garden(Block::FLOWER)).unwrap();
    room.flush();
    batch(&mut a);
    room.db.execute_batch("PRAGMA query_only=ON;").unwrap();
    assert!(room.advance_growth(15).is_err());
    room.flush();
    assert!(a.events.is_empty());
    assert_eq!(room.world.get(BED), Block::FLOWER);
    room.db.execute_batch("PRAGMA query_only=OFF;").unwrap();
    room.advance_growth(1).unwrap();
    assert_eq!(room.world.get(BED).state(), 1);
    room.advance_growth(15).unwrap();
    room.advance_growth(15).unwrap();
    room.flush();
    batch(&mut a);
    room.db.execute_batch("PRAGMA query_only=ON;").unwrap();
    assert!(room.apply(a.id, garden(Block::AIR)).is_err());
    room.flush();
    assert!(a.events.is_empty());
    assert!(room.world.get(BED).is_mature());
}

#[test]
fn joined_wood_commits_all_offsets_before_publishing_one_edit() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut builder = room.join(wire::Hello::default());
    let cell = i64vec3(0, 6, 8);
    for x in [-1, 1] {
        let mut action = place([x, 6, 8], Block::WOOD);
        action.block.x = x;
        room.apply(builder.id, action).unwrap();
    }
    room.flush();
    batch(&mut builder);

    // Fail on the correction to an existing cell after the new cell was inserted.
    room.db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_merge BEFORE UPDATE OF grain ON edits
         BEGIN SELECT RAISE(ABORT, 'grain write failed'); END;",
        )
        .unwrap();
    assert!(
        room.apply(builder.id, place(cell.to_array(), Block::WOOD))
            .is_err()
    );
    room.flush();
    assert!(builder.events.is_empty());
    assert_eq!(snapshot(&room.db).unwrap().len(), 2);
    assert!(room.world.get(cell).is_air());
    room.db.execute_batch("DROP TRIGGER fail_merge").unwrap();

    room.apply(builder.id, place(cell.to_array(), Block::WOOD))
        .unwrap();
    room.flush();
    let rows = snapshot(&room.db).unwrap();
    let bridge = rows.iter().find(|edit| edit.cell == cell).unwrap();
    assert_ne!(bridge.grain, 0);
    let changed = rows
        .iter()
        .find(|edit| edit.cell != cell && edit.grain != 0)
        .unwrap();
    assert_eq!(room.world.grain(changed.cell), changed.grain);
    let mut expected = wire::batch(1);
    wire::edit(&mut expected, builder.id, bridge);
    wire::snapshot(&mut expected, changed);
    assert_eq!(batch(&mut builder), expected);
}

#[test]
fn connected_grain_survives_removal_eviction_and_restart() {
    let path = std::env::temp_dir().join(format!("voxel42-grain-{}.sqlite3", std::process::id()));
    let root = i64vec3(-1, 6, 8);
    let cell = root + I64Vec3::X;
    let extension;
    {
        let mut room = Room::open(&path, 42).unwrap();
        let mut builder = room.join(wire::Hello::default());
        let mut viewer = room.join(wire::Hello::default());
        let mut place_root = place(root.to_array(), Block::WOOD);
        place_root.block.x = root.x;
        room.apply(builder.id, place_root).unwrap();
        room.flush();
        batch(&mut builder);
        batch(&mut viewer);

        room.apply(builder.id, place(cell.to_array(), Block::WOOD))
            .unwrap();
        room.flush();
        extension = Edit {
            cell,
            value: Block::WOOD.raw(),
            grain: room.world.grain(cell),
        };
        assert_ne!(extension.grain, 0);
        let mut expected = wire::batch(2);
        wire::edit(&mut expected, builder.id, &extension);
        assert_eq!(batch(&mut builder), expected);
        assert!(batch(&mut viewer).starts_with(&expected));

        let mut remove = place(root.to_array(), Block::AIR);
        remove.block.x = root.x;
        room.apply(builder.id, remove).unwrap();
        assert_eq!(room.world.grain(cell), extension.grain);
        assert!(snapshot(&room.db).unwrap().contains(&extension));
        room.world.unload_column(I64Vec2::ZERO);
        let mut pending = Vec::new();
        room.peers[&viewer.id]
            .view
            .snapshot(&room.world, None, &mut pending);
        let mut expected = Vec::new();
        wire::snapshot(&mut expected, &extension);
        assert!(
            pending
                .windows(expected.len())
                .any(|bytes| bytes == expected)
        );
    }

    let mut room = Room::open(&path, 888).unwrap();
    let joined = room.join(wire::Hello::default());
    assert!(welcome_cells(&joined).contains(&extension));
    assert_eq!(room.world.grain(cell), extension.grain);
    assert!(room.world.get(root).is_air());
    room.apply(joined.id, place(cell.to_array(), Block::AIR))
        .unwrap();
    assert_eq!(room.world.grain(cell), 0);
    assert!(
        snapshot(&room.db)
            .unwrap()
            .iter()
            .all(|edit| edit.grain == 0)
    );
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn both_players_build_a_bridge_and_walk_across_after_restart() {
    let path = std::env::temp_dir().join(format!("voxel42-bridge-{}.sqlite3", std::process::id()));
    {
        let mut room = Room::open(&path, 42).unwrap();
        let a = room.join(wire::Hello::default());
        let b = room.join(wire::Hello::default());
        // Each player stands on the lip of the newest block and aims back at
        // its exposed side. Their two halves meet in the middle.
        for z in [6, 2, 5, 3, 4] {
            let (id, offset, yaw) = if z >= 4 {
                (a.id, 0.9, PI)
            } else {
                (b.id, 0.1, 0.)
            };
            room.apply(
                id,
                Action {
                    deaths: 0,
                    radius: 4,
                    block: i64vec3(0, 6, z),
                    feet: [0.5, 0., offset],
                    yaw,
                    kind: Kind::Edit {
                        pitch: -2.12_f32.atan2(0.1),
                        value: Block::WOOD.raw(),
                        cell: i64vec3(0, 5, z),
                    },
                },
            )
            .unwrap();
        }
        // Verify that streaming does not lose changes before restarting.
        for i in 1..=16 {
            room.load_near(i64vec3(i * 64, 5, 0));
        }
        assert!(room.world.loaded_columns().count() <= MAX_COLUMNS);
        assert!(!room.world.is_loaded(I64Vec2::ZERO));
        room.load_near(I64Vec3::ZERO);
        assert_eq!(room.world.get(i64vec3(0, 5, 4)), Block::WOOD);
    }

    let mut room = Room::open(&path, 999).unwrap();
    let join = room.join(wire::Hello::default());
    assert_eq!(room.seed, 42);
    assert_eq!(welcome_cells(&join).len(), 5);
    for side in [false, true] {
        let mut player = Player::new(spawn(side));
        let direction = if side { Vec3::Z } else { Vec3::NEG_Z };
        for _ in 0..160 {
            player.step(&room.world, direction, false, false, 1. / 60.);
            assert!(player.grounded);
        }
        assert!(
            player
                .feet
                .relative_to(I64Vec3::ZERO)
                .distance(spawn(!side))
                < 0.01
        );
    }
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn all_solid_shapes_replicate_and_survive_sqlite_restart() {
    let path = std::env::temp_dir().join(format!("voxel42-shapes-{}.sqlite3", std::process::id()));
    let mut room = Room::open(&path, 42).unwrap();
    let mut observer = room.join(wire::Hello::default());
    let mut changes = Vec::new();
    let mut expected = wire::batch(1);
    for (x, material) in Block::SOLIDS.into_iter().enumerate() {
        for shape in Shape::ALL {
            let cell = i64vec3(x as i64, 128, shape as i64);
            let pose = if shape.is_shallow() { 14 } else { 12 };
            let block = Block::shaped(material.id(), 31, pose, shape).unwrap();
            let grain = if material == Block::WOOD {
                0xffff_0001
            } else {
                0
            };
            changes.push((cell, block, grain));
            let value =
                u32::from(material.id()) | 31 << 16 | u32::from(pose) << 21 | (shape as u32) << 26;
            wire::snapshot(&mut expected, &Edit { cell, value, grain });
        }
    }
    room.commit(changes.clone(), None).unwrap();
    room.flush();
    assert_eq!(batch(&mut observer), expected);
    drop(room);

    let mut room = Room::open(&path, 99).unwrap();
    let restored = welcome_cells(&room.join(wire::Hello::default()));
    assert_eq!(restored.len(), changes.len());
    for (cell, block, grain) in changes {
        assert!(restored.contains(&Edit {
            cell,
            value: block.raw(),
            grain
        }));
    }
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn shape_state_and_orientation_beyond_js_safe_coordinates_survive_restart() {
    let path = std::env::temp_dir().join(format!("voxel42-wide-{}.sqlite3", std::process::id()));
    let x = (1_i64 << 53) + 1;
    let z = -HORIZONTAL_LIMIT + 10;
    let materials = [
        (
            x - 3,
            Block::shaped(Block::AMBER.id(), 31, 14, Shape::LowInner).unwrap(),
        ),
        (
            x - 2,
            Block::shaped(Block::BRICK.id(), 19, 8, Shape::HighOuter).unwrap(),
        ),
        (x - 1, Block::new(Block::WOOD.id(), 31, 23).unwrap()),
        (x, Block::new(Block::WOOD.id(), 17, 7).unwrap()),
    ];
    {
        let room = Room::open(&path, 123).unwrap();
        // Backing blocks let each edit attach to a face at the build ceiling.
        for (col, _) in materials {
            room.db
                .execute(
                    "INSERT INTO edits(x,y,z,value) VALUES (?1, ?2, ?3, ?4)",
                    (col, MAX_Y, z - 1, Block::GRASS.raw()),
                )
                .unwrap();
        }
    }
    {
        let mut room = Room::open(&path, 42).unwrap();
        let a = room.join(wire::Hello::default());
        let mut b = room.join(wire::Hello::default());
        room.flush();
        batch(&mut b);
        let mut far = room.join(wire::Hello {
            radius: 2,
            visit: Some(I64Vec2::new(x, z)),
        });
        assert_eq!(welcome_cells(&far).len(), 4);
        assert_eq!(room.seed, 123);
        let mut expected = wire::batch(3);
        for (col, material) in materials {
            let cell = i64vec3(col, MAX_Y, z);
            let value = material.raw();
            let from = i64vec3(col, MAX_Y - 1, z + 2);
            room.apply(
                a.id,
                Action {
                    kind: Kind::Edit {
                        pitch: 0.,
                        value,
                        cell,
                    },
                    ..travel(from, 4)
                },
            )
            .unwrap();
            wire::edit(
                &mut expected,
                a.id,
                &Edit {
                    cell,
                    value,
                    grain: 0,
                },
            );
        }
        room.flush();
        assert_eq!(batch(&mut far), expected);
        let mut left = wire::batch(3);
        wire::leave(&mut left, a.id);
        assert_eq!(batch(&mut b), left);
    }
    let mut room = Room::open(&path, 999).unwrap();
    let home = room.join(wire::Hello::default());
    assert!(welcome_cells(&home).is_empty());
    let joined = room.join(wire::Hello {
        radius: 2,
        visit: Some(I64Vec2::new(x, z)),
    });
    assert_eq!(room.seed, 123);
    room.load_near(i64vec3(x, MAX_Y, z));
    for (col, material) in materials {
        let cell = i64vec3(col, MAX_Y, z);
        assert_eq!(room.world.get(cell), material);
        assert!(welcome_cells(&joined).contains(&Edit {
            cell,
            value: material.raw(),
            grain: 0,
        }));
    }
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn digging_the_bottom_block_respects_both_height_limits() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join(wire::Hello::default());
    let floor = i64vec3(HORIZONTAL_LIMIT, MIN_Y, 0);
    // Stand in the last two cells of a shaft, above natural, untouched rock.
    for y in 1..=2 {
        room.world.set_edit(floor + y * I64Vec3::Y, Block::AIR);
    }
    let dig = |level: i64| Action {
        deaths: 0,
        radius: 4,
        block: floor.with_y(level.clamp(MIN_Y, MAX_Y) + 1),
        feet: [0.5, 0., 0.5],
        yaw: 0.,
        kind: Kind::Edit {
            pitch: -FRAC_PI_2,
            value: Block::AIR.raw(),
            cell: floor.with_y(level),
        },
    };
    room.apply(a.id, dig(MIN_Y)).unwrap();
    assert_eq!(room.world.get(floor), Block::AIR);
    for y in [MIN_Y - 1, MAX_Y + 1] {
        assert_eq!(room.apply(a.id, dig(y)), Err("Block is out of reach"));
    }
    assert_eq!(
        snapshot(&room.db).unwrap(),
        [Edit {
            cell: floor,
            value: Block::AIR.raw(),
            grain: 0,
        }]
    );
}

#[test]
fn malformed_and_out_of_range_poses_never_reach_peers() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join(wire::Hello::default());
    let mut b = room.join(wire::Hello::default());
    room.flush();
    batch(&mut b);
    for (x, offset) in [
        (i64::MIN, 0.),
        (i64::MAX, 0.),
        (0, -0.5),
        (0, 1.),
        (0, f32::NAN),
    ] {
        let mut action = travel(i64vec3(x, 0, 0), 4);
        action.feet[0] = offset;
        assert_eq!(room.apply(a.id, action), Err("Invalid player position"));
    }
    room.flush();
    assert!(b.events.is_empty());
    let mut far = place([-HORIZONTAL_LIMIT, 6, 8], Block::STONE);
    far.block.x = HORIZONTAL_LIMIT;
    assert_eq!(room.apply(a.id, far), Err("Block is out of reach"));
    room.flush();
    let mut left = wire::batch(2);
    wire::leave(&mut left, a.id);
    assert_eq!(batch(&mut b), left);
    assert!(snapshot(&room.db).unwrap().is_empty());
}

#[test]
fn view_changes_replay_only_new_columns_and_keep_live_edits_ordered() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join(wire::Hello::default());
    let mut b = room.join(wire::Hello {
        radius: 2,
        visit: Some(I64Vec2::new(-65, 8)),
    });
    let target = [0, 6, 8];
    let mut edit = Edit {
        cell: target.into(),
        value: Block::WOOD.raw(),
        grain: 0,
    };
    room.apply(b.id, travel(i64vec3(-65, 6, 8), 2)).unwrap();
    room.apply(a.id, place(target, Block::WOOD)).unwrap();
    room.flush();
    batch(&mut a);
    assert!(b.events.is_empty());

    // Column -5 with radius 4 sees the edit in the one-column border,
    // but still cannot see the other player in column 0.
    room.apply(b.id, travel(i64vec3(-65, 6, 8), 4)).unwrap();
    let mut expected = wire::batch(2);
    wire::snapshot(&mut expected, &edit);
    room.apply(a.id, place(target, Block::AIR)).unwrap();
    edit.value = 0;
    wire::edit(&mut expected, a.id, &edit);
    room.apply(b.id, travel(i64vec3(-66, 6, 8), 4)).unwrap();
    room.flush();
    assert_eq!(batch(&mut b), expected);
    // Miss two edits while away. The latest removal must overwrite cached
    // terrain on re-entry, even when the player returns via a teleport.
    room.apply(b.id, travel(i64vec3(500, 6, 0), 2)).unwrap();
    room.apply(a.id, place(target, Block::AMBER)).unwrap();
    room.apply(a.id, place(target, Block::AIR)).unwrap();
    room.flush();
    assert!(b.events.is_empty());
    room.apply(b.id, travel(i64vec3(-65, 6, 8), 4)).unwrap();
    room.flush();
    let mut expected = wire::batch(2);
    wire::snapshot(&mut expected, &edit);
    assert_eq!(batch(&mut b), expected);
}

#[test]
fn coalesces_movement_and_resets_the_baseline_after_leaving_view() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut viewer = room.join(wire::Hello::default());
    let mover = room.join(wire::Hello::default());
    room.flush();
    assert_eq!(batch(&mut viewer)[3], 1);
    let initial = room.peers[&mover.id].fighter.feet.block;
    for x in 1..=4 {
        room.apply(mover.id, travel(initial.with_x(x), 4)).unwrap();
    }
    room.flush();
    let mut expected = wire::batch(2);
    wire::player(
        &mut expected,
        mover.id,
        room.peers[&mover.id].fighter.feet,
        0.,
        Some(initial),
    );
    assert_eq!(batch(&mut viewer), expected);
    room.apply(mover.id, travel(initial.with_y(500), 4))
        .unwrap();
    room.flush();
    let mut expected = wire::batch(2);
    wire::leave(&mut expected, mover.id);
    assert_eq!(batch(&mut viewer), expected);
    room.apply(mover.id, travel(initial, 4)).unwrap();
    room.flush();
    assert_eq!(batch(&mut viewer)[3], 1);
    room.flush();
    assert!(viewer.events.is_empty());
}

#[test]
fn distant_final_pose_arrives_even_if_movement_stops_between_ticks() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut viewer = room.join(wire::Hello::default());
    let mover = room.join(wire::Hello::default());
    let p = i64vec3(3 * SIDE, 6, 9);
    room.apply(mover.id, travel(p, 4)).unwrap();
    room.flush();
    assert_eq!(batch(&mut viewer)[3], 1);
    room.apply(mover.id, travel(p + I64Vec3::X, 4)).unwrap();
    for _ in 0..3 {
        room.flush();
        assert!(viewer.events.is_empty());
    }
    room.flush();
    let mut expected = wire::batch(2);
    wire::player(
        &mut expected,
        mover.id,
        room.peers[&mover.id].fighter.feet,
        0.,
        Some(p),
    );
    assert_eq!(batch(&mut viewer), expected);
}

#[test]
fn a_stalled_subscriber_cannot_block_other_players_or_silently_skip_edits() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut builder = room.join(wire::Hello::default());
    let slow = room.join(wire::Hello::default());
    for n in 0..=slow.events.max_capacity() {
        let block = if n % 2 == 0 { Block::WOOD } else { Block::AIR };
        room.apply(builder.id, place([0, 6, 8], block)).unwrap();
        room.flush();
        assert_eq!(batch(&mut builder)[3], 5);
    }
    assert!(slow.events.is_closed());
    assert_eq!(room.peers.len(), 1);
    let back = room.join(wire::Hello::default());
    assert_eq!(
        welcome_cells(&back),
        [Edit {
            cell: i64vec3(0, 6, 8),
            value: Block::WOOD.raw(),
            grain: 0,
        }]
    );
}

// A batch can include player records after combat. Decode only the dynamic
// monster list so these tests work at any view distance or terrain density.
fn roster(record: &[u8]) -> &[u8] {
    assert_eq!(record[0], 11);
    let count = u16::from_le_bytes(record[10..12].try_into().unwrap());
    &record[12..12 + usize::from(count) * 48]
}

fn roster_entry(record: &[u8], id: u32) -> Option<&[u8; 48]> {
    roster(record)
        .as_chunks::<48>()
        .0
        .iter()
        .find(|m| m[..4] == id.to_le_bytes())
}

fn roster_includes(record: &[u8], id: u32) -> bool {
    roster_entry(record, id).is_some()
}

// Seed 42 has a regular Mireling in region (1, 1), two blocks north of
// this patch of flat ground and well outside the protected crossing.
const HUNTER: Vec3 = Vec3::new(28.5, 7., 28.5);

fn wild_mireling(room: &Room) -> Option<Monster> {
    let hunter = Position::from(HUNTER);
    room.battle.sim.monsters.iter().copied().find(|m| {
        !m.projectile
            && m.kind == 0
            && m.feet.relative_to(hunter.block).distance(hunter.offset) < 5.
    })
}

fn swing_at(m: Monster) -> Action {
    let hunter = Position::from(HUNTER);
    let eye = Player::new(hunter).eye();
    let dir = m.feet.relative_to(eye.block) - eye.offset + Vec3::Y * (0.5 * m.height());
    Action {
        yaw: dir.x.atan2(-dir.z),
        kind: Kind::Strike {
            pitch: dir.y.atan2(dir.with_y(0.).length()),
        },
        ..travel(hunter.block, 4)
    }
}

fn assert_spawn_banks_clear(room: &Room) {
    for monster in &room.battle.sim.monsters {
        for side in [false, true] {
            let delta = monster.feet.relative_to(I64Vec3::ZERO) - spawn(side);
            assert!(
                delta.with_y(0.).length() > SPAWN_RADIUS + monster.radius(),
                "{monster:?}"
            );
        }
    }
}

#[test]
fn opposite_spawn_banks_stay_clear_but_share_distant_roaming_monsters() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut south = room.join(wire::Hello::default());
    let mut north = room.join(wire::Hello::default());
    for (id, side) in [(south.id, false), (north.id, true)] {
        let feet = Position::from(spawn(side));
        room.apply(id, travel(feet.block, 4)).unwrap();
    }
    room.advance_combat(0.05);
    assert_spawn_banks_clear(&room);
    room.flush();
    let initial = batch(&mut south);
    let other = batch(&mut north);
    let shared: Vec<_> = room
        .battle
        .sim
        .monsters
        .iter()
        .filter(|m| roster_includes(&initial[3..], m.id) && roster_includes(&other[3..], m.id))
        .map(|m| m.id)
        .collect();
    assert!(!shared.is_empty());
    let entry = |packet: &[u8], id| *roster_entry(&packet[3..], id).unwrap();
    for &id in &shared {
        assert_eq!(entry(&initial, id), entry(&other, id));
    }

    // Neither player moves or provokes a monster. Compare each broadcast
    // by ID because the two view circles include different distant homes.
    let mut moved = vec![false; shared.len()];
    for _ in 0..40 {
        for _ in 0..2 {
            room.advance_combat(0.05);
            assert_spawn_banks_clear(&room);
        }
        room.flush();
        if south.events.is_empty() && north.events.is_empty() {
            continue;
        }
        let a = batch(&mut south);
        let b = batch(&mut north);
        assert_eq!((a[4], b[4]), (10, 10));
        for (i, &id) in shared.iter().enumerate() {
            let pose = entry(&a, id);
            assert_eq!(pose, entry(&b, id));
            // Compare cells and offsets only, ignoring head turns.
            moved[i] |= pose[8..44] != entry(&initial, id)[8..44];
        }
    }
    assert!(moved.into_iter().all(|m| m));
}

#[test]
fn shared_strikes_are_aimed_rate_limited_and_credited_once() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join(wire::Hello::default());
    let mut b = room.join(wire::Hello::default());
    let hunter = Position::from(HUNTER);
    room.advance_combat(0.05);
    assert!(room.battle.sim.monsters.is_empty()); // Both still loading.
    for session in [&a, &b] {
        room.apply(session.id, travel(hunter.block, 4)).unwrap();
    }
    for _ in 0..2 {
        room.advance_combat(0.05);
    }
    room.flush();
    // Both players share one five-by-five terrain area.
    assert_eq!(room.battle.terrain.len(), 25);
    let living = wild_mireling(&room).unwrap();
    let id = living.id;
    for session in [&mut a, &mut b] {
        let first = batch(session);
        assert_eq!(&first[3..13], &[11, 10, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(roster_includes(&first[3..], id));
    }
    let strike = |pitch| Action {
        kind: Kind::Strike { pitch },
        ..travel(hunter.block, 4)
    };
    assert!(room.apply(a.id, strike(f32::NAN)).is_err());
    room.apply(a.id, strike(1.)).unwrap(); // Miss.
    for expected in (0..living.health).rev() {
        // Both players see the same monster. A second instantaneous input
        // should neither deal an extra point nor give the attacker a hit.
        let m = wild_mireling(&room).unwrap();
        room.apply(a.id, swing_at(m)).unwrap();
        room.apply(a.id, swing_at(m)).unwrap();
        room.advance_combat(0.05);
        room.flush();
        let local = batch(&mut a);
        let remote = batch(&mut b);
        assert_eq!(&local[3..6], &[12, 0, 11]);
        assert_eq!(remote[3], 11);
        assert_eq!(roster(&local[5..]), roster(&remote[3..]));
        // The fatal hit changes health, preserving appearance and identity.
        let seen = roster_entry(&remote[3..], id).unwrap();
        assert_eq!(seen[4], living.kind | living.variant << 2);
        assert_eq!(seen[5], expected);
        assert_eq!(wild_mireling(&room).unwrap().health, expected);
        for _ in 0..9 {
            room.advance_combat(0.05);
            room.flush();
            while a.events.try_recv().is_ok() {}
            while b.events.try_recv().is_ok() {}
        }
    }
    let body = wild_mireling(&room).unwrap();
    room.apply(b.id, swing_at(body)).unwrap();
    assert_eq!(room.peers[&a.id].fighter.kills, 1);
    assert_eq!(room.peers[&b.id].fighter.kills, 0);
}

#[test]
fn patrol_and_chase_terrain_tracks_both_edges_inside_one_column() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let player = room.join(wire::Hello::default());
    // Keep the entire walk inside one column at negative and positive
    // coordinates too large for a floating point world position.
    let start = i64vec3(1 << 60, 6, -(1 << 60));
    for (x, z, count) in [(8, 8, 25), (0, 8, 30), (0, 15, 36), (15, 0, 36), (8, 8, 25)] {
        let feet = start + i64vec3(x, 0, z);
        room.apply(player.id, travel(feet, 2)).unwrap();
        room.advance_combat(0.05);
        assert_eq!(room.battle.terrain.len(), count);
        for offset in [-34, -32, -24, 24, 32, 34] {
            for axis in [I64Vec3::X, I64Vec3::Z] {
                assert!(room.world.is_loaded(column(feet + axis * offset)));
            }
        }
    }
    // The extra columns needed at the corners are evicted on returning
    // to the middle, even though the player's view didn't change.
    for axis in [I64Vec2::X, I64Vec2::Y] {
        for side in [-3, 3] {
            assert!(!room.world.is_loaded(column(start) + axis * side));
        }
    }
}

#[test]
fn distant_homes_follow_each_view_without_loading_their_terrain() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut short = room.join(wire::Hello::default());
    let mut long = room.join(wire::Hello::default());
    let spawn = Position::from(spawn(false));
    room.apply(short.id, travel(spawn.block, 2)).unwrap();
    room.apply(long.id, travel(spawn.block, 8)).unwrap();
    room.advance_combat(0.05);
    room.flush();
    let near = batch(&mut short);
    let far = batch(&mut long);
    let distant = *room
        .battle
        .sim
        .monsters
        .iter()
        .find(|m| {
            let distance = m.feet.relative_to(spawn.block).distance(spawn.offset);
            (72.0..120.0).contains(&distance)
        })
        .unwrap();
    assert!(!roster_includes(&near[3..], distant.id));
    let first = roster_entry(&far[3..], distant.id).unwrap();
    // A longer view doesn't expand the shared collision area.
    assert_eq!(room.battle.terrain.len(), 30);
    assert!(!room.world.is_loaded(column(distant.feet.block)));

    // Increase the shorter view without moving. The same resident should
    // be present immediately, even though its terrain is still distant.
    room.apply(short.id, travel(spawn.block, 8)).unwrap();
    // Looking down from high ground does not shrink the horizontal view.
    let mut high = room.join(wire::Hello::default());
    let overlook = spawn.block.with_y(distant.feet.block.y + 120);
    room.apply(high.id, travel(overlook, 8)).unwrap();
    for _ in 0..2 {
        room.advance_combat(0.05);
    }
    room.flush();
    let updated = batch(&mut short);
    let pacing = roster_entry(&updated[3..], distant.id).unwrap();
    assert_eq!(
        roster_entry(&batch(&mut high)[3..], distant.id),
        Some(pacing)
    );
    assert_ne!(pacing[8..44], first[8..44]);
    assert!(!room.world.is_loaded(column(distant.feet.block)));
    // Crossing into its region activates collision without changing its ID.
    let close = distant.feet.block + I64Vec3::X * 3;
    room.apply(short.id, travel(close, 2)).unwrap();
    for _ in 0..2 {
        room.advance_combat(0.05);
    }
    room.flush();
    assert!(room.world.is_loaded(column(distant.feet.block)));
    assert!(roster_includes(&batch(&mut short)[3..], distant.id));
}

#[test]
fn bodies_last_two_minutes_and_respawns_take_five_across_disconnects_and_restarts() {
    let path = std::env::temp_dir().join(format!("voxel42-respawn-{}.sqlite3", std::process::id()));
    let start = Position::from(HUNTER);
    let (living, body, ready) = {
        // Reopening a valid world must initialize a missing timer table.
        let room = Room::open(&path, 42).unwrap();
        room.db
            .execute_batch(
                "DROP TABLE monster_respawns;
                 INSERT INTO edits(x,y,z,value) VALUES (0,6,8,1);",
            )
            .unwrap();
        drop(room);
        let mut room = Room::open(&path, 99).unwrap();
        let a = room.join(wire::Hello::default());
        assert_eq!(room.seed, 42);
        assert_eq!(welcome_cells(&a).len(), 1);
        room.apply(a.id, travel(start.block, 4)).unwrap();
        room.advance_combat(0.05);
        let m = wild_mireling(&room).unwrap();
        let before = unix_ms();
        for _ in 0..m.health {
            let target = wild_mireling(&room).unwrap();
            room.apply(a.id, swing_at(target)).unwrap();
            for _ in 0..9 {
                room.advance_combat(0.05);
            }
        }
        let ready = room
            .db
            .query_row(
                "SELECT ready_ms FROM monster_respawns
                 WHERE region_x=1 AND region_z=1 AND kind=0",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap() as u64;
        assert!((before + 300_000..=unix_ms() + 300_000).contains(&ready));
        // Let the collapse finish before comparing its resting pose.
        room.battle.sim.set_time_ms(ready - 299_000);
        room.advance_combat(0.05);
        let body = wild_mireling(&room).unwrap();
        assert_eq!(body.health, 0);
        assert_eq!(body.variant, m.variant);
        room.leave(a.id);
        room.advance_combat(0.05);
        let b = room.join(wire::Hello::default());
        room.apply(b.id, travel(start.block, 4)).unwrap();
        room.advance_combat(0.05);
        assert_eq!(wild_mireling(&room).unwrap().health, 0);
        (m, body, ready)
    };
    let mut room = Room::open(&path, 123).unwrap();
    let mut p = room.join(wire::Hello::default());
    room.apply(p.id, travel(start.block, 4)).unwrap();
    room.battle.sim.set_time_ms(ready - 180_001);
    room.advance_combat(0.05);
    room.flush();
    let restored = wild_mireling(&room).unwrap();
    assert_eq!(restored.feet, body.feet);
    assert_eq!(restored.yaw, body.yaw);
    assert_eq!(restored.variant, body.variant);
    assert_eq!(restored.health, 0);
    assert_eq!(
        roster_entry(&batch(&mut p)[3..], restored.id).unwrap()[5],
        0
    );
    room.battle.sim.set_time_ms(ready - 180_000);
    for _ in 0..2 {
        room.advance_combat(0.05);
    }
    room.flush();
    assert!(!roster_includes(&batch(&mut p)[3..], restored.id));
    assert!(wild_mireling(&room).is_none());
    room.battle.sim.set_time_ms(ready - 1);
    room.advance_combat(0.05);
    assert!(wild_mireling(&room).is_none());
    room.battle.sim.set_time_ms(ready);
    room.advance_combat(0.05);
    let returned = wild_mireling(&room).unwrap();
    assert_eq!(returned.feet, living.feet);
    assert_eq!(returned.health, living.max_health());
    assert_eq!(returned.variant, living.variant);
    room.battle.maintain(&room.db, ready).unwrap();
    let count: u32 = room
        .db
        .query_row("SELECT count(*) FROM monster_respawns", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn old_crossing_deaths_cannot_restore_a_body_or_spawn_a_replacement() {
    let mut room = Room::open(":memory:", 42).unwrap();
    // A previous build saved a fallen Mireling at (2, 6, 8) beside spawn.
    // Its two-minute body timer and five-minute respawn timer are both live.
    let ready = unix_ms() + 290_000;
    let pose = [2, 6, 8, 0, 0, 0, 0, 0].map(i64::to_le_bytes);
    room.db
        .execute(
            "INSERT INTO monster_respawns VALUES (0,0,0,?1,?2)",
            (ready as i64, pose.as_flattened()),
        )
        .unwrap();
    room.battle = Battle::open(&room.db, unix_ms()).unwrap();
    let player = room.join(wire::Hello::default());
    let feet = Position::from(spawn(false));
    room.apply(player.id, travel(feet.block, 4)).unwrap();
    for now in [unix_ms(), ready] {
        room.battle.sim.set_time_ms(now);
        room.advance_combat(0.05);
        assert_spawn_banks_clear(&room);
    }
}

#[test]
fn upgrading_existing_deadlines_does_not_invent_a_body_or_reset_the_timer() {
    let mut room = Room::open(":memory:", 42).unwrap();
    room.db
        .execute_batch("ALTER TABLE monster_respawns DROP COLUMN death_pose")
        .unwrap();
    let ready = unix_ms() + 100_000;
    room.db
        .execute(
            "INSERT INTO monster_respawns VALUES (1,1,0,?1)",
            [ready as i64],
        )
        .unwrap();
    room.battle = Battle::open(&room.db, unix_ms()).unwrap();
    let p = room.join(wire::Hello::default());
    room.apply(p.id, travel(Position::from(HUNTER).block, 4))
        .unwrap();
    room.advance_combat(0.05);
    assert!(wild_mireling(&room).is_none());
    room.battle.sim.set_time_ms(ready);
    room.advance_combat(0.05);
    assert!(wild_mireling(&room).unwrap().health > 0);
}

#[test]
fn distant_monsters_and_unchanged_rosters_do_not_generate_traffic() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut p = room.join(wire::Hello::default());
    // Directly above the wild Mireling, beyond the vertical view limit.
    room.apply(
        p.id,
        travel(Position::from(HUNTER).block.with_y(MAX_Y - 2), 4),
    )
    .unwrap();
    room.advance_combat(0.05);
    room.flush();
    let mut expected = wire::batch(1);
    wire::combat(
        &mut expected,
        &room.peers[&p.id].fighter,
        std::iter::empty(),
    );
    assert_eq!(batch(&mut p), expected);
    for _ in 0..4 {
        room.advance_combat(0.05);
        room.flush();
        assert!(p.events.is_empty());
    }
}

#[test]
fn death_restores_hearts_at_safe_spawn_and_ignores_stale_inputs() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut player = room.join(wire::Hello::default());
    let id = player.id;
    let home = Position::from(spawn(false));
    let remote = i64vec3(3079, 9, 1032);
    room.apply(id, travel(remote, 4)).unwrap();
    room.advance_combat(0.05);
    room.flush();
    let first = batch(&mut player);
    assert_eq!(first[4], 10);
    // Block the normal spawn after the player left its subscription.
    room.world.set_edit(home.block, Block::STONE);
    room.peers.get_mut(&id).unwrap().fighter.hearts = 1;
    let monster = room
        .battle
        .sim
        .monsters
        .iter()
        .min_by_key(|m| (m.feet.block - remote).length_squared())
        .unwrap()
        .feet;
    room.apply(
        id,
        Action {
            feet: monster.offset.to_array(),
            ..travel(monster.block, 4)
        },
    )
    .unwrap();
    for _ in 0..120 {
        room.advance_combat(0.05);
        room.flush();
        if room.peers[&id].fighter.deaths == 1 {
            break;
        }
        while player.events.try_recv().is_ok() {}
    }
    let revived = room.peers[&id].fighter;
    assert_eq!((revived.deaths, revived.hearts), (1, 10));
    assert_ne!(revived.feet.block, home.block);
    assert_eq!(revived.feet, Position::from(room.world.safe_spawn(false)));
    let mut expected = wire::batch(1);
    wire::snapshot(
        &mut expected,
        &Edit {
            cell: home.block,
            value: Block::STONE.raw(),
            grain: 0,
        },
    );
    wire::combat(&mut expected, &revived, std::iter::empty());
    assert_eq!(batch(&mut player), expected);
    for kind in [
        Kind::Move,
        Kind::Strike { pitch: 0. },
        Kind::Edit {
            pitch: 0.,
            value: 0,
            cell: remote,
        },
    ] {
        room.apply(
            id,
            Action {
                kind,
                ..travel(remote, 4)
            },
        )
        .unwrap();
        assert_eq!(room.peers[&id].fighter.feet, revived.feet);
    }
    room.apply(
        id,
        Action {
            deaths: 1,
            ..travel(remote, 4)
        },
    )
    .unwrap();
    assert_eq!(room.peers[&id].fighter.feet.block, remote);
    room.leave(id);
    room.advance_combat(0.05);
    assert!(room.battle.terrain.is_empty());
    assert!(!room.world.is_loaded(column(remote)));
}
