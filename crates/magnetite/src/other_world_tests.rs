// Entities of two worlds at the same coordinates.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::run as run_on_tile;
use crate::packets::{Act, PlayerCtx, act};
use crate::plugin_events::fake as events;
use magnetite_data::dims::{NETHER, OVERWORLD};
use magnetite_data::packets::play::serverbound as sb;
use magnetite_entity::{Effect, Vec3, VehicleOp};
use magnetite_jvm::events::USE_UNKNOWN_ENTITY;
use magnetite_protocol::packets::play::{ContainerClose, OpenScreen, PickItemFromEntity};
use magnetite_protocol::types::ItemStack;
use magnetite_protocol::{Packet, read_varint};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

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

// True when a player got a kind of packet since the last look.
fn sent(s: &mut TestServer, player: i32, kind: i32) -> bool {
    let name = &s.game.views[&player].link.profile.name;
    let at = usize::from(name == "p1");
    let is = |p: &Arc<Vec<u8>>| read_varint(&mut p.as_slice()).is_ok_and(|id| id == kind);
    s.packets(at).iter().any(is)
}

// Does what a client asks for and counts how often plugins heard of an unknown entity.
fn acts(s: &mut TestServer, player: i32, asked: &(dyn Fn() -> Act + Sync)) -> usize {
    let unknown = Arc::new(AtomicUsize::new(0));
    let answers = || {
        let unknown = unknown.clone();
        events::answer(USE_UNKNOWN_ENTITY, move |_| {
            unknown.fetch_add(1, Ordering::Relaxed);
            vec![0]
        });
    };
    let dim = s.game.dim_of(player);
    s.game.enter(dim);
    let work = |ctx: &mut PlayerCtx<'_, '_, '_>| {
        act(ctx, asked());
        events::forget();
    };
    let (_, out) = run_on_tile(s, player, &answers, &work);
    s.game.apply_effects(out.effects);
    s.game.enter(OVERWORLD);
    unknown.load(Ordering::Relaxed)
}

#[test]
fn clicks_reach_only_entities_of_the_same_world() {
    let (mut s, up, down) = worlds("other-click");
    let near = [AT[0] + 1.0, AT[1], AT[2]];
    let kinds = ["minecraft:cow", "minecraft:chest_minecart"];
    for (player, dim) in [(up, NETHER), (up, OVERWORLD), (down, OVERWORLD)] {
        let own = s.game.dim_of(player) == dim;
        let [cow, cart] = kinds.map(|k| put(&mut s, dim, k, near));
        let e = s.game.entities.get_mut(player).expect("a player");
        crate::survival::state(e).expect("a player").melee.ticker = 100;
        let sim = e.player_mut().expect("a player");
        sim.inventory.slots[0] = ItemStack::empty();
        sim.inventory.selected = 0;
        let health = |s: &TestServer| s.game.ent(cow).and_then(|c| c.mob()).map(|m| m.health);
        let before = health(&s);
        let heard = acts(&mut s, player, &|| Act::Attack(cow));
        assert_eq!(health(&s) != before, own);
        assert_eq!(heard, usize::from(!own));
        let heard = acts(&mut s, player, &|| Act::Interact(cart, 0, [0.0; 3]));
        assert_eq!(heard, usize::from(!own));
        assert_eq!(sent(&mut s, player, OpenScreen::ID), own);
        run(&mut s, "gamemode creative @a");
        let pick = PickItemFromEntity {
            id: cow,
            include_data: false,
        };
        let mut body = pick.to_bytes();
        body.remove(0);
        acts(&mut s, player, &|| {
            Act::Packet(sb::PICK_ITEM_FROM_ENTITY, body.clone())
        });
        let sim = s.game.ent(player).and_then(|e| e.player());
        let picked = &sim.expect("a player").inventory.slots[0];
        assert_eq!(!picked.is_empty(), own);
        run(&mut s, "gamemode survival @a");
        let gone = magnetite_entity::Gone::Discard;
        for id in [cow, cart] {
            s.game.remove_entity(id, gone);
        }
    }
}

#[test]
fn a_menu_closes_when_its_entity_is_in_another_world() {
    let (mut s, up, _) = worlds("other-menu");
    let near = [AT[0] + 1.0, AT[1], AT[2]];
    let cart = put(&mut s, OVERWORLD, "minecraft:chest_minecart", near);
    acts(&mut s, up, &|| Act::Interact(cart, 0, [0.0; 3]));
    s.tick();
    assert!(sent(&mut s, up, OpenScreen::ID));
    s.tick();
    assert!(!sent(&mut s, up, ContainerClose::ID));
    let [x, y, z] = near;
    let away = format!("execute in the_nether run tp @e[type=chest_minecart] {x} {y} {z}");
    run(&mut s, &away);
    assert_eq!(s.game.dim_of(cart), NETHER);
    s.tick();
    assert!(sent(&mut s, up, ContainerClose::ID));
}

#[test]
fn a_splash_reaches_only_its_own_world() {
    let (mut s, up, _) = worlds("other-splash");
    run(&mut s, "give p0 splash_potion[potion_contents=harming]");
    let sim = s.game.ent(up).and_then(|e| e.player()).expect("a player");
    let bottle = sim.inventory.slots[0].clone();
    let cows = [OVERWORLD, NETHER].map(|dim| put(&mut s, dim, "minecraft:cow", AT));
    for (i, dim) in [(0, OVERWORLD), (1, NETHER)] {
        let health = |s: &TestServer| {
            cows.map(|c| s.game.ent(c).and_then(|c| c.mob()).expect("a cow").health)
        };
        let before = health(&s);
        let hit = magnetite_entity::SplashHit {
            pos: Vec3::from_array(AT),
            item: bottle.clone(),
            owner: None,
            by_player: false,
            lingering: false,
            hit: None,
            potion: -1,
            block: None,
        };
        s.game
            .with_dim(dim, |g| crate::vehicles::potions::splash(g, hit));
        let after = health(&s);
        assert!(after[i] < before[i]);
        assert_eq!(after[1 - i], before[1 - i]);
    }
}

#[test]
fn a_lead_rests_while_its_holder_is_in_another_world() {
    let (mut s, up, _) = worlds("other-lead");
    let cow = put(&mut s, OVERWORLD, "minecraft:cow", AT);
    s.game.entities.get_mut(cow).expect("a cow").leash = Some(up);
    let [x, y, z] = [AT[0] + 40.0, AT[1], AT[2]];
    run(
        &mut s,
        &format!("execute in the_nether run tp p0 {x} {y} {z}"),
    );
    // Somebody else keeps the cow awake.
    run(&mut s, "execute in overworld run tp p1 20 200 8");
    accept(&mut s);
    (0..5).for_each(|_| s.tick());
    let e = s.game.ent(cow).expect("a cow");
    assert_eq!((e.leash, e.pos.to_array()), (Some(up), AT));
    run(
        &mut s,
        &format!("execute in overworld run tp p0 {x} {y} {z}"),
    );
    accept(&mut s);
    (0..5).for_each(|_| s.tick());
    assert_eq!(s.game.ent(cow).expect("a cow").leash, None);
}
