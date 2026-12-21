use super::*;
use serde_json::Value;

fn welcome(session: &Session) -> Value {
    serde_json::from_str(session.welcome.as_str()).unwrap()
}

fn event(session: &mut Session) -> Value {
    let (_, bytes) = session.events.try_recv().unwrap();
    serde_json::from_str(bytes.as_str()).unwrap()
}

fn place(cell: [i32; 3], slot: i32) -> Action {
    Action::Edit {
        feet: spawn(false).to_array(),
        yaw: 0.,
        pitch: -0.65,
        slot,
        cell,
    }
}

#[test]
fn joins_edits_and_departures_are_ordered() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join().unwrap();
    let mut b = room.join().unwrap();
    assert_eq!(welcome(&a)["side"], false);
    assert_eq!(welcome(&b)["side"], true);
    assert_eq!(welcome(&b)["players"][0]["id"], a.id);
    assert_eq!(event(&mut a)["id"], b.id);

    room.apply(a.id, place([0, 6, 8], 4)).unwrap();
    // A receives its own pose on the internal channel, filtered at the socket.
    for client in [&mut a, &mut b] {
        assert_eq!(event(client)["type"], "player");
        let change = event(client);
        assert_eq!(change["type"], "edit");
        assert_eq!(change["cell"], json!([0, 6, 8, 4]));
    }
    room.leave(a.id);
    assert_eq!(event(&mut b), json!({"type":"leave","id":a.id}));
    let later = welcome(&room.join().unwrap());
    assert_eq!(later["edits"], json!([[0, 6, 8, 4]]));
    assert_eq!(later["side"], false);
}

#[test]
fn rejects_stale_out_of_range_occupied_and_invalid_edits() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let a = room.join().unwrap();
    let b = room.join().unwrap();
    let p = [0, 6, 8];
    assert!(room.apply(a.id, place(p, 999)).is_err());
    assert!(room.apply(a.id, place([i32::MIN, 5, 10], 0)).is_err());
    assert!(room.apply(a.id, place([0, 5, 100], -1)).is_err());
    assert!(
        room.apply(
            a.id,
            Action::Move {
                feet: [f32::NAN; 3],
                yaw: 0.
            }
        )
        .is_err()
    );
    room.apply(
        b.id,
        Action::Move {
            feet: [0.5, 6., 8.5],
            yaw: PI,
        },
    )
    .unwrap();
    assert_eq!(room.apply(a.id, place(p, 0)), Err("A player is in the way"));
    assert!(snapshot(&room.db).unwrap().is_empty());
    room.leave(b.id);
    room.apply(a.id, place(p, 0)).unwrap();
    assert!(room.apply(a.id, place(p, 2)).is_err());
    room.apply(a.id, place(p, -1)).unwrap();
    assert_eq!(snapshot(&room.db).unwrap(), [[0, 6, 8, -1]]);
}

#[test]
fn failed_write_never_publishes_or_mutates_a_cell() {
    let mut room = Room::open(":memory:", 42).unwrap();
    let mut a = room.join().unwrap();
    room.db.execute_batch("PRAGMA query_only=ON;").unwrap();
    assert!(room.apply(a.id, place([0, 6, 8], 0)).is_err());
    assert_eq!(event(&mut a)["type"], "player");
    assert!(a.events.is_empty());
    assert!(!room.world.solid(IVec3::new(0, 6, 8)));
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
                Action::Edit {
                    feet: [0.5, 6., z as f32 + offset],
                    yaw,
                    pitch: -2.12_f32.atan2(0.1),
                    slot: 2,
                    cell: [0, 5, z],
                },
            )
            .unwrap();
        }
        // Verify that streaming does not lose changes before restarting.
        for i in 1..=16 {
            room.load_near(IVec3::new(i * 64, 5, 0));
        }
        assert!(room.world.loaded_columns().count() <= MAX_COLUMNS);
        assert!(!room.world.is_loaded(IVec2::ZERO));
        room.load_near(IVec3::ZERO);
        assert_eq!(room.world.get(IVec3::new(0, 5, 4)), Block::Wood);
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
        assert!(player.feet.distance(spawn(!side)) < 0.01);
    }
    drop(room);
    std::fs::remove_file(path).unwrap();
}
