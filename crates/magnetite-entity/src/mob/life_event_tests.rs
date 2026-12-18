// Unit tests of the life events through the fake hooks.

use super::new_mob;
use crate::entity::{DamageSource, Effect, Entity, spawned};
use crate::entity_events::{Who, change_block_as, teleport_across};
use crate::math::{Rng, Vec3};
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{Answer, CANCELLED, fake, ids};

fn mob(id: i32, name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    spawned(new_mob(id, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(1)).unwrap())
}

// A reader past the world index and the named entity of a payload.
fn after_entity(payload: &[u8]) -> (Answer, i32, String) {
    let mut r = fake::read(payload);
    let id = r.int().unwrap();
    let kind = r.str().unwrap();
    r.double();
    r.double();
    r.double();
    (r, id, kind)
}

// Skips the type and position of an entity whose id was read.
fn skip_entity_rest(r: &mut Answer) {
    r.str();
    r.double();
    r.double();
    r.double();
}

fn explosions(fx: &[Effect]) -> Vec<(f32, bool)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Explode(x) => Some((x.power, x.fire)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_cancelled_creeper_cools_down_and_a_new_radius_applies() {
    fake::listen();
    let mut e = mob(3, "minecraft:creeper");
    let max = e.m().x.max_swell;
    e.m().x.swell = max - 1;
    e.m().x.ignited = true;
    fake::answer(ids::EXPLOSION_PRIME, vec![CANCELLED]);
    let mut fx = Vec::new();
    e.tick_creeper(&mut fx);
    assert!(explosions(&fx).is_empty());
    assert_eq!(e.m().x.swell, 0, "the swell resets like Paper");
    assert!(!e.m().x.ignited && !e.removed);
    let fired = fake::fired();
    assert_eq!(fired.len(), 1);
    let (mut r, id, kind) = after_entity(&fired[0].1);
    assert_eq!((id, kind.as_str()), (3, "minecraft:creeper"));
    assert_eq!((r.double(), r.int()), (Some(3.0), Some(0)));

    fake::answer_with(ids::EXPLOSION_PRIME, 0, |p| {
        p.double(5.0).int(1);
    });
    e.m().x.swell = max - 1;
    e.m().x.ignited = true;
    e.tick_creeper(&mut fx);
    assert_eq!(explosions(&fx), vec![(5.0, true)]);
    assert!(e.removed);
    fake::fired();
    fake::clear_answers();
}

#[test]
fn a_cancelled_tnt_is_used_up_without_a_blast() {
    fake::listen();
    let world = TestWorld::default();
    let tnt = crate::thing::new_tnt(5, Vec3::new(0.5, 0.0, 0.5), 1, None, false, Rng::new(2));
    let mut e: Entity<()> = spawned(tnt);
    fake::answer(ids::EXPLOSION_PRIME, vec![CANCELLED]);
    let mut fx = Vec::new();
    e.tick_thing(&world, &mut fx);
    assert!(explosions(&fx).is_empty());
    assert!(e.removed, "Paper removes the tnt anyway");
    let fired = fake::fired();
    let (mut r, _, kind) = after_entity(&fired[0].1);
    assert_eq!(kind, "minecraft:tnt");
    assert_eq!((r.double(), r.int()), (Some(4.0), Some(0)));
    fake::clear_answers();
}

#[test]
fn crystals_ask_before_they_blow_and_explosions_only_break_them() {
    fake::listen();
    let pos = Vec3::new(0.5, 1.0, 0.5);
    let mut e: Entity<()> =
        spawned(crate::thing::new_static(6, "minecraft:end_crystal", pos, Rng::new(3)).unwrap());
    fake::answer(ids::EXPLOSION_PRIME, vec![CANCELLED]);
    let mut fx = Vec::new();
    let hit = DamageSource::named("minecraft:generic");
    assert!(
        !e.hurt_thing(&hit, 1.0, 0, &mut fx),
        "a cancel keeps the crystal"
    );
    assert!(!e.removed && explosions(&fx).is_empty());
    assert_eq!(fake::fired().len(), 1);
    let blast = DamageSource::named("minecraft:explosion");
    assert!(e.hurt_thing(&blast, 1.0, 0, &mut fx));
    assert!(e.removed && explosions(&fx).is_empty());
    assert!(fake::fired().is_empty(), "nothing primes on an explosion");
    fake::clear_answers();
}

#[test]
fn air_changes_ask_plugins_and_a_cancel_keeps_the_supply() {
    fake::listen();
    let world = TestWorld::default();
    let mut e = mob(7, "minecraft:cod");
    let full = e.air_supply();
    let dry = |e: &mut Entity<()>, fx: &mut Vec<Effect>| {
        let before = e.air_supply();
        e.tick_gills(before, &world, fx);
    };
    fake::answer(ids::AIR_CHANGE, vec![CANCELLED]);
    let mut fx = Vec::new();
    dry(&mut e, &mut fx);
    assert_eq!(e.air_supply(), full, "the cancel keeps the air");
    let fired = fake::fired();
    assert_eq!(fired.len(), 1);
    let (mut r, id, _) = after_entity(&fired[0].1);
    assert_eq!((id, r.int()), (7, Some(full - 1)));

    fake::answer_with(ids::AIR_CHANGE, 0, |p| {
        p.int(250);
    });
    dry(&mut e, &mut fx);
    assert_eq!(e.air_supply(), 250, "a listener sets the amount");
    fake::fired();
    fake::clear_answers();
}

#[test]
fn slime_splits_ask_the_count_then_the_transform() {
    fake::listen();
    let mut e = mob(9, "minecraft:slime");
    e.set_cube_size(4);
    fake::answer_with(ids::TRANSFORM, 0, |p| {
        p.int(1);
    });
    let mut fx = Vec::new();
    e.split_cube(&mut fx);
    let spawned: Vec<_> = fx
        .iter()
        .filter(|f| matches!(f, Effect::Spawn(_)))
        .collect();
    assert_eq!(spawned.len(), 1, "the listener asked for one cube");
    let fired = fake::fired();
    assert_eq!(fired.len(), 2);
    let mut split = fake::read(&fired[0].1);
    assert_eq!(split.int(), Some(1), "the split sub kind");
    assert_eq!(split.int(), Some(9));
    skip_entity_rest(&mut split);
    assert!((2..=4).contains(&split.int().unwrap()));
    let mut t = fake::read(&fired[1].1);
    assert_eq!(t.int(), Some(0), "the transform sub kind");
    assert_eq!(t.int(), Some(9));
    skip_entity_rest(&mut t);
    assert_eq!(t.str().as_deref(), Some("SPLIT"));
    assert_eq!(t.int(), Some(1));
    assert_eq!(
        (t.int(), t.str().as_deref()),
        (Some(-1), Some("minecraft:slime"))
    );

    fake::answer(ids::TRANSFORM, vec![CANCELLED]);
    let mut fx = Vec::new();
    e.split_cube(&mut fx);
    assert!(fx.iter().all(|f| !matches!(f, Effect::Spawn(_))));
    assert_eq!(
        fake::fired().len(),
        1,
        "a cancelled split asks nothing more"
    );
    fake::clear_answers();
}

#[test]
fn villagers_ask_for_new_offers_and_restocks() {
    fake::listen();
    let mut e = mob(11, "minecraft:villager");
    e.m().x.trading.as_mut().unwrap().profession = "farmer".into();
    fake::answer(ids::VILLAGER_TRADE, vec![CANCELLED]);
    let (offers, _, _) = e.trade_offers().unwrap();
    assert!(offers.is_empty(), "cancelled offers never arrive");
    let fired = fake::fired();
    assert!(!fired.is_empty());
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(0), "the acquire sub kind");
    assert_eq!(r.int(), Some(11));
    r.str();
    r.double();
    r.double();
    r.double();
    assert!(!r.item().unwrap().is_empty(), "the result");
    assert!(r.int().unwrap() >= 1, "the ingredients");

    fake::clear_answers();
    let (offers, _, _) = e.trade_offers().unwrap();
    assert!(offers.is_empty() && fake::fired().is_empty(), "asked once");
    e.set_offers(None);
    let (offers, _, _) = e.trade_offers().unwrap();
    assert!(!offers.is_empty());
    fake::fired();
    for o in &mut e.m().x.trading.as_mut().unwrap().offers {
        o.uses = 5;
    }
    let mut brain = super::brain::VillagerBrain::new(&mut Rng::new(4));
    fake::answer(ids::VILLAGER_TRADE, vec![CANCELLED]);
    e.restock(&mut brain, 100);
    let t = e.m().x.trading.as_ref().unwrap();
    assert!(
        t.offers.iter().all(|o| o.uses == 5),
        "a cancel keeps the uses"
    );
    let mut r = fake::read(&fake::fired()[0].1);
    assert_eq!(r.int(), Some(1), "the replenish sub kind");

    // A listener may change the offer before its uses reset.
    let first = t.offers[0].clone();
    fake::answer_with(ids::VILLAGER_TRADE, 0, |p| {
        p.item(&first.result).int(1);
        let cost = magnetite_protocol::types::ItemStack::new(first.cost_a.item, 3);
        p.item(&cost).int(5).int(99).int(1).int(first.xp);
        p.double(0.2).int(0).int(0);
    });
    e.restock(&mut brain, 200);
    let t = e.m().x.trading.as_ref().unwrap();
    assert!(t.offers.iter().all(|o| o.uses == 0 && o.max_uses == 99));
    assert_eq!(t.offers[0].cost_a.count, 3);
    fake::fired();
    fake::clear_answers();
}

#[test]
fn a_villager_makes_its_offers_when_it_checks_its_stock() {
    fake::listen();
    let mut e = mob(12, "minecraft:villager");
    e.set_profession("farmer");
    let mut brain = super::brain::VillagerBrain::new(&mut Rng::new(4));
    let world = TestWorld::default();
    fake::fired();
    assert!(!e.should_restock(&mut brain, &world, 20), "nothing is used");
    let asked = |id: u16| fake::fired().iter().filter(|f| f.0 == id).count();
    let made = asked(ids::VILLAGER_TRADE);
    assert!(made > 0);
    assert_eq!(e.trade_offers().unwrap().0.len(), made);
    // Used offers need a restock and are not made again.
    e.use_offer(0);
    assert!(e.should_restock(&mut brain, &world, 40));
    assert_eq!(asked(ids::VILLAGER_TRADE), 0);
    // A new profession brings new offers.
    e.set_profession("mason");
    assert!(!e.should_restock(&mut brain, &world, 60));
    assert!(asked(ids::VILLAGER_TRADE) > 0);
}

#[test]
fn grazing_without_griefing_starts_cancelled() {
    fake::listen();
    let me = Who {
        id: 2,
        kind: "minecraft:sheep",
        pos: [0.5, 1.0, 0.5],
    };
    assert!(
        change_block_as(me, [0, 0, 0], 9, true),
        "no answer keeps the cancel"
    );
    let fired = fake::fired();
    let (mut r, _, _) = after_entity(&fired[0].1);
    assert_eq!(
        (r.int(), r.int(), r.int(), r.int()),
        (Some(0), Some(0), Some(0), Some(9))
    );
    assert_eq!(r.int(), Some(1), "the pre cancelled flag");
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![0]);
    assert!(
        !change_block_as(me, [0, 0, 0], 9, true),
        "a listener allows it"
    );
    fake::fired();
    fake::clear_answers();
}

// A block world with the player that cast a bobber.
struct Angler(TestWorld);

impl crate::physics::BlockView for Angler {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block(x, y, z)
    }
}

impl crate::entity::Level for Angler {
    fn holds(&self, _id: i32, _test: &dyn Fn(i32) -> bool) -> bool {
        true
    }
    fn tick(&self) -> u64 {
        0
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::entity::NearPlayer> {
        None
    }
    fn player(&self, id: i32) -> Option<crate::entity::NearPlayer> {
        (id == 1).then_some(crate::entity::NearPlayer {
            id,
            pos: Vec3::new(0.5, 10.0, 0.5),
            eye_height: 1.62,
            attackable: true,
        })
    }
}

#[test]
fn a_bobber_hitting_a_block_fires_the_hit_event() {
    fake::listen();
    let mut world = Angler(TestWorld::default());
    let wall = magnetite_data::blocks::default_state("stone").unwrap();
    for y in 0..20 {
        world.0.blocks.insert([0, y, 1], wall);
    }
    let eye = Vec3::new(0.5, 11.6, 0.5);
    let mut e: Entity<()> = spawned(crate::bobber::new_bobber(12, 1, eye, 0.0, 0.0, 0, 0));
    let mut fx = Vec::new();
    for _ in 0..6 {
        e.tick_bobber(&world, &mut fx);
    }
    let hits: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::PROJECTILE_HIT)
        .collect();
    assert_eq!(hits.len(), 1, "one hit for the wall");
    let (mut r, id, _) = after_entity(&hits[0].1);
    assert_eq!((id, r.int(), r.int()), (12, Some(-1), Some(1)));
    assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(11), Some(1)));
    assert_eq!(r.int(), Some(2), "the north face");
}

#[test]
fn teleports_to_another_world_name_both_worlds() {
    fake::listen();
    let me = Who {
        id: 4,
        kind: "minecraft:zombie",
        pos: [0.0; 3],
    };
    let from = [0.0, 64.0, 0.0, 0.0, 0.0];
    let to = [8.0, 70.0, 8.0, 90.0, 0.0];
    fake::answer_with(ids::ENTITY_TELEPORT, 2, |p| {
        for v in [1.0, 2.0, 3.0, 4.0, 5.0] {
            p.double(v);
        }
        p.int(2);
    });
    assert_eq!(
        teleport_across(me, from, to, [0, 1]),
        Some((2, [1.0, 2.0, 3.0, 4.0, 5.0]))
    );
    let fired = fake::fired();
    let (mut r, _, _) = after_entity(&fired[0].1);
    for _ in 0..10 {
        r.double();
    }
    assert_eq!((r.int(), r.int()), (Some(0), Some(1)));
    fake::answer(ids::ENTITY_TELEPORT, vec![CANCELLED]);
    assert_eq!(teleport_across(me, from, to, [0, 1]), None);
    fake::fired();
    fake::clear_answers();
}

#[test]
fn burning_meets_the_protection_before_it_runs_down() {
    let world = TestWorld::default();
    let burnt = |cooldown: i32| {
        let mut e = mob(7, "minecraft:cow");
        let m = e.m();
        (m.damage_cooldown, m.last_hurt, m.x.fire_ticks) = (cooldown, 1.0, 40);
        let before = m.health;
        e.tick_mob(&world, &mut Vec::new());
        let left = if cooldown > 10 { cooldown - 1 } else { 19 };
        assert_eq!(e.m().damage_cooldown, left);
        before - e.m().health
    };
    assert_eq!(burnt(11), 0.0, "still protected");
    assert_eq!(burnt(10), 1.0, "half of the time is over");
}
