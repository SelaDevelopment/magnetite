// Entities of two worlds at the same coordinates.

use crate::game::test_server::TestServer;
use magnetite_data::dims::{NETHER, OVERWORLD};
use magnetite_entity::{Effect, Vec3, VehicleOp};
use std::collections::HashMap;

/// Where the entities of both worlds stand.
const AT: [f64; 3] = [8.5, 200.0, 8.5];

fn run(s: &mut TestServer, line: &str) {
    let (_, said) = s.game.run_console_capture(line);
    assert!(!said.contains("<--"), "{line}: {said}");
}

// Clients that stay where the server put them.
fn accept(s: &mut TestServer) {
    let ids: Vec<i32> = s.game.views.keys().copied().collect();
    for id in ids {
        let e = s.game.entities.get_mut(id).expect("a player");
        let p = e.player_mut().expect("a player");
        (p.awaiting_teleport, p.loading) = (None, 0);
    }
}

// A player in each of two worlds at the same place.
fn worlds(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    run(&mut s, "gamerule spawn_mobs false");
    s.join(0, 2, false);
    (0..3).for_each(|_| s.tick());
    let [x, y, z] = AT;
    run(&mut s, &format!("tp p0 {x} {y} {z}"));
    run(
        &mut s,
        &format!("execute in the_nether run tp p1 {x} {y} {z}"),
    );
    run(&mut s, "kill @e[type=!player]");
    (0..3).for_each(|_| s.tick());
    accept(&mut s);
    let id = |s: &TestServer, name: &str| {
        let mut views = s.game.views.iter();
        let found = views.find(|(_, v)| v.link.profile.name == name);
        *found.expect("a player").0
    };
    let (up, down) = (id(&s, "p0"), id(&s, "p1"));
    let dims = [up, down].map(|id| s.game.dim_of(id));
    assert_eq!(dims, [OVERWORLD, NETHER]);
    (s, up, down)
}

// Puts an entity into a world where it floats.
fn put(s: &mut TestServer, dim: u8, kind: &str, at: [f64; 3]) -> i32 {
    let made = s.game.with_dim(dim, |g| g.summon(kind, at)).flatten();
    let id = made.expect("an entity");
    let e = s.game.entities.get_mut(id).expect("an entity");
    e.no_gravity = true;
    if let Some(m) = e.mob_mut() {
        m.x.no_ai = true;
    }
    id
}

fn board(s: &mut TestServer, dim: u8, passenger: i32, vehicle: i32) {
    let op = VehicleOp::Mount {
        passenger,
        vehicle,
        force: true,
    };
    s.game
        .with_dim(dim, |g| g.apply_effects(vec![Effect::Vehicle(op)]));
    let rider = s.game.ent(passenger).expect("a rider");
    assert_eq!(rider.vehicle, Some(vehicle));
}

// Every entity is listed once and by the chunk it stands in.
fn check_lists(s: &TestServer) {
    let mut seen = HashMap::new();
    for dim in s.game.loaded_dims() {
        for (pos, cell) in s.game.chunk_map_of(dim).expect("a world") {
            // Safe because no stage runs.
            for &id in &unsafe { cell.get() }.entities {
                let e = s.game.ent(id).expect("an entity");
                assert_eq!((e.dim, e.chunk), (dim, *pos), "{}", e.kind.name);
                assert_eq!(e.chunk_of_pos(), *pos, "{}", e.kind.name);
                assert_eq!(seen.insert(id, dim), None, "{}", e.kind.name);
            }
        }
    }
    let ids = s.game.entities.ids();
    assert!(ids.iter().all(|id| seen.contains_key(id)));
}

#[test]
fn riders_stay_in_the_chunks_of_their_world() {
    let (mut s, up, down) = worlds("other-ride");
    check_lists(&s);
    let mut carts = Vec::new();
    for (dim, player) in [(OVERWORLD, up), (NETHER, down)] {
        let cart = put(&mut s, dim, "minecraft:minecart", AT);
        board(&mut s, dim, player, cart);
        let boat = put(&mut s, dim, "minecraft:oak_boat", AT);
        let cow = put(&mut s, dim, "minecraft:cow", AT);
        board(&mut s, dim, cow, boat);
        carts.extend([(cart, player), (boat, cow)]);
    }
    s.tick();
    check_lists(&s);
    for _ in 0..4 {
        for &(cart, _) in &carts {
            s.game.entities.get_mut(cart).expect("a vehicle").pos.x += 9.0;
            s.game.rehome(cart);
        }
        s.tick();
        check_lists(&s);
    }
    for (cart, rider) in carts {
        let [cart, rider] = [cart, rider].map(|id| s.game.ent(id).expect("an entity"));
        assert!(cart.pos.x > 40.0 && (rider.pos.x - cart.pos.x).abs() < 1.0);
    }
}

#[test]
fn teleports_stay_in_the_world_of_the_player() {
    let (mut s, up, down) = worlds("other-teleport");
    for id in [up, down] {
        s.game.teleport_entity(id, Vec3::new(40.5, 200.0, 8.5));
    }
    s.tick();
    check_lists(&s);
    assert_eq!(s.game.dim_of(down), NETHER);
    for id in [up, down] {
        assert_eq!(s.game.ent(id).expect("a player").pos.x, 40.5);
    }
}

#[test]
fn entities_leave_the_lists_of_their_own_world() {
    let (mut s, ..) = worlds("other-remove");
    let kinds = ["minecraft:cow", "minecraft:oak_boat"];
    let all = kinds.map(|k| put(&mut s, NETHER, k, AT));
    s.game
        .remove_entity(all[0], magnetite_entity::Gone::Discard);
    check_lists(&s);
    s.game.move_entity(all[1], [60.5, 200.0, 8.5], None);
    check_lists(&s);
}

#[test]
fn nobody_rides_an_entity_of_another_world() {
    let (mut s, up, _) = worlds("other-board");
    let boat = put(&mut s, NETHER, "minecraft:oak_boat", AT);
    let op = VehicleOp::Mount {
        passenger: up,
        vehicle: boat,
        force: true,
    };
    s.game.apply_effects(vec![Effect::Vehicle(op)]);
    s.tick();
    let [player, boat] = [up, boat].map(|id| s.game.ent(id).expect("an entity"));
    assert!(player.vehicle.is_none() && boat.passengers.is_empty());
}

#[test]
fn a_death_ends_the_ride() {
    for home in [NETHER, OVERWORLD] {
        let (mut s, _, down) = worlds(&format!("other-death-{home}"));
        run(&mut s, "gamerule immediate_respawn false");
        let cart = put(&mut s, NETHER, "minecraft:minecart", AT);
        let hen = put(&mut s, NETHER, "minecraft:chicken", AT);
        board(&mut s, NETHER, down, cart);
        board(&mut s, NETHER, hen, down);
        if home == NETHER {
            let e = s.game.entities.get_mut(down).expect("a player");
            let st = crate::survival::state(e).expect("a player");
            st.spawn = Some(crate::survival::SpawnPoint {
                dim: NETHER,
                pos: [100, 200, 100],
                angle: 0.0,
                pitch: 0.0,
                forced: true,
            });
        }
        s.tick();
        run(&mut s, "kill p1");
        (0..3).for_each(|_| s.tick());
        crate::survival::respawn_player(&mut s.game, down);
        accept(&mut s);
        let there = s.game.ent(down).expect("a player").pos;
        (0..3).for_each(|_| s.tick());
        check_lists(&s);
        assert_eq!(s.game.dim_of(down), home);
        let e = s.game.ent(down).expect("a player");
        assert!(e.vehicle.is_none() && e.passengers.is_empty());
        assert_eq!(e.pos, there);
        let [cart, hen] = [cart, hen].map(|id| s.game.ent(id).expect("an entity"));
        assert!(cart.passengers.is_empty() && hen.vehicle.is_none());
        assert_eq!((cart.dim, hen.dim), (NETHER, NETHER));
    }
}

#[test]
fn a_lit_sulfur_cube_blows_up_in_its_own_world() {
    let (mut s, ..) = worlds("other-fuse");
    let block = [8, 199, 8];
    for dim in [OVERWORLD, NETHER] {
        s.game.with_dim(dim, |g| {
            g.set_block_with_light(block, magnetite_block::state::default_of("minecraft:dirt"))
        });
    }
    let cube = put(&mut s, NETHER, "minecraft:sulfur_cube", AT);
    s.game.sulfur_fuses.push((cube, 1));
    s.tick();
    assert!(s.game.ent(cube).is_none_or(|e| e.removed));
    let at = |s: &mut TestServer, dim| s.game.with_dim(dim, |g| g.bs(block));
    let whole = Some(magnetite_block::state::default_of("minecraft:dirt"));
    assert_eq!(at(&mut s, OVERWORLD), whole);
    assert_ne!(at(&mut s, NETHER), whole);
}

#[test]
fn a_spin_hits_and_ends_in_every_world() {
    let (mut s, _, down) = worlds("other-spin");
    let cow = put(&mut s, NETHER, "minecraft:cow", AT);
    let until = s.game.tick + 10;
    let trident = magnetite_inventory::stack::make("minecraft:trident", 1);
    let e = s.game.entities.get_mut(down).expect("a player");
    crate::vehicles::start_spin(e, until, trident, 0);
    s.tick();
    let hurt = s.game.ent(cow).and_then(|c| c.mob()).expect("a cow").health;
    assert!(hurt < 10.0);
    let p = s.game.ent(down).and_then(|e| e.player()).expect("a player");
    assert!(p.actions.spin.is_none());
}
