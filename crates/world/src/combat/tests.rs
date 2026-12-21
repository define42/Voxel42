use super::*;
use crate::{Block, spawn};
use glam::{I64Vec3, i64vec2, i64vec3};

const DT: f32 = 0.05;

fn valley() -> World {
    let mut world = World::seeded(42);
    for x in -1..=0 {
        for z in -1..=0 {
            world.load_column(i64vec2(x, z));
        }
    }
    world
}

fn direction(player: &Fighter, monster: &Monster) -> Vec3 {
    let eye = Player::new(player.feet).eye();
    monster.feet.relative_to(eye.block) - eye.offset + Vec3::Y * monster.height() * 0.55
}

fn crossing(sim: &Combat) -> impl Iterator<Item = &Monster> {
    sim.monsters
        .iter()
        .filter(|m| !m.projectile && m.health > 0 && encounters::region(m.feet.block) == [0, 0])
}

fn starter(sim: &Combat, kind: u8) -> Monster {
    *crossing(sim).find(|m| m.kind == kind).unwrap()
}

#[test]
fn starter_trio_is_shared_and_both_spawns_are_safe() {
    for world in [valley(), World::islands()] {
        let mut sim = Combat::default();
        let mut players: Vec<_> = (0..32)
            .map(|i| Fighter::new(i, spawn(i % 2 == 1).into()))
            .collect();
        // Aiming from the bank reaches all three home positions. A
        // roaming creature may later pass behind cover or out of range.
        sim.step(&world, &mut players, DT);
        let homes: Vec<_> = crossing(&sim).copied().collect();
        let eye = Player::new(players[0].feet).eye();
        for (i, monster) in crossing(&sim).enumerate() {
            assert_eq!(monster.kind as usize, i);
            let dir = direction(&players[0], monster);
            let hit = aim(&world, eye, dir, &sim.monsters, 10.);
            assert_eq!(
                hit.map(|(m, _)| m.id),
                Some(monster.id),
                "seed {:?}, {monster:?}",
                world.seed()
            );
        }
        let mut moved = [false; 3];
        for _ in 0..300 {
            sim.step(&world, &mut players, DT);
            assert_eq!(crossing(&sim).count(), 3);
            for (i, body) in crossing(&sim).enumerate() {
                let home = homes[i];
                assert_eq!(body.id, home.id);
                let d = body.feet.relative_to(home.feet.block) - home.feet.offset;
                moved[i] |= d.with_y(0.).length() > 0.3;
            }
            assert!(players.iter().all(|p| p.hearts == 10 && p.deaths == 0));
        }
        assert_eq!(moved, [true; 3]);
    }
}

#[test]
fn all_nine_ember_isles_residents_roam_near_their_fixed_homes() {
    let world = World::islands();
    let mut players = [Fighter::new(1, spawn(false).into())];
    players[0].view = 8;
    let mut sim = Combat::default();
    sim.step(&world, &mut players, DT);
    let sites: Vec<_> = sim.monsters.iter().map(|m| (m.kind, m.feet)).collect();
    assert_eq!(sites.len(), 9, "{sites:?}");
    for kind in 0..3 {
        assert_eq!(sites.iter().filter(|(k, _)| *k == kind).count(), 3);
    }
    let mut furthest = [0f32; 9];
    for _ in 0..200 {
        sim.step(&world, &mut players, DT);
        assert_eq!(sim.monsters.len(), sites.len());
        for (i, &(kind, home)) in sites.iter().enumerate() {
            let m = sim.monsters[i];
            assert_eq!(m.kind, kind);
            let d = m.feet.relative_to(home.block) - home.offset;
            let radii = if encounters::region(home.block) == [0, 0] {
                [4., 6., 8.]
            } else {
                [12., 16., 24.]
            };
            assert!(d.with_y(0.).length() <= radii[kind as usize]);
            furthest[i] = furthest[i].max(d.with_y(0.).length());
        }
    }
    assert!(furthest.iter().all(|d| *d > 0.25), "{furthest:?}");
    sim.step(&world, &mut [], DT);
    sim.step(&world, &mut players, DT);
    assert!(
        sites
            .iter()
            .copied()
            .eq(sim.monsters.iter().map(|m| (m.kind, m.feet)))
    );
}

#[test]
fn shared_strikes_respect_independent_cooldowns_and_only_credit_one_kill() {
    let world = valley();
    let mut players = [
        Fighter::new(1, spawn(false).into()),
        Fighter::new(2, spawn(false).into()),
    ];
    let mut sim = Combat::default();
    sim.step(&world, &mut players, DT);
    let frog = starter(&sim, 0);
    let dir = direction(&players[0], &frog);
    assert_eq!(sim.strike(&world, &mut players[0], dir), Some(0));
    assert_eq!(sim.strike(&world, &mut players[0], dir), None);
    assert_eq!(sim.strike(&world, &mut players[1], dir), Some(0));
    assert_eq!(starter(&sim, 0).health, 1);
    for _ in 0..9 {
        sim.step(&world, &mut players, DT);
    }
    assert_eq!(sim.strike(&world, &mut players[1], dir), Some(0));
    assert_eq!(sim.strike(&world, &mut players[0], dir), None);
    assert_eq!(players.map(|p| p.kills), [0, 1]);
    assert_eq!(crossing(&sim).count(), 2);
    let death = sim.take_kill().unwrap();
    let (home, ready) = (death.home, death.ready_ms);
    let fallen = sim.monsters.iter().find(|m| m.id == frog.id).unwrap();
    assert_eq!(fallen.health, 0);
    assert_eq!(fallen.hurt, 1.);
    assert_eq!(fallen.feet.block, frog.feet.block);
    assert!(sim.take_kill().is_none());
    assert_eq!(ready, sim.now_ms + RESPAWN_MS);
    assert_eq!(
        home,
        HomeId {
            x: 0,
            z: 0,
            kind: 0
        }
    );
    let killed_at = sim.now_ms;
    // Evict the whole area, then come back just before the deadline.
    sim.step(&world, &mut [], DT);
    assert!(sim.packs.is_empty());
    sim.set_time_ms(killed_at + 119_999);
    sim.step(&world, &mut players, DT);
    let fallen = sim.monsters.iter().find(|m| m.id == frog.id).unwrap();
    assert_eq!(fallen.hurt, 0.);
    assert_eq!(fallen.feet, death.body.feet);
    assert_eq!(sim.strike(&world, &mut players[0], dir), None);
    assert_eq!(players.map(|p| p.kills), [0, 1]);
    sim.set_time_ms(killed_at + 120_000);
    sim.step(&world, &mut players, DT);
    assert!(!sim.monsters.iter().any(|m| m.id == frog.id));
    assert_eq!(crossing(&sim).count(), 2);
    sim.set_time_ms(killed_at + 299_999);
    sim.step(&world, &mut players, DT);
    assert_eq!(crossing(&sim).count(), 2);
    sim.set_time_ms(killed_at + 300_000);
    sim.step(&world, &mut players, DT);
    assert_eq!(crossing(&sim).count(), 3);
    let revived = starter(&sim, 0);
    assert_ne!(revived.id, frog.id);
    assert_eq!(revived.feet, frog.feet);
    assert_eq!(revived.health, BASE_HEALTH[0]);
}

#[test]
fn a_solo_player_can_hunt_every_species() {
    let world = valley();
    for (i, feet) in [spawn(false), spawn(true), vec3(-2.5, 6., 8.)]
        .into_iter()
        .enumerate()
    {
        let mut players = [Fighter::new(1, feet.into())];
        let mut sim = Combat::default();
        sim.step(&world, &mut players, DT);
        let maximum = starter(&sim, i as u8).max_health();
        assert_eq!(maximum, [3, 8, 3][i]);
        let mut hits = 0;
        // Hold attack and keep aiming as the monster retreats and returns.
        for _ in 0..500 {
            sim.step(&world, &mut players, DT);
            let dir = direction(&players[0], &starter(&sim, i as u8));
            if let Some(kind) = sim.strike(&world, &mut players[0], dir) {
                assert_eq!(kind, i as u8);
                hits += 1;
            }
            if players[0].kills != 0 {
                break;
            }
        }
        assert_eq!(
            hits,
            maximum,
            "{:?} vs {:?}",
            players[0],
            crossing(&sim).find(|m| m.kind == i as u8)
        );
        assert_eq!(players[0].kills, 1);
        assert!(crossing(&sim).all(|m| m.kind as usize != i));
    }
}

#[test]
fn lethal_damage_restores_hearts_and_grants_respawn_protection() {
    let world = valley();
    let mut players = [Fighter::new(1, vec3(4.5, 6., 8.5).into())];
    let mut sim = Combat::default();
    for _ in 0..300 {
        sim.step(&world, &mut players, DT);
        if players[0].deaths != 0 {
            break;
        }
    }
    assert_eq!(players[0].deaths, 1);
    assert_eq!(players[0].hearts, HEARTS);
    for _ in 0..75 {
        sim.step(&world, &mut players, DT);
        assert_eq!(players[0].hearts, HEARTS);
    }
    players[0].feet = spawn(false).into();
    for _ in 0..250 {
        sim.step(&world, &mut players, DT);
    }
    assert_eq!(players[0].deaths, 1);
    assert_eq!(players[0].hearts, HEARTS);
}

#[test]
fn solid_blocks_stop_melee_in_both_directions() {
    let mut world = valley();
    let mut players = [Fighter::new(1, vec3(4.35, 6., 7.85).into())];
    let mut sim = Combat::default();
    // Keep the Mireling within melee reach on its side of the wall.
    // It would otherwise be free to patrol around the end of the wall.
    for x in 0..=3 {
        for z in 6..=9 {
            world.set(i64vec3(x, 5, z), Block::STONE);
            if x == 0 || x == 3 || z == 6 || z == 9 {
                for y in 6..8 {
                    world.set(i64vec3(x, y, z), Block::STONE);
                }
            }
        }
    }
    for _ in 0..100 {
        sim.step(&world, &mut players, DT);
    }
    assert_eq!(players[0].hearts, HEARTS);
    let dir = direction(&players[0], &starter(&sim, 0));
    assert_eq!(sim.strike(&world, &mut players[0], dir), None);
    for y in 6..8 {
        for z in 7..=8 {
            world.set(i64vec3(3, y, z), Block::AIR);
        }
    }
    assert_eq!(sim.strike(&world, &mut players[0], dir), Some(0));
    // The pacing Mireling may now have to approach the opening.
    for _ in 0..12 {
        sim.step(&world, &mut players, DT);
        if players[0].hearts != HEARTS {
            break;
        }
    }
    assert_eq!(players[0].hearts, HEARTS - 1);
}

#[test]
fn targeting_uses_local_offsets_and_ignores_foliage_and_water() {
    let mut world = World::default();
    let origin = i64vec3(1 << 60, 12, -(1 << 60));
    let eye = Position::new(origin, Vec3::splat(0.5));
    let near = Monster {
        id: 2,
        variant: 0,
        projectile: false,
        kind: 0,
        feet: Position::new(origin, vec3(3.5, 0., 0.5)),
        yaw: 0.,
        health: 1,
        attack: 0.,
        hurt: 0.,
    };
    let far = Monster {
        id: 3,
        feet: Position::new(origin, vec3(6.5, 0., 0.5)),
        ..near
    };
    world.set(origin + I64Vec3::X, Block::FLOWER);
    world.set(origin + I64Vec3::X * 2, Block::WATER);
    assert!(target(&world, eye, Vec3::ZERO, &[near]).is_none());
    assert!(target(&world, eye, Vec3::X, &[far]).is_none());
    let monsters = [far];
    let (seen, distance) = aim(&world, eye, Vec3::X, &monsters, 10.).unwrap();
    assert_eq!(seen.id, far.id);
    assert!((distance - 5.4).abs() < 1e-5);
    assert_eq!(
        target(&world, eye, Vec3::X, &[far, near]).unwrap().id,
        near.id
    );
    world.set(origin + I64Vec3::X, Block::STONE);
    assert!(aim(&world, eye, Vec3::X, &[far, near], 10.).is_none());
}

#[test]
fn cinderhorn_signals_a_charge_that_can_be_dodged() {
    let mut world = World::seeded(42);
    for x in -3..=10 {
        for z in -4..=11 {
            world.set(i64vec3(x, 5, z), Block::STONE);
        }
    }
    for dodge in [false, true] {
        let mut sim = Combat::default();
        let mut players = [Fighter::new(1, spawn(false).into())];
        for _ in 0..45 {
            sim.step(&world, &mut players, DT);
        }
        sim.packs.get_mut(&[0, 0]).unwrap().slots[1]
            .live
            .as_mut()
            .unwrap()
            .force_pursuit();
        let start = starter(&sim, 1).feet;
        players[0].feet = Position::new(start.block, start.offset + Vec3::X * 5.);
        for _ in 0..10 {
            sim.step(&world, &mut players, DT);
        }
        assert_eq!(starter(&sim, 1).feet, start);
        assert!(starter(&sim, 1).attack > 0.8);
        if dodge {
            players[0].feet.block.z -= 3;
        }
        for _ in 0..12 {
            sim.step(&world, &mut players, DT);
        }
        let run = starter(&sim, 1).feet.relative_to(start.block) - start.offset;
        assert!(run.x > 2.8 && run.z.abs() < 0.01);
        assert_eq!(players[0].hearts, if dodge { 10 } else { 8 });
    }
}

#[test]
fn distant_homes_are_visible_before_approach_and_independent_of_entry_direction() {
    let mut world = World::seeded(42);
    // Opposite sides of a region, beyond the old 32-block cutoff.
    let mut west = Fighter::new(1, vec3(-24.5, 6., 0.5).into());
    let mut east = Fighter::new(2, vec3(63.5, 6., 0.5).into());
    west.view = 4;
    east.view = 4;
    let mut sim = Combat::default();
    let wild = |sim: &Combat| {
        *sim.monsters
            .iter()
            .find(|m| encounters::region(m.feet.block) == [1, 0])
            .unwrap()
    };
    sim.step(&world, &mut [west], DT);
    let first = wild(&sim);
    assert_eq!(world.loaded_columns().count(), 0);
    assert_eq!(first.feet, vec3(19.5, 6., 0.5).into());
    sim.step(&world, &mut [east, west], DT);
    assert_eq!(wild(&sim).id, first.id);
    assert_eq!(sim.monsters.iter().filter(|m| m.id == first.id).count(), 1);
    for _ in 0..15 {
        sim.step(&world, &mut [west, east], DT);
    }
    let moved = wild(&sim);
    assert!((moved.feet.relative_to(first.feet.block) - first.feet.offset).length() > 0.1);
    assert_eq!(world.loaded_columns().count(), 0);
    sim.step(&world, &mut [], DT);
    sim.step(&world, &mut [east], DT);
    assert_eq!(wild(&sim).feet, first.feet);
    let mut walker = [east];
    let id = wild(&sim).id;
    world.load_column(i64vec2(1, 0));
    let mut last = first.feet;
    for x in (33..=63).rev() {
        walker[0].feet.block.x = x;
        sim.step(&world, &mut walker, DT);
        let seen = wild(&sim);
        assert_eq!(
            (seen.kind, seen.id, seen.variant),
            (first.kind, id, first.variant)
        );
        let offset = seen.feet.relative_to(first.feet.block) - first.feet.offset;
        assert!(offset.with_y(0.).length() <= [12., 16., 24.][seen.kind as usize]);
        let motion = seen.feet.relative_to(last.block) - last.offset;
        assert!(motion.length() < 0.15, "{motion:?}");
        last = seen.feet;
    }
}

#[test]
fn a_wild_riftwing_returns_home_instead_of_to_its_death_position() {
    let mut world = World::seeded(42);
    world.load_column(i64vec2(1, -2));
    let mut sim = Combat::default();
    let mut players = [Fighter::new(1, vec3(28.5, 6., -9.5).into())];
    let riftwing = |sim: &Combat| {
        sim.monsters
            .iter()
            .find(|m| m.health > 0 && !m.projectile && encounters::region(m.feet.block) == [1, -1])
            .copied()
    };
    sim.step(&world, &mut players, DT);
    sim.packs.get_mut(&[1, -1]).unwrap().slots[0]
        .live
        .as_mut()
        .unwrap()
        .force_pursuit();
    let resident = riftwing(&sim).unwrap();
    assert_eq!(resident.kind, 2);
    let home = resident.feet;
    players[0].feet = Position::new(home.block, home.offset + vec3(0., -1., 4.));
    players[0].immunity = 0.;
    for _ in 0..resident.health {
        for _ in 0..10 {
            sim.step(&world, &mut players, DT);
        }
        let target = riftwing(&sim).unwrap();
        assert!(target.feet.block.z > home.block.z);
        let dir = direction(&players[0], &target);
        assert_eq!(sim.strike(&world, &mut players[0], dir), Some(2));
    }
    let death = sim.take_kill().unwrap();
    let ready = death.ready_ms;
    assert_ne!(death.body.feet.block.z, home.block.z);
    assert_eq!(death.body.variant, resident.variant);
    assert_eq!(death.body.health, 0);
    let killed_at = sim.now_ms;
    let mut reloaded = Combat::default();
    reloaded.set_time_ms(killed_at + 60_000);
    reloaded.restore_death(Death::unpack(death.pack()).unwrap());
    reloaded.step(&world, &mut players, DT);
    let body = reloaded.monsters.iter().find(|m| m.health == 0).unwrap();
    assert_eq!(body.feet, death.body.feet);
    assert_eq!(body.yaw, death.body.yaw);
    assert_eq!(body.variant, death.body.variant);
    assert!(riftwing(&reloaded).is_none());
    reloaded.set_time_ms(killed_at + 120_000);
    reloaded.step(&world, &mut players, DT);
    assert!(reloaded.corpses.is_empty());
    assert!(riftwing(&reloaded).is_none());
    assert!(riftwing(&sim).is_none());
    sim.set_time_ms(ready);
    sim.step(&world, &mut players, DT);
    let returned = riftwing(&sim).unwrap();
    assert_eq!(returned.feet, home);
    assert_eq!(returned.health, resident.health);
    assert_eq!(returned.variant, resident.variant);
}

#[test]
fn a_blocked_home_waits_in_place_even_after_eviction() {
    let mut world = valley();
    let mut sim = Combat::default();
    let mut players = [Fighter::new(1, spawn(false).into())];
    let home = HomeId {
        x: 0,
        z: 0,
        kind: 0,
    };
    sim.set_time_ms(1_000);
    sim.restore_cooldown(home, 250);
    sim.step(&world, &mut players, DT);
    let frog = Position::from(vec3(2.35, 6., 7.85));
    // A block overlapping only the edge of its body also prevents a spawn.
    let cell = frog.block + I64Vec3::Z;
    world.set_edit(cell, Block::STONE);
    world.unload_column(i64vec2(0, 0));
    sim.set_time_ms(1_250);
    sim.step(&world, &mut players, DT);
    assert!(crossing(&sim).all(|m| m.kind != 0));
    world.load_column(i64vec2(0, 0));
    world.set_edit(cell, Block::AIR);
    players[0].feet = frog;
    sim.step(&world, &mut players, DT);
    assert!(crossing(&sim).all(|m| m.kind != 0));
    players[0].feet = spawn(false).into();
    sim.step(&world, &mut players, DT);
    assert_eq!(starter(&sim, 0).feet, frog);
}

#[test]
fn changing_view_distance_keeps_nearby_homes_stable_at_64_bit_coordinates() {
    let world = World::seeded(42);
    let origin = i64vec3(1 << 60, 12, -(1 << 60));
    let mut players = [Fighter::new(1, Position::new(origin, vec3(0.5, 0., 0.5)))];
    let mut sim = Combat::default();
    sim.step(&world, &mut players, DT);
    let initial = sim.monsters.clone();
    assert!(!initial.is_empty());
    players[0].view = 8;
    sim.step(&world, &mut players, DT);
    assert!(sim.monsters.len() > initial.len());
    for a in initial {
        let b = sim.monsters.iter().find(|m| m.id == a.id).unwrap();
        assert_eq!(b.feet.block, a.feet.block);
        assert_eq!((b.kind, b.variant), (a.kind, a.variant));
        let travel = (b.feet.relative_to(a.feet.block) - a.feet.offset).length();
        assert!((travel - 0.4 * DT).abs() < 1e-5, "{travel:?}");
    }
    players[0].view = 2;
    players[0].feet.block.x += 1024;
    sim.step(&world, &mut players, DT);
    assert!(sim.packs.len() <= 25);
    assert!(
        sim.monsters
            .iter()
            .all(|m| m.feet.block.x.abs_diff(origin.x) > 900)
    );
    assert_eq!(world.loaded_columns().count(), 0);
}

#[test]
fn size_controls_health_aim_and_passage_through_narrow_gaps() {
    let mut world = World::default();
    let mut sim = Combat::default();
    sim.step(&valley(), &mut [Fighter::new(1, spawn(false).into())], DT);
    for kind in 0..3 {
        let template = starter(&sim, kind);
        let variants = [1, 0, 2, 3].map(|size| Monster {
            variant: size,
            ..template
        });
        for [small, large] in variants.array_windows() {
            assert!(small.max_health() < large.max_health());
            assert!(small.height() < large.height());
            assert!(small.radius() < large.radius());
        }
    }
    let body = starter(&sim, 0);
    let mut frog = Monster {
        feet: vec3(0.5, 6., 0.5).into(),
        variant: 1,
        ..body
    };
    let eye = Position::from(vec3(-2., 7., 0.5));
    assert!(target(&world, eye, Vec3::X, &[frog]).is_none());
    for x in -2..=10 {
        for z in -2..=2 {
            world.set(i64vec3(x, 5, z), Block::STONE);
        }
    }
    for z in [-1, 1] {
        for y in 6..9 {
            world.set(i64vec3(3, y, z), Block::STONE);
        }
    }
    let advance = |m: Monster| {
        let mut walker = Player::with_dimensions(m.feet, m.radius(), m.height());
        for _ in 0..30 {
            walker.step(&world, Vec3::X, false, false, DT);
        }
        walker.feet.block.x
    };
    assert!(advance(frog) > 3);
    frog.variant = 3;
    assert!(target(&world, eye, Vec3::X, &[frog]).is_some());
    assert!(advance(frog) < 3);
    let shot = Monster {
        projectile: true,
        ..frog
    };
    assert!(target(&world, eye, Vec3::X, &[shot]).is_none());
}

#[test]
fn distant_death_coordinates_round_trip_without_float_conversion() {
    let mut sim = Combat::default();
    sim.step(&valley(), &mut [Fighter::new(1, spawn(false).into())], DT);
    let mut body = starter(&sim, 2);
    body.feet = Position::new(
        i64vec3((1 << 60) + 23, -21, -(1 << 60) + 9),
        vec3(0.5, 0.8125, 0.125),
    );
    body.health = 0;
    body.variant = 31;
    let [x, z] = encounters::region(body.feet.block);
    let record = Death {
        home: HomeId { x, z, kind: 2 },
        body,
        ready_ms: 123_456_789,
    }
    .pack();
    let death = Death::unpack(record).unwrap();
    assert_eq!(death.pack(), record);
    assert_eq!(death.body.feet, body.feet);
    for (field, bad) in [(2, 3), (7, i64::from(f32::NAN.to_bits())), (11, 32)] {
        let mut invalid = record;
        invalid[field] = bad;
        assert!(Death::unpack(invalid).is_none());
    }
}

#[test]
fn a_fallen_flier_lands_on_the_floor_below_a_deep_shaft() {
    let mut sim = Combat::default();
    sim.step(&valley(), &mut [Fighter::new(1, spawn(false).into())], DT);
    let mut body = starter(&sim, 2);
    body.feet = vec3(40.5, 110., 30.5).into();
    body.health = 0;
    let mut world = World::default();
    world.set(i64vec3(40, 5, 30), Block::STONE);
    let corpse = Corpse::fall(
        &world,
        body,
        HomeId {
            x: 2,
            z: 1,
            kind: 2,
        },
        500,
    );
    assert_eq!(corpse.pose(500).feet, body.feet);
    assert_eq!(corpse.pose(1500).feet.block.y, 98);
    assert_eq!(corpse.pose(4500).feet.block.y, 6);
}
