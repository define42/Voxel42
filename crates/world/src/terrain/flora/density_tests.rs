use super::*;

#[test]
fn about_one_in_five_wild_plants_remains_on_both_maps() {
    // Count grass separately so its abundance cannot mask missing flowers,
    // mushrooms and berry bushes. The baselines are from the same locations
    // before thinning, when species were selected with a roll out of 100.
    let count = |world: &World, totals: &mut [usize; 2]| {
        for (_, plant) in world.chunks().flat_map(|key| world.blocks(key)) {
            if plant.is_plant() {
                assert!(plant.is_mature() && plant.kind() != Block::CROP);
                totals[usize::from(plant.kind() != Block::LONG_GRASS)] += 1;
            }
        }
    };
    let mut seeded = [0; 2];
    for seed in [0, 42, 2026, u32::MAX] {
        let mut world = World::seeded(seed);
        for x in -2..=2 {
            for z in -2..=2 {
                world.load_column(i64vec2(23 * x, 17 * z));
            }
        }
        count(&world, &mut seeded);
    }
    let mut islands = [0; 2];
    count(&World::islands(), &mut islands);
    for (kept, original) in [(seeded, [2606, 1146]), (islands, [1946, 674])] {
        for (now, before) in kept.into_iter().zip(original) {
            let fraction = now as f32 / before as f32;
            assert!((0.18..=0.22).contains(&fraction), "{now} of {before}");
        }
    }
}

#[test]
fn garden_edits_survive_at_both_retained_and_thinned_sites() {
    // Both cells originally contained wild long grass on seed 42.
    let mut world = World::seeded(42);
    let kept = i64vec3(4, 6, 14);
    let thinned = kept + EAST;
    world.load_column(I64Vec2::ZERO);
    assert_eq!(world.get(kept).kind(), Block::LONG_GRASS);
    assert!(world.get(thinned).is_air());
    world.set_edit(kept, Block::AIR);
    world.set_edit(thinned, Block::CROP);
    world.unload_column(I64Vec2::ZERO);
    world.load_column(I64Vec2::ZERO);
    assert!(world.get(kept).is_air());
    assert_eq!(world.get(thinned), Block::CROP);
    let harvest = Block::new(Block::CROP.id(), 3, 0).unwrap();
    assert_eq!(world.advance_growth(45), [(thinned, harvest, 0)]);
}
