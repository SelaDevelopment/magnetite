// Plugins change what players do with items.

use crate::entities::LeaseView;
use crate::game::test_server::{TestServer, on_tile};
use crate::menu_asks::tests::{Fired, of, run, send, server};
use crate::packets::PlayerCtx;
use magnetite_entity::Effect;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_jvm::events as ev;
use magnetite_jvm::wire::WireWriter;
use magnetite_protocol::packets::play::{EntityHand, UseItem};
use magnetite_protocol::types::ItemStack;
use magnetite_protocol::{Decode as _, Packet as _};
use parking_lot::Mutex;

fn hold(s: &mut TestServer, item: &str) {
    s.game.run_console_capture(&format!(
        "item replace entity @a weapon.mainhand with minecraft:{item}"
    ));
}

fn use_item(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let p = UseItem {
        hand: EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: -80.0,
    };
    send(ctx, &p);
}

// Uses the held item while plugins answer. Returns the events and the spawned kinds.
fn using(s: &mut TestServer, id: i32, answers: &(dyn Fn() + Sync)) -> (Fired, Vec<&'static str>) {
    let (fired, out) = run(s, id, answers, &use_item);
    let kinds = out.effects.iter().filter_map(|e| match e {
        Effect::Spawn(e) => Some(e.kind.name.trim_start_matches("minecraft:")),
        _ => None,
    });
    let kinds = kinds.collect();
    s.tick();
    (fired, kinds)
}

fn slot(s: &mut TestServer, id: i32, slot: usize) -> ItemStack {
    let e = s.game.entities.get(id).expect("player");
    e.player().expect("player").inventory.slots[slot].clone()
}

fn held(s: &mut TestServer, id: i32, at: usize) -> (&'static str, i32) {
    let item = slot(s, id, at);
    if item.is_empty() {
        return ("air", 0);
    }
    let name = magnetite_inventory::stack::item_name(item.item);
    (name.trim_start_matches("minecraft:"), item.count)
}

#[test]
fn a_plugin_spares_or_stops_a_thrown_item() {
    let (mut s, id) = server("deeds-throw");
    hold(&mut s, "snowball 5");
    let (fired, spawned) = using(&mut s, id, &|| {});
    assert!(of(&fired, ids::PLAYER_LAUNCH).is_some());
    assert_eq!(spawned, ["snowball"]);
    assert_eq!(held(&mut s, id, 0), ("snowball", 4));
    let (_, spawned) = using(&mut s, id, &|| {
        fake::answer_with(ids::PLAYER_LAUNCH, 0, |p| {
            p.int(0);
        });
    });
    assert_eq!(spawned, ["snowball"]);
    assert_eq!(held(&mut s, id, 0), ("snowball", 4), "spared");
    let (_, spawned) = using(&mut s, id, &|| {
        fake::answer(ids::PLAYER_LAUNCH, vec![CANCELLED]);
    });
    assert!(spawned.is_empty(), "it stayed in the hand");
    assert_eq!(held(&mut s, id, 0), ("snowball", 4));
}

#[test]
fn armor_in_the_hand_swaps_with_the_worn_piece() {
    let (mut s, id) = server("deeds-swap");
    hold(&mut s, "iron_helmet");
    using(&mut s, id, &|| {
        fake::answer(ids::EQUIPMENT_SWAP, vec![CANCELLED]);
    });
    assert_eq!(held(&mut s, id, 39), ("air", 0));
    using(&mut s, id, &|| {});
    assert_eq!(held(&mut s, id, 39), ("iron_helmet", 1));
    assert_eq!(held(&mut s, id, 0), ("air", 0));
    hold(&mut s, "iron_helmet");
    let (fired, _) = using(&mut s, id, &|| {});
    let same = of(&fired, ids::EQUIPMENT_SWAP);
    assert!(same.is_none(), "the same piece does not swap");
    hold(&mut s, "diamond_helmet");
    using(&mut s, id, &|| {});
    assert_eq!(held(&mut s, id, 39), ("diamond_helmet", 1));
    assert_eq!(held(&mut s, id, 0), ("iron_helmet", 1));
    let bound = "item replace entity @a armor.head with \
                 golden_helmet[enchantments={binding_curse:1}]";
    s.game.run_console_capture(bound);
    using(&mut s, id, &|| {});
    let kept = held(&mut s, id, 39);
    assert_eq!(kept, ("golden_helmet", 1), "the curse keeps it on");
}

#[test]
fn a_crossbow_takes_the_arrows_plugins_allow() {
    let (mut s, id) = server("deeds-ammo");
    hold(&mut s, "crossbow");
    s.game
        .run_console_capture("item replace entity @a inventory.0 with arrow 3");
    let empty = slot(&mut s, id, 0);
    let draws = |s: &mut TestServer| {
        let e = s.game.entities.get(id).expect("player");
        e.player().expect("player").actions.using_hand().is_some()
    };
    let (fired, _) = using(&mut s, id, &|| {
        fake::answer(ids::READY_ARROW, vec![CANCELLED]);
    });
    assert!(of(&fired, ids::READY_ARROW).is_some());
    assert!(!draws(&mut s), "no arrow may be shot");
    using(&mut s, id, &|| {});
    assert!(draws(&mut s));
    let tick = s.game.tick;
    let e = s.game.entities.get_mut(id).expect("player");
    let p = e.player_mut().expect("player");
    p.actions.set_use_left(tick, 72000 - 25);
    let (fired, _) = run(
        &mut s,
        id,
        &|| {
            fake::answer_with(ids::LOAD_CROSSBOW, 0, |p| {
                p.int(0);
            });
        },
        &|ctx| crate::interact::player_tick(ctx),
    );
    assert!(of(&fired, ids::LOAD_CROSSBOW).is_some());
    assert_eq!(held(&mut s, id, 9), ("arrow", 3), "the ammo is spared");
    assert_ne!(slot(&mut s, id, 0), empty, "the crossbow is loaded");
}

#[test]
fn an_arrow_on_the_ground_goes_where_plugins_want() {
    let (mut s, id) = server("deeds-pickup");
    s.game
        .run_console_capture("execute at @p run summon arrow ~ ~0.1 ~ {pickup:1b}");
    let ids = s.game.entities.ids();
    let arrow = ids.into_iter().find(|id| {
        let e = s.game.entities.get(*id);
        e.is_some_and(|e| e.kind.name == "minecraft:arrow")
    });
    let arrow = arrow.expect("the arrow");
    if let Some(t) = s.game.entities.get_mut(arrow).and_then(|e| e.thing_mut())
        && let magnetite_entity::ThingKind::Arrow {
            in_ground, shake, ..
        } = &mut t.kind
    {
        *in_ground = true;
        *shake = 0;
    }
    let mut touch = |answer: Option<Vec<u8>>| {
        let got = Mutex::new((Vec::new(), false));
        on_tile(&mut s, id, &|lease, shared| {
            fake::listen();
            fake::fired();
            if let Some(a) = &answer {
                fake::answer(ids::PICKUP_ARROW, a.clone());
            }
            let view = LeaseView::new(lease, shared);
            // Safe because the test runs this one tile alone.
            let e = unsafe { shared.entities.get_unchecked(arrow) }.expect("the arrow");
            let mut fx = Vec::new();
            crate::mobs::arrow_pickup(&view, arrow, e, &mut fx);
            fake::clear_answers();
            *got.lock() = (fake::fired(), !fx.is_empty());
        });
        let found = (0..36).any(|i| held(&mut s, id, i) == ("arrow", 1));
        let (fired, taken) = got.into_inner();
        (fired, taken, found)
    };
    let (fired, taken, found) = touch(Some(vec![CANCELLED]));
    let mut r = of(&fired, ids::PICKUP_ARROW).expect("asked");
    assert_eq!(r.int(), Some(id));
    r.int();
    assert_eq!(r.str().as_deref(), Some("minecraft:item"));
    assert!(!taken && !found, "it stays");
    let (_, taken, found) = touch(None);
    assert!(taken && found, "the player has it");
}

#[test]
fn plugins_set_how_tired_a_player_gets() {
    let (mut s, id) = server("deeds-tired");
    fake::listen();
    let e = s.game.entities.get_mut(id).expect("player");
    let mut tired = || {
        let before = crate::survival::state(e).expect("state").exhaustion;
        crate::survival::add_exhaustion(e, 0.5, super::Tired::Attack);
        crate::survival::state(e).expect("state").exhaustion - before
    };
    assert!((tired() - 0.5).abs() < 1.0e-5);
    fake::answer_with(ids::EXHAUSTION, 0, |p| {
        p.double(2.0);
    });
    assert!((tired() - 2.0).abs() < 1.0e-5);
    fake::answer(ids::EXHAUSTION, vec![CANCELLED]);
    assert!(tired().abs() < 1.0e-5);
    fake::clear_answers();
}

#[test]
fn a_player_kept_awake_never_skips_the_night() {
    let (mut s, id) = server("deeds-sleep");
    fake::listen();
    fake::fired();
    fake::answer(ids::DEEP_SLEEP, vec![CANCELLED]);
    let e = s.game.entities.get_mut(id).expect("player");
    crate::survival::state(e).expect("state").sleeping = Some([0, 64, 0]);
    for _ in 0..150 {
        crate::survival::sleep::tick(e);
    }
    let asked = fake::fired();
    let asked = asked.iter().filter(|(k, _)| *k == ids::DEEP_SLEEP);
    assert_eq!(asked.count(), 1);
    assert!(crate::survival::state(e).expect("state").sleep_ticks < 0);
    fake::clear_answers();
}

#[test]
fn plugins_decide_whether_an_item_flies_to_a_player() {
    use magnetite_protocol::packets::play::TakeItemEntity;
    let (mut s, id) = server("deeds-fly");
    let mut touch = |answer: Option<u8>| {
        s.game
            .run_console_capture("execute at @p run summon item ~ ~0.1 ~ {Item:{id:clay,count:3}}");
        let ids = s.game.entities.ids();
        let item = ids.into_iter().find(|id| {
            let e = s.game.entities.get(*id);
            e.is_some_and(|e| e.item().is_some())
        });
        let item = item.expect("the item");
        let got = Mutex::new(Vec::new());
        on_tile(&mut s, id, &|lease, shared| {
            if let Some(a) = answer {
                crate::plugin_events::fake::answer(ev::PICKUP_ITEM, move |_| vec![a]);
            }
            let view = LeaseView::new(lease, shared);
            // Safe because the test runs this one tile alone.
            let e = unsafe { shared.entities.get_unchecked(item) }.expect("the item");
            let mut fx = Vec::new();
            crate::entities::pickup(&view, item, e, &mut fx);
            crate::plugin_events::fake::forget();
            let flights = fx.iter().filter_map(|f| match f {
                Effect::Tracking { packet, .. } => {
                    let mut r = packet.as_slice();
                    let kind = magnetite_protocol::read_varint(&mut r).ok()?;
                    (kind == TakeItemEntity::ID).then(|| TakeItemEntity::decode(&mut r).ok())?
                }
                _ => None,
            });
            *got.lock() = flights.map(|t| (t.collector_id, t.amount)).collect();
        });
        s.game.run_console_capture("kill @e[type=item]");
        s.tick();
        let taken = (0..36).any(|i| held(&mut s, id, i).0 == "clay");
        s.game.run_console_capture("clear @a clay");
        (got.into_inner(), taken)
    };
    assert_eq!(touch(None), (vec![(id, 3)], true));
    assert_eq!(touch(Some(4)), (vec![(id, 3)], true));
    assert_eq!(touch(Some(0)), (vec![], true), "taken in silence");
    assert_eq!(touch(Some(5)), (vec![(id, 3)], false), "only the flight");
    assert_eq!(touch(Some(1)), (vec![], false));
}

#[test]
fn another_projectile_takes_the_place_of_a_bolt() {
    let (mut s, id) = server("deeds-bolt");
    let mut shoot = |answer: Vec<u8>| {
        hold(&mut s, "crossbow[charged_projectiles=[{id:arrow}]]");
        let loaded = slot(&mut s, id, 0);
        let (fired, spawned) = using(&mut s, id, &|| {
            fake::answer(ids::SHOOT_BOW, answer.clone());
        });
        assert!(of(&fired, ids::SHOOT_BOW).is_some());
        let launched = of(&fired, ids::PROJECTILE_LAUNCH).is_some();
        (spawned, launched, slot(&mut s, id, 0) == loaded)
    };
    let answer = |flies: i32| {
        let mut w = WireWriter::new();
        w.int(1).int(flies);
        let mut out = vec![0];
        out.extend(w.finish());
        out
    };
    assert_eq!(shoot(answer(1)), (vec!["arrow"], true, false));
    assert_eq!(shoot(answer(0)), (vec![], false, false), "replaced");
    assert_eq!(shoot(vec![CANCELLED]), (vec![], false, false));
}

#[test]
fn a_trident_on_its_way_back_comes_only_to_its_owner() {
    let (mut s, id) = server("deeds-trident");
    s.game
        .run_console_capture("execute at @p run summon trident ~ ~0.1 ~ {pickup:0b}");
    let ids = s.game.entities.ids();
    let trident = ids.into_iter().find(|id| {
        let e = s.game.entities.get(*id);
        e.is_some_and(|e| e.kind.name == "minecraft:trident")
    });
    let trident = trident.expect("the trident");
    let taken = |s: &mut TestServer, owner: i32, returns: bool| {
        let e = s.game.entities.get_mut(trident).expect("the trident");
        e.set_no_physics(returns);
        e.thing_mut().expect("a thing").owner = Some(owner);
        let got = Mutex::new(false);
        on_tile(s, id, &|lease, shared| {
            let view = LeaseView::new(lease, shared);
            // Safe because the test runs this one tile alone.
            let e = unsafe { shared.entities.get_unchecked(trident) }.expect("the trident");
            let mut fx = Vec::new();
            crate::mobs::arrow_pickup(&view, trident, e, &mut fx);
            *got.lock() = !fx.is_empty();
        });
        got.into_inner()
    };
    let other = s
        .game
        .summon("minecraft:cow", [8.5, 70.0, 0.5])
        .expect("a cow");
    assert!(!taken(&mut s, id, false), "it still flies");
    assert!(!taken(&mut s, other, true), "it belongs to someone else");
    assert!(taken(&mut s, id, true));
}

#[test]
fn a_player_makes_one_map_in_a_tick() {
    let (mut s, id) = server("deeds-maps");
    hold(&mut s, "map 20");
    let last = |s: &TestServer| s.game.maps.lock().raise(-1);
    let first = last(&s);
    for made in 1..=2 {
        let (_, _) = run(&mut s, id, &|| {}, &|ctx| {
            for _ in 0..10 {
                use_item(ctx);
            }
        });
        s.tick();
        assert_eq!(last(&s), first + made);
        assert_eq!(held(&mut s, id, 0), ("map", 20 - made));
    }
}
