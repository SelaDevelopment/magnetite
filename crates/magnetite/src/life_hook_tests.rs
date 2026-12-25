// Life and gap events of the game side through the fake hooks.

use crate::game::test_server::TestServer;
use magnetite_entity::plugin_hooks::{Answer, CANCELLED, fake, ids};
use magnetite_world::ChunkPos;

fn server(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    for x in -1..=1 {
        for z in -1..=1 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s
}

fn count(s: &mut TestServer, kind: &str) -> usize {
    let ids = s.game.entities.ids();
    ids.into_iter()
        .filter(|&id| {
            s.game
                .entities
                .get(id)
                .is_some_and(|e| e.kind.name == kind && !e.removed)
        })
        .count()
}

// Skips the type and position of an entity whose id was read.
fn skip_entity_rest(r: &mut Answer) {
    r.str();
    r.double();
    r.double();
    r.double();
}

fn in_love(s: &mut TestServer, id: i32) {
    if let Some(m) = s.game.entities.get_mut(id).and_then(|e| e.mob_mut()) {
        m.x.love = 600;
    }
}

#[test]
fn breeding_asks_plugins_before_the_parents_rest() {
    let mut s = server("life-breed");
    let a = s.game.summon("minecraft:cow", [2.5, 100.0, 2.5]).unwrap();
    let b = s.game.summon("minecraft:cow", [3.5, 100.0, 2.5]).unwrap();
    in_love(&mut s, a);
    in_love(&mut s, b);
    fake::listen();
    fake::answer(ids::BREED_TAME, vec![CANCELLED]);
    s.game.breed(a, b);
    assert_eq!(count(&mut s, "minecraft:cow"), 2, "a cancel makes no baby");
    for id in [a, b] {
        let m = s
            .game
            .entities
            .get_mut(id)
            .and_then(|e| e.mob_mut())
            .unwrap();
        assert_eq!((m.x.love, m.x.age), (0, 0), "only the love ends");
    }
    let fired = fake::fired();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(0), "the breed sub kind");
    assert_eq!(
        (r.int(), r.str().as_deref()),
        (Some(-1), Some("minecraft:cow"))
    );
    r.double();
    r.double();
    r.double();
    assert_eq!(r.int(), Some(a));
    skip_entity_rest(&mut r);
    assert_eq!(r.int(), Some(b));
    skip_entity_rest(&mut r);
    assert_eq!(r.int(), Some(-1), "nobody fed them");
    assert_eq!(r.item().map(|i| i.is_empty()), Some(true));
    assert!((1..=7).contains(&r.int().unwrap()), "the experience");

    // A listener that takes the experience away still lets the baby come.
    in_love(&mut s, a);
    in_love(&mut s, b);
    fake::answer_with(ids::BREED_TAME, 0, |p| {
        p.int(0);
    });
    s.game.breed(a, b);
    assert_eq!(count(&mut s, "minecraft:cow"), 3);
    assert_eq!(count(&mut s, "minecraft:experience_orb"), 0);
    fake::fired();
    fake::clear_answers();
}

#[test]
fn a_cancelled_tame_names_the_owner() {
    let mut s = server("life-tame");
    let w = s.game.summon("minecraft:wolf", [2.5, 100.0, 2.5]).unwrap();
    fake::listen();
    fake::answer(ids::BREED_TAME, vec![CANCELLED]);
    let e = s.game.entities.get(w).unwrap();
    assert!(crate::mobs::tame_cancelled(e, 77));
    let mut r = fake::read(&fake::fired()[0].1);
    assert_eq!(r.int(), Some(1), "the tame sub kind");
    assert_eq!(
        (r.int(), r.str().as_deref()),
        (Some(w), Some("minecraft:wolf"))
    );
    r.double();
    r.double();
    r.double();
    assert_eq!(r.int(), Some(77));
    fake::clear_answers();
}

#[test]
fn mobs_moving_to_another_world_ask_the_teleport_event() {
    let mut s = server("life-across");
    let z = s
        .game
        .summon("minecraft:zombie", [2.5, 100.0, 2.5])
        .unwrap();
    fake::listen();
    fake::answer_with(ids::ENTITY_TELEPORT, 2, |p| {
        for v in [5.0, 70.0, 5.0, 0.0, 0.0] {
            p.double(v);
        }
        p.int(2);
    });
    let from = [2.5, 100.0, 2.5, 0.0, 0.0];
    let to = s
        .game
        .entity_teleport_event(z, 1, from, [0.5, 64.0, 0.5], [0.0, 0.0]);
    assert_eq!(to, Some((2, [5.0, 70.0, 5.0], [0.0, 0.0])));
    let mut r = fake::read(&fake::fired()[0].1);
    assert_eq!(r.int(), Some(z));
    skip_entity_rest(&mut r);
    for _ in 0..10 {
        r.double();
    }
    assert_eq!((r.int(), r.int()), (Some(0), Some(1)), "both worlds");
    fake::answer(ids::ENTITY_TELEPORT, vec![CANCELLED]);
    let to = s
        .game
        .entity_teleport_event(z, 1, from, [0.5, 64.0, 0.5], [0.0, 0.0]);
    assert_eq!(to, None);
    fake::fired();
    fake::clear_answers();
}

#[test]
fn riders_of_a_vanished_vehicle_hear_an_exit_they_cannot_cancel() {
    let mut s = server("life-release");
    let boat = s
        .game
        .summon("minecraft:oak_boat", [2.5, 100.0, 2.5])
        .unwrap();
    let rider = s
        .game
        .summon("minecraft:zombie", [2.5, 100.0, 2.5])
        .unwrap();
    if let Some(v) = s.game.entities.get_mut(boat) {
        v.passengers = vec![rider];
        v.removed = true;
    }
    if let Some(r) = s.game.entities.get_mut(rider) {
        r.vehicle = Some(boat);
    }
    s.game.ridden.entry(boat).or_default().riders.push(rider);
    fake::listen();
    fake::answer(
        magnetite_entity::plugin_hooks::ids::VEHICLE,
        vec![CANCELLED],
    );
    crate::vehicles::tick(&mut s.game);
    let r = s.game.entities.get(rider).unwrap();
    assert_eq!(r.vehicle, None, "the rider is free even after a cancel");
    let exits: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::VEHICLE)
        .collect();
    assert_eq!(exits.len(), 1);
    let mut p = fake::read(&exits[0].1);
    assert_eq!(p.int(), Some(magnetite_entity::vehicle_events::sub::EXIT));
    assert_eq!(p.int(), Some(boat));
    skip_entity_rest(&mut p);
    assert_eq!(p.int(), Some(rider));
    skip_entity_rest(&mut p);
    assert_eq!(p.int(), Some(0), "not cancellable");
    fake::clear_answers();
}

#[test]
fn bone_meal_on_grass_fires_one_fertilize_event() {
    let mut s = server("life-fertilize");
    let grass = magnetite_block::state::default_of("minecraft:grass_block");
    let air = magnetite_block::state::default_of("minecraft:air");
    let y = 80;
    s.game.with_level(|level| {
        for x in 0..12 {
            for z in 0..12 {
                magnetite_block::Level::write(level, [x, y, z], grass);
                for up in 1..4 {
                    magnetite_block::Level::write(level, [x, y + up, z], air);
                }
            }
        }
    });
    fake::listen();
    fake::fired();
    let mut flowers = false;
    // Bone meal may roll no flower.
    for _ in 0..8 {
        s.game.with_level(|level| {
            let pos = [6, y, 6];
            magnetite_block::ticking::fertilize(level, pos, 5, |l| {
                magnetite_block::ticking::bonemeal(l, pos)
            });
        });
        let fired: Vec<_> = fake::fired()
            .into_iter()
            .filter(|(k, _)| *k == ids::BLOCK_FERTILIZE)
            .collect();
        assert!(fired.len() <= 1, "one event per use, {}", fired.len());
        let Some((_, payload)) = fired.first() else {
            continue;
        };
        let mut r = fake::read(payload);
        assert_eq!(
            (r.int(), r.int(), r.int(), r.int()),
            (Some(6), Some(y), Some(6), Some(5))
        );
        let n = r.int().unwrap();
        for _ in 0..n {
            let (_, _, _) = (r.int(), r.int(), r.int());
            let state = r.int().unwrap() as u32;
            // The grass grows directly while flowers come from features.
            flowers |= magnetite_block::ticking::in_tag(state, "minecraft:flowers");
        }
    }
    assert!(flowers, "the flowers of the features joined the event");
}

#[test]
fn bone_meal_grows_one_feature_on_a_block_in_a_tick() {
    let mut s = server("life-one-feature");
    let blocks = ["moss_block", "crimson_nylium"].map(|n| format!("minecraft:{n}"));
    let spots = [[4, 80, 6], [9, 80, 6]];
    s.game.with_level(|level| {
        for (at, block) in spots.iter().zip(&blocks) {
            let state = magnetite_block::state::default_of(block);
            magnetite_block::Level::write(level, *at, state);
        }
    });
    let info = s.game.world_info();
    let mut out = crate::blocks::BlockOut::default();
    let mut level = crate::blocks::GameLevel::new(&mut s.game.chunks, info, 1, &mut out);
    for _ in 0..50 {
        for at in spots {
            assert!(magnetite_block::ticking::bonemeal(&mut level, at));
        }
    }
    let grown: Vec<_> = out.features.iter().map(|f| f.1).collect();
    assert_eq!(grown, spots.map(|[x, y, z]| [x, y + 1, z]));
}

#[test]
fn client_options_read_back_by_kind() {
    use magnetite_protocol::packets::config::ClientInformation;
    let info = ClientInformation {
        language: "en_us".into(),
        view_distance: 9,
        chat_visibility: 1,
        chat_colors: false,
        skin_parts: 0x41,
        main_hand: 0,
        text_filtering: true,
        allows_listing: false,
        particle_status: 2,
    };
    let got: Vec<_> = (3..=10)
        .map(|k| crate::host::client_option(&info, k))
        .collect();
    let want = ["9", "1", "0", "65", "0", "1", "0", "2"];
    assert_eq!(got, want.map(|w| Some(w.to_owned())));
    assert_eq!(crate::host::client_option(&info, 11), None);
}
