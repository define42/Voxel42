use super::*;
use crate::Block;

const DT: f32 = 0.05;
// This Ember Isles home is near a region edge. Heading along +Z
// crosses both z = -8 and z = 16 before the chase limit.
const HOME: Vec3 = vec3(-25.5, 7., -11.5);

fn along_bank(distance: f32) -> Position {
    (HOME + Vec3::Z * distance).into()
}

fn run_chase() -> (World, Combat, Fighter, Monster) {
    // A flat strip isolates the home from other residents and cliffs.
    let mut world = World::default();
    for x in -29..=-23 {
        for z in -16..=24 {
            world.set(i64vec3(x, 6, z), Block::STONE);
        }
    }
    let mut sim = Combat::default();
    let mut player = Fighter::new(1, along_bank(4.));
    player.immunity = 0.;
    let step = |sim: &mut Combat, player: &mut Fighter| {
        sim.step(&world, std::slice::from_mut(player), DT);
        assert_eq!(sim.monsters.len(), 1);
        sim.monsters[0]
    };
    let original = step(&mut sim, &mut player);
    assert_eq!(original.feet, along_bank(0.));
    sim.packs
        .get_mut(&region(original.feet.block))
        .unwrap()
        .slots[0]
        .live
        .as_mut()
        .unwrap()
        .force_pursuit();

    // Retreat faster than the Mireling runs. It must keep tracking this
    // player beyond ordinary detection range, without being hit first.
    for i in 0..=140 {
        player.feet = along_bank(4. + i as f32 * 0.2);
        let body = step(&mut sim, &mut player);
        assert_eq!(body.id, original.id);
    }
    assert_eq!(player.feet, along_bank(32.));
    assert_eq!(player.hearts, HEARTS);
    for _ in 0..160 {
        let body = step(&mut sim, &mut player);
        assert_eq!(body.id, original.id);
        if player.hearts < HEARTS {
            break;
        }
    }
    assert_eq!(player.hearts, HEARTS - 1);
    assert_eq!(region(original.feet.block), [-1, -1]);
    assert_eq!(region(sim.monsters[0].feet.block), [-1, 1]);
    assert_eq!(region(player.feet.block), [-1, 1]);
    (world, sim, player, original)
}

#[test]
fn chase_stops_past_32_blocks_and_does_not_expand_initial_detection() {
    let (world, mut sim, mut player, original) = run_chase();
    // Still within biting distance, but outside the home boundary.
    player.feet = along_bank(32.1);
    for _ in 0..100 {
        sim.step(&world, std::slice::from_mut(&mut player), DT);
        assert_eq!(sim.monsters[0].id, original.id);
    }
    assert_eq!(player.hearts, HEARTS - 1);
    assert!(sim.monsters[0].feet.block.z < 18);

    // A fresh resident shouldn't chase a player it never spotted at 32 blocks.
    let mut sim = Combat::default();
    player.feet = along_bank(32.);
    for _ in 0..240 {
        sim.step(&world, std::slice::from_mut(&mut player), DT);
        let body = sim.monsters[0];
        let displacement = body.feet.relative_to(original.feet.block) - original.feet.offset;
        assert!(displacement.xz().length() < 12.1);
    }
}

#[test]
fn visible_monster_keeps_its_identity_when_its_home_leaves_the_view() {
    let (world, mut sim, mut player, original) = run_chase();
    player.view = 2;
    // Move three regions from the home while still in sight of the body.
    for distance in [52., 32.] {
        player.feet = along_bank(distance);
        sim.step(&world, std::slice::from_mut(&mut player), DT);
        assert_eq!(sim.monsters.len(), 1);
        let body = sim.monsters[0];
        assert_eq!(body.id, original.id);
        assert!((body.feet.relative_to(player.feet.block) - player.feet.offset).length() < 32.);
    }
}

#[test]
fn strikes_two_regions_from_home_keep_kill_credit_and_respawn_location() {
    let (world, mut sim, mut player, original) = run_chase();
    for _ in 0..original.health {
        for _ in 0..9 {
            sim.step(&world, std::slice::from_mut(&mut player), DT);
        }
        let eye = Player::new(player.feet).eye();
        let body = sim.monsters[0];
        let dir = body.feet.relative_to(eye.block) - eye.offset + Vec3::Y * body.height() * 0.5;
        assert_eq!(sim.strike(&world, &mut player, dir), Some(original.kind));
    }
    assert_eq!(player.kills, 1);
    let death = sim.take_kill().unwrap();
    assert_eq!([death.home.x, death.home.z], [-1, -1]);
    assert_eq!(region(death.body.feet.block), [-1, 1]);
    sim.set_time_ms(death.ready_ms);
    sim.step(&world, std::slice::from_mut(&mut player), DT);
    let revived = sim.monsters[0];
    assert_ne!(revived.id, original.id);
    assert_eq!(revived.feet, original.feet);
    assert_eq!(revived.health, original.health);
}

#[test]
fn a_charge_turns_away_from_either_spawn_even_when_the_player_runs_inside() {
    let mut world = World::default();
    let mut horn = Pack::new(&world, [1, 1]).slots[0].resident;
    for side in [false, true] {
        let bank = spawn(side);
        for dx in 20..36 {
            for dz in -2..=2 {
                world.set(
                    bank.floor().as_i64vec3() + i64vec3(dx, -1, dz),
                    Block::STONE,
                );
            }
        }
        let edge = bank + Vec3::X * SPAWN_RADIUS;
        // Spawn protection extends below ground and up into the air.
        assert!(inside_spawn((edge + Vec3::Y * 200.).into(), 0.));
        assert!(inside_spawn((edge - Vec3::Y * 200.).into(), 0.));
        horn.feet = (edge + Vec3::X * 5.).into();
        let mut actor = Actor::new(horn, 1);
        actor.body.feet = (edge + Vec3::X * (horn.radius() + 0.01)).into();
        actor.walker.feet = actor.body.feet;
        actor.charge = Some((-Vec3::X, 0.5));
        let mut target = Fighter::new(1, edge.into());
        target.immunity = 0.;
        let mut shots = Vec::new();
        let mut serial = 0;
        for _ in 0..80 {
            assert!(actor.tick(
                &world,
                std::slice::from_mut(&mut target),
                &[0],
                DT,
                &mut shots,
                &mut serial
            ));
            assert!(!inside_spawn(actor.body.feet, horn.radius()));
            assert!(actor.charge.is_none());
            assert_eq!(target.hearts, HEARTS);
        }
        assert!(shots.is_empty());
    }
}

#[test]
fn a_committed_charge_at_the_boundary_turns_back_without_despawning() {
    let mut world = World::default();
    let horn = Pack::new(&world, [1, 1]).slots[0].resident;
    assert_eq!(horn.kind, 1);
    let home = horn.feet;
    for x in -2..=2 {
        for z in 28..=35 {
            world.set(home.block + i64vec3(x, -1, z), Block::STONE);
        }
    }
    // A sidestepped charge is locked to the original heading. Its next
    // sprint step would take this Cinderhorn beyond its 32-block limit.
    let mut actor = Actor::new(horn, 1);
    actor.body.feet = Position::new(home.block, home.offset + Vec3::Z * 31.9);
    actor.walker.feet = actor.body.feet;
    actor.charge = Some((Vec3::Z, 0.5));
    let mut shots = Vec::new();
    let mut serial = 0;
    for _ in 0..10 {
        assert!(actor.tick(&world, &mut [], &[], DT, &mut shots, &mut serial));
        let offset = actor.body.feet.relative_to(home.block) - home.offset;
        assert!(offset.xz().length() <= 32.);
    }
    assert!(actor.charge.is_none());
    assert!((actor.body.feet.relative_to(home.block) - home.offset).z < 31.);
}
