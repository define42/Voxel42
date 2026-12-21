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
    monster.feet.relative_to(eye.block) - eye.offset
        + Vec3::Y * HEIGHT[monster.kind as usize] * 0.55
}

#[test]
fn starter_trio_is_shared_and_both_spawns_are_safe() {
    for world in [valley(), World::islands()] {
        let mut sim = Combat::default();
        let mut players: Vec<_> = (0..32)
            .map(|i| Fighter::new(i, spawn(i % 2 == 1).into()))
            .collect();
        for _ in 0..300 {
            sim.step(&world, &mut players, DT);
            assert_eq!(sim.monsters.len(), 3);
            assert!(players.iter().all(|p| p.hearts == 10 && p.deaths == 0));
        }
        let eye = Player::new(players[0].feet).eye();
        for (i, monster) in sim.monsters.iter().enumerate() {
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
    }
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
    let frog = sim.monsters[0];
    let dir = direction(&players[0], &frog);
    assert_eq!(sim.strike(&world, &mut players[0], dir), Some(0));
    assert_eq!(sim.strike(&world, &mut players[0], dir), None);
    assert_eq!(sim.strike(&world, &mut players[1], dir), Some(0));
    assert_eq!(sim.monsters[0].health, 1);
    for _ in 0..9 {
        sim.step(&world, &mut players, DT);
    }
    assert_eq!(sim.strike(&world, &mut players[1], dir), Some(0));
    assert_eq!(sim.strike(&world, &mut players[0], dir), None);
    assert_eq!(players.map(|p| p.kills), [0, 1]);
    assert_eq!(sim.monsters.len(), 2);
    // A round trip through another region must not reset the kill timer.
    sim.step(&world, &mut [], DT);
    sim.step(&world, &mut players, DT);
    assert_eq!(sim.monsters.len(), 2);
    for _ in 0..480 {
        sim.step(&world, &mut players, DT);
    }
    assert_eq!(sim.monsters.len(), 3);
    assert_ne!(sim.monsters[0].id, frog.id);
    assert_eq!(sim.monsters[0].health, MAX_HEALTH[0]);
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
        for _ in 0..MAX_HEALTH[i] {
            for _ in 0..9 {
                sim.step(&world, &mut players, DT);
            }
            let dir = direction(&players[0], &sim.monsters[i]);
            assert_eq!(sim.strike(&world, &mut players[0], dir), Some(i as u8));
        }
        assert_eq!(players[0].kills, 1);
        assert!(sim.monsters.iter().all(|m| m.kind as usize != i));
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
    for y in 6..8 {
        for z in 7..=8 {
            world.set(i64vec3(3, y, z), Block::STONE);
        }
    }
    for _ in 0..100 {
        sim.step(&world, &mut players, DT);
    }
    assert_eq!(players[0].hearts, HEARTS);
    let dir = direction(&players[0], &sim.monsters[0]);
    assert_eq!(sim.strike(&world, &mut players[0], dir), None);
    for y in 6..8 {
        for z in 7..=8 {
            world.set(i64vec3(3, y, z), Block::AIR);
        }
    }
    assert_eq!(sim.strike(&world, &mut players[0], dir), Some(0));
    sim.step(&world, &mut players, DT);
    assert_eq!(players[0].hearts, HEARTS - 1);
}

#[test]
fn targeting_uses_local_offsets_and_ignores_foliage_and_water() {
    let mut world = World::default();
    let origin = i64vec3(1 << 60, 12, -(1 << 60));
    let eye = Position::new(origin, Vec3::splat(0.5));
    let near = Monster {
        id: 2,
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
        let start = sim.monsters[1].feet;
        players[0].feet = vec3(7.5, 6., 0.5).into();
        for _ in 0..10 {
            sim.step(&world, &mut players, DT);
        }
        assert_eq!(sim.monsters[1].feet, start);
        assert!(sim.monsters[1].attack > 0.8);
        if dodge {
            players[0].feet = vec3(7.5, 6., -2.5).into();
        }
        for _ in 0..12 {
            sim.step(&world, &mut players, DT);
        }
        let run = sim.monsters[1].feet.relative_to(start.block) - start.offset;
        assert!(run.x > 2.8 && run.z.abs() < 0.01);
        assert_eq!(players[0].hearts, if dodge { 10 } else { 8 });
    }
}

#[test]
fn exploring_at_distant_coordinates_populates_only_resident_terrain() {
    let origin = i64vec3(1 << 60, 12, -(1 << 60));
    let mut world = World::default();
    let mut players = [Fighter::new(1, Position::new(origin, vec3(0.5, 0., 0.5)))];
    let mut sim = Combat::default();
    sim.step(&world, &mut players, DT);
    assert!(sim.monsters.is_empty());
    assert_eq!(world.loaded_columns().count(), 0);
    for x in -11..=11 {
        for z in -11..=11 {
            world.set(origin + i64vec3(x, -1, z), Block::STONE);
        }
    }
    for _ in 0..100 {
        sim.step(&world, &mut players, DT);
    }
    assert_eq!(sim.monsters.len(), 3);
    for m in &sim.monsters {
        let delta = m.feet.relative_to(origin) - players[0].feet.offset;
        assert!((9.0..11.0).contains(&delta.length()));
    }
    assert_eq!(players[0].hearts, HEARTS);
    players[0].feet.block.x += 1024;
    sim.step(&world, &mut players, DT);
    assert!(sim.monsters.is_empty());
    assert_eq!(sim.packs.len(), 1);
}
