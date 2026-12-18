// Tests of experience orbs, trades and what villagers remember.

use super::*;
use crate::entities::LeaseView;
use crate::game::test_server::{TestServer, on_tile};
use crate::menu_asks::tests::{beside, got, hold, put, run, send, server};
use crate::mob_world::tests::of_kind;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_entity::{DamageSource, Deed, Effect, GameOp, OrbReason};
use magnetite_inventory::stack::{item_id, make};
use magnetite_protocol::packets::play::{ContainerClick, MerchantOffers, OpenScreen};
use magnetite_protocol::types::{HashedStack, ItemCost, MerchantOffer};
use std::sync::Mutex;

const ORB: &str = "minecraft:experience_orb";

// Value, merged count and origin of every orb.
fn orbs(s: &mut TestServer) -> Vec<(i32, i32, OrbOrigin)> {
    of_kind(s, ORB)
        .into_iter()
        .filter_map(|id| s.game.ent(id)?.orb().map(|o| (o.value, o.count, o.origin)))
        .collect()
}

// Ticks an orb on its tile. Returns what plugins heard about its choice of a player.
fn fly(s: &mut TestServer, player: i32, orb: i32) -> Vec<String> {
    let heard = Mutex::new(Vec::new());
    on_tile(s, player, &|lease, shared| {
        fake::listen();
        fake::clear_answers();
        fake::fired();
        // Safe because the test runs this one tile alone.
        let e = unsafe { shared.entities.get_unchecked(orb) }.expect("an orb");
        e.tick_orb(&LeaseView::new(lease, shared), &mut Vec::new());
        let chosen = fake::fired()
            .into_iter()
            .filter(|f| f.0 == ids::ENTITY_TARGET);
        let told = chosen.map(|f| String::from_utf8_lossy(&f.1).into_owned());
        heard.lock().unwrap().extend(told);
    });
    heard.into_inner().unwrap()
}

#[test]
fn an_orb_lets_go_of_a_player_who_turns_into_a_spectator() {
    let (mut s, id) = server("orb-spectator");
    let p = s.game.ent(id).expect("player").pos;
    let at = [p.x + 5.0, p.y, p.z];
    let orb = s.game.summon(ORB, at).expect("an orb");
    let why = fly(&mut s, id, orb);
    assert!(
        why.len() == 1 && why[0].contains("CLOSEST_PLAYER"),
        "{why:?}"
    );
    assert!(fly(&mut s, id, orb).is_empty());
    s.game.run_console_capture("gamemode spectator @a");
    let why = fly(&mut s, id, orb);
    assert!(
        why.len() == 1 && why[0].contains("FORGOT_TARGET"),
        "{why:?}"
    );
    assert!(fly(&mut s, id, orb).is_empty());
}

// A point far from the player who would pick orbs up.
fn far(s: &mut TestServer, id: i32) -> Vec3 {
    let p = s.game.ent(id).expect("player").pos;
    Vec3::new(p.x + 9.5, p.y, p.z + 0.5)
}

fn offer(cost: &str, count: i32, result: &str) -> MerchantOffer {
    MerchantOffer {
        cost_a: ItemCost {
            item: item_id(cost),
            count,
            components: Vec::new(),
        },
        result: make(result, 1),
        cost_b: None,
        out_of_stock: false,
        uses: 0,
        max_uses: 8,
        xp: 2,
        special_price_diff: 0,
        price_multiplier: 1.0,
        demand: 0,
        no_orb: false,
    }
}

#[test]
fn experience_splits_into_orbs_that_know_their_origin() {
    let (mut s, id) = server("orb-origin");
    let at = far(&mut s, id);
    let me = s.game.ent(id).expect("player").uuid;
    let from = uuid::Uuid::from_u128(7);
    let award = Award::new(at, 20, OrbReason::EntityDeath).by(Some(id), Some(from));
    s.game.award(award);
    let origin = OrbOrigin {
        reason: OrbReason::EntityDeath,
        trigger: Some(me),
        source: Some(from),
    };
    assert_eq!(orbs(&mut s), [(17, 1, origin), (3, 1, origin)]);
    // The save keeps it.
    let first = of_kind(&mut s, ORB)[0];
    let tag = magnetite_entity::nbt::entity_to_nbt(s.game.ent(first).expect("orb")).expect("tag");
    let back = magnetite_entity::nbt::entity_from_nbt(ORB, at, &tag, 999).expect("orb");
    assert_eq!(back.orb().map(|o| o.origin), Some(origin));
}

#[test]
fn many_equal_orbs_in_one_place_join() {
    let (mut s, id) = server("orb-join");
    let at = far(&mut s, id);
    for _ in 0..300 {
        s.game.award(Award::new(at, 3, OrbReason::BlockBreak));
    }
    let all = orbs(&mut s);
    assert!(all.len() <= 40, "{} orbs", all.len());
    assert_eq!(all.iter().map(|o| o.1).sum::<i32>(), 300);
    // A single orb never joins.
    let before = all.len();
    s.game.award(Award::new(at, 3, OrbReason::Breed).whole());
    assert_eq!(orbs(&mut s).len(), before + 1);
}

#[test]
fn a_trade_gives_experience_and_the_villager_remembers_it() {
    let (mut s, id) = server("trade-orb");
    let at = beside(&mut s, id).map(f64::from);
    let v = s.game.summon("minecraft:villager", at).expect("villager");
    {
        let e = s.game.entities.get_mut(v).expect("villager");
        e.trade_offers();
        let t = e.mob_mut().and_then(|m| m.x.trading.as_mut());
        let t = t.expect("trades");
        t.profession = "farmer".into();
        t.offers = vec![offer("minecraft:wheat", 1, "minecraft:emerald")];
        e.set_trading_player(Some(id));
    }
    hold(&mut s, id, make("minecraft:wheat", 5));
    run(&mut s, id, &|| {}, &|ctx| {
        // Safe because the villager stands in this tile.
        let e = unsafe { ctx.shared.entities.get_unchecked(v) }.expect("villager");
        let m = crate::mobs::trades(e, ctx.player).expect("trades");
        crate::containers::show_trades(ctx, m);
    });
    let window = got::<OpenScreen>(&mut s)
        .last()
        .map(|o| o.container_id)
        .expect("the screen");
    let click = |slot: i16| ContainerClick {
        container_id: window,
        state_id: 0,
        slot,
        button: 0,
        input: 0,
        changed_slots: Vec::new(),
        carried: HashedStack::Empty,
    };
    // The first hotbar slot follows the three trade slots and the inventory.
    let (_, out) = run(&mut s, id, &|| {}, &|ctx| {
        send(ctx, &click(30));
        send(ctx, &click(0));
        send(ctx, &click(2));
        crate::mobs::apply_trades(ctx);
    });
    let awards: Vec<Award> = out
        .effects
        .iter()
        .filter_map(|e| match e {
            Effect::Game(GameOp::Award(a)) => Some(*a),
            _ => None,
        })
        .collect();
    let [award] = awards[..] else {
        panic!("one orb, not {awards:?}");
    };
    let e = s.game.ent(v).expect("villager");
    assert!((3..=6).contains(&award.amount) && award.whole, "{award:?}");
    assert_eq!(award.reason, OrbReason::VillagerTrade);
    assert_eq!((award.trigger, award.source), (Some(id), Some(e.uuid)));
    let t = e.mob().and_then(|m| m.x.trading.as_ref()).expect("trades");
    assert_eq!((t.xp, t.offers[0].uses), (2, 1));
    // The villager thinks better of the player and tells the open screen.
    let me = s.game.ent(id).expect("player").uuid;
    for _ in 0..3 {
        s.tick();
    }
    let e = s.game.ent(v).expect("villager");
    assert_eq!(e.villager_reputation(me), 2);
    let sent = got::<MerchantOffers>(&mut s);
    let last = sent.last().expect("offers");
    assert_eq!(last.offers[0].special_price_diff, -2);
    assert!(last.show_progress && last.can_restock);
}

#[test]
fn villagers_remember_who_hurt_them_and_who_killed_a_neighbour() {
    let (mut s, id) = server("villager-hurt");
    let at = beside(&mut s, id).map(f64::from);
    let victim = s.game.summon("minecraft:villager", at).expect("villager");
    let near = [at[0] + 2.0, at[1], at[2]];
    let witness = s.game.summon("minecraft:villager", near).expect("villager");
    for _ in 0..25 {
        s.tick();
    }
    let me = s.game.ent(id).expect("player").uuid;
    let pos = s.game.ent(id).expect("player").pos;
    let tick = s.game.tick;
    let hit = |s: &mut TestServer, damage: f32, at: u64| {
        let mut fx = Vec::new();
        let src = DamageSource::player_attack(id, pos);
        let e = s.game.entities.get_mut(victim).expect("villager");
        e.hurt(&src, damage, at, &mut fx);
        s.game.apply_effects(fx);
    };
    hit(&mut s, 1.0, tick);
    let rep = |s: &TestServer, v| s.game.ent(v).map_or(0, |e| e.villager_reputation(me));
    assert_eq!((rep(&s, victim), rep(&s, witness)), (-25, 0));
    hit(&mut s, 100.0, tick + 40);
    assert_eq!(rep(&s, witness), -125, "five for every point of a murder");
    s.game.reputation(witness, id, Deed::Trade);
    assert_eq!(rep(&s, witness), -123);
}

#[test]
fn a_grindstone_gives_orbs_at_the_block() {
    let (mut s, id) = server("grind-orb");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:grindstone", &[]);
    let mut sword = make("minecraft:iron_sword", 1);
    let sharp = magnetite_protocol::types::EnchantmentLevel {
        enchantment: magnetite_data::network::registry("minecraft:enchantment")
            .and_then(|r| r.id_of("minecraft:sharpness"))
            .expect("sharpness") as i32,
        level: 5,
    };
    magnetite_inventory::stack::set_enchantments(&mut sword, vec![sharp], false);
    hold(&mut s, id, sword);
    run(&mut s, id, &|| {}, &|ctx| {
        crate::containers::open_block(ctx, at)
    });
    let window = got::<OpenScreen>(&mut s)
        .last()
        .map(|o| o.container_id)
        .expect("the screen");
    let click = |slot: i16| ContainerClick {
        container_id: window,
        state_id: 0,
        slot,
        button: 0,
        input: 1,
        changed_slots: Vec::new(),
        carried: HashedStack::Empty,
    };
    let (fired, out) = run(
        &mut s,
        id,
        &|| {
            fake::answer_with(ids::FURNACE_EXP, 0, |p| {
                p.int(9);
            });
        },
        &|ctx| {
            send(ctx, &click(30));
            send(ctx, &click(2));
        },
    );
    assert!(fired.iter().any(|f| f.0 == ids::FURNACE_EXP));
    let [award] = out.blocks.awards[..] else {
        panic!("one award, not {:?}", out.blocks.awards);
    };
    assert_eq!((award.amount, award.reason), (9, OrbReason::Grindstone));
    assert_eq!(award.pos, Vec3::from_array(at.map(|v| f64::from(v) + 0.5)));
    assert!(out.blocks.level_events.iter().any(|e| e.0 == 1042));
}

#[test]
fn blocks_drop_nothing_without_the_block_drops_rule() {
    let (mut s, id) = server("no-block-drops");
    let at = beside(&mut s, id);
    let up = [at[0], at[1] + 4, at[2]];
    let broken = |s: &mut TestServer, on: bool| {
        let rules = &mut s.game.world.cmd.rules;
        rules.set(rule::BLOCK_DROPS, Value::Bool(on));
        put(s, up, "minecraft:diamond_ore", &[]);
        s.game.with_level(|l| {
            magnetite_block::destroy_block(l, up, true, magnetite_block::flags::LIMIT);
            magnetite_block::loot::pop_xp(l, up, 5, None);
        });
        let items = of_kind(s, "minecraft:item").len();
        (items, orbs(s).len())
    };
    assert_eq!(broken(&mut s, false), (0, 0));
    let (items, xp) = broken(&mut s, true);
    assert!(xp > 0, "{items} items and {xp} orbs");
}
