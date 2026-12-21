use super::*;
use glam::i64vec3;
use voxel42_world::{HORIZONTAL_LIMIT, MAX_Y, MIN_Y, Shape};

fn welcome(session: &Session) -> Value {
    serde_json::from_str(session.welcome.as_str()).unwrap()
}

fn event(session: &mut Session) -> Value {
    let (_, bytes) = session.events.try_recv().unwrap();
    serde_json::from_str(bytes.as_str()).unwrap()
}

fn place(cell: [i64; 3], block: Block) -> Action {
    let feet = Position::from(spawn(false));
    Action {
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
fn joins_edits_and_departures_are_ordered() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join().unwrap();
    let mut b = room.join().unwrap();
    assert_eq!(welcome(&a)["protocol"], 5);
    assert_eq!(welcome(&a)["side"], false);
    assert_eq!(welcome(&b)["side"], true);
    assert_eq!(welcome(&b)["players"][0]["id"], a.id);
    assert_eq!(event(&mut a)["id"], b.id);

    room.apply(a.id, place([0, 6, 8], Block::AMBER)).unwrap();
    // A receives its own pose on the internal channel, filtered at the socket.
    for client in [&mut a, &mut b] {
        assert_eq!(event(client)["type"], "player");
        let change = event(client);
        assert_eq!(change["type"], "edit");
        assert_eq!(change["cell"], json!(["0", "6", "8", 4]));
    }
    room.leave(a.id);
    assert_eq!(event(&mut b), json!({"type":"leave","id":a.id}));
    let later = welcome(&room.join().unwrap());
    assert_eq!(later["edits"], json!([["0", "6", "8", 4]]));
    assert_eq!(later["side"], false);
}

#[test]
fn rejects_stale_out_of_range_occupied_and_invalid_edits() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join().unwrap();
    let b = room.join().unwrap();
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
            value: Block::AIR.raw()
        }]
    );
}

#[test]
fn slope_edits_check_the_actual_surface_and_player_footprint() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join().unwrap();
    let b = room.join().unwrap();
    let ramp = Block::GRASS.with_shape(Shape::Ramp).unwrap();
    let cell = [0, 6, 8];
    // Standing over the low end blocks placement of a cube but clears the ramp.
    room.apply(
        b.id,
        Action {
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
    let a = room.join().unwrap();
    let mut request = json!({
        "type":"edit","block":["0","6","10"],"feet":[0.5,0.0,0.5],"yaw":0.0,
        "cell":["0","6","8"],"pitch":-0.65,
    });
    for bad in [json!(-1), json!(1_u64 << 32), json!(1.5)] {
        request["value"] = bad;
        assert!(serde_json::from_str::<Action>(&request.to_string()).is_err());
    }
    for bad in [
        Block::SOIL.raw(), // terrain outside the palette
        Block::SAND.with_shape(Shape::Outer).unwrap().raw(),
        (1 << 21) | 11,  // tilted slope
        (16 << 21) | 21, // upward facing corner
        (5 << 21) | 44,  // sideways shallow ramp
        (18 << 21) | 94, // upside-down corner facing up
        u16::MAX as u32, // unknown ID
        1 << 16,         // air with state
        (24 << 21) | 1,  // unused orientation
        (1 << 26) | 1,   // reserved bit
        u32::MAX,
    ] {
        request["value"] = json!(bad);
        let action = serde_json::from_str(&request.to_string()).unwrap();
        assert_eq!(room.apply(a.id, action), Err("Invalid block"));
    }
    assert!(!room.world.solid(i64vec3(0, 6, 8)));
    assert!(snapshot(&room.db).unwrap().is_empty());
}

#[test]
fn incompatible_saves_are_rejected_without_writing() {
    let path = std::env::temp_dir().join(format!("voxel42-format-{}.sqlite3", std::process::id()));
    for version in [3, 5] {
        let room = Room::open(&path, 123).unwrap();
        room.db
            .execute("INSERT INTO edits VALUES (0, 6, 8, 1)", [])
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
    for bad in [u16::MAX as u32, (24 << 21) | 1, (1 << 26) | 1] {
        let room = Room::open(&path, 123).unwrap();
        room.db
            .execute("INSERT INTO edits VALUES (0, 6, 8, ?1)", [bad])
            .unwrap();
        drop(room);
        let error = Room::open(&path, 42).err().unwrap().to_string();
        assert!(error.contains("Invalid block in save"));
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn failed_write_never_publishes_or_mutates_a_cell() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join().unwrap();
    room.db.execute_batch("PRAGMA query_only=ON;").unwrap();
    assert!(room.apply(a.id, place([0, 6, 8], Block::GRASS)).is_err());
    assert_eq!(event(&mut a)["type"], "player");
    assert!(a.events.is_empty());
    assert!(!room.world.solid(i64vec3(0, 6, 8)));
    assert!(snapshot(&room.db).unwrap().is_empty());
}

#[test]
fn both_players_build_a_bridge_and_walk_across_after_restart() {
    let path = std::env::temp_dir().join(format!("voxel42-bridge-{}.sqlite3", std::process::id()));
    {
        let mut room = Room::open(&path, 42).unwrap();
        let a = room.join().unwrap();
        let b = room.join().unwrap();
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
    let join = welcome(&room.join().unwrap());
    assert_eq!(join["seed"], 42);
    assert_eq!(join["edits"].as_array().unwrap().len(), 5);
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
fn state_and_orientation_beyond_js_safe_coordinates_survive_restart() {
    let path = std::env::temp_dir().join(format!("voxel42-wide-{}.sqlite3", std::process::id()));
    let x = (1_i64 << 53) + 1;
    let z = -HORIZONTAL_LIMIT + 10;
    let materials = [
        (
            x - 3,
            Block::new(
                Block::AMBER.with_shape(Shape::LowInner).unwrap().id(),
                31,
                14,
            )
            .unwrap(),
        ),
        (
            x - 2,
            Block::new(
                Block::BRICK.with_shape(Shape::HighOuter).unwrap().id(),
                19,
                8,
            )
            .unwrap(),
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
                    "INSERT INTO edits VALUES (?1, ?2, ?3, ?4)",
                    (col, MAX_Y, z - 1, Block::GRASS.raw()),
                )
                .unwrap();
        }
    }
    {
        let mut room = Room::open(&path, 42).unwrap();
        let a = room.join().unwrap();
        assert_eq!(welcome(&a)["seed"], 123);
        let mut b = room.join().unwrap();
        for (col, material) in materials {
            let value = material.raw();
            let from = [
                col.to_string(),
                (MAX_Y - 1).to_string(),
                (z + 2).to_string(),
            ];
            let target = [col.to_string(), MAX_Y.to_string(), z.to_string()];
            let request = json!({
                "type":"edit","block":from,"feet":[0.5,0.0,0.5],"yaw":0.0,
                "cell":target,"pitch":0.0,"value":value,
            });
            room.apply(a.id, serde_json::from_str(&request.to_string()).unwrap())
                .unwrap();
            let pose = event(&mut b);
            assert_eq!(pose["block"], json!(from));
            assert_eq!(pose["feet"], json!([0.5, 0.0, 0.5]));
            let change = event(&mut b);
            assert_eq!(
                change["cell"],
                json!([target[0], target[1], target[2], value])
            );
        }
        let c = welcome(&room.join().unwrap());
        let peer = c["players"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == a.id)
            .unwrap();
        assert_eq!(peer["block"][0], x.to_string());
    }
    let mut room = Room::open(&path, 999).unwrap();
    let joined = welcome(&room.join().unwrap());
    assert_eq!(joined["seed"], 123);
    room.load_near(i64vec3(x, MAX_Y, z));
    for (col, material) in materials {
        assert_eq!(room.world.get(i64vec3(col, MAX_Y, z)), material);
        assert!(joined["edits"].as_array().unwrap().contains(&json!([
            col.to_string(),
            MAX_Y.to_string(),
            z.to_string(),
            material.raw()
        ])));
    }
    drop(room);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn digging_the_bottom_block_respects_both_height_limits() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join().unwrap();
    let floor = i64vec3(HORIZONTAL_LIMIT, MIN_Y, 0);
    // Stand in the last two cells of a shaft, above natural, untouched rock.
    for y in 1..=2 {
        room.world.set_edit(floor + y * I64Vec3::Y, Block::AIR);
    }
    let dig = |level: i64| Action {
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
            value: Block::AIR.raw()
        }]
    );
}

#[test]
fn malformed_and_out_of_range_poses_never_reach_peers() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join().unwrap();
    let mut b = room.join().unwrap();
    let mut message = json!({
        "type":"move", "block":["0","0","0"], "feet":[0.25,0.0,0.5],"yaw":0.0,
    });
    for bad in [
        json!(9_007_199_254_740_993_i64),
        json!("9223372036854775808"),
        json!("0.5"),
    ] {
        message["block"][0] = bad;
        assert!(serde_json::from_str::<Action>(&message.to_string()).is_err());
    }
    for (x, offset) in [(i64::MIN, 0.), (i64::MAX, 0.), (0, -0.5), (0, 1.)] {
        message["block"][0] = x.to_string().into();
        message["feet"][0] = offset.into();
        let action = serde_json::from_str(&message.to_string()).unwrap();
        assert_eq!(room.apply(a.id, action), Err("Invalid player position"));
    }
    assert!(b.events.is_empty());
    let mut far = place([-HORIZONTAL_LIMIT, 6, 8], Block::STONE);
    far.block.x = HORIZONTAL_LIMIT;
    assert_eq!(room.apply(a.id, far), Err("Block is out of reach"));
    assert_eq!(event(&mut b)["block"][0], HORIZONTAL_LIMIT.to_string());
    assert!(snapshot(&room.db).unwrap().is_empty());
}
