// The entity behind a broken block in its loot, as the this parameter and through its slots.

use super::*;
use crate::ticking::testlevel::TestLevel;
use crate::{Dir, Shot, flags};
use magnetite_entity::SlotSnapshot;
use magnetite_entity::loot::{LootEntity, set_pack_loot_tables};
use serde_json::json;

const AT: Pos = [0, 1, 0];

fn named(items: &[ItemStack]) -> Vec<(&'static str, i32)> {
    let name = |s: &ItemStack| {
        let id = magnetite_data::registries::ITEM.name(s.item as u32);
        (id.unwrap_or("?"), s.count)
    };
    items.iter().map(name).collect()
}

fn dropped(l: &TestLevel) -> Vec<(&'static str, i32)> {
    let stacks: Vec<ItemStack> = l.items.iter().map(|(_, s)| s.clone()).collect();
    named(&stacks)
}

fn player(id: i32, slots: &[(i32, &str, i32)]) -> KillerGear {
    let read = |n: i32| {
        let found = slots.iter().find(|s| s.0 == n)?;
        Some(stack::stack_of(found.1, found.2))
    };
    KillerGear {
        entity: LootEntity {
            id,
            kind: "minecraft:player".into(),
            living: true,
            ..Default::default()
        },
        slots: Some(Arc::new(SlotSnapshot::of(id, read))),
        ..Default::default()
    }
}

#[test]
fn snow_drops_only_for_whoever_breaks_it() {
    let mut l = TestLevel::new();
    let snow = crate::state::default_of("minecraft:snow");
    let mut roll = |entity| {
        let params = LootParams {
            entity,
            ..Default::default()
        };
        named(&drops_with(&mut l, snow, AT, &params))
    };
    assert_eq!(roll(None), []);
    assert_eq!(roll(Some(7)), [("minecraft:snowball", 1)]);
}

#[test]
fn a_shot_breaks_a_chorus_flower_and_drops_it() {
    let shoot = |shot: Shot<'_>| {
        let mut l = TestLevel::new();
        l.put([0, 0, 0], "minecraft:end_stone");
        l.put(AT, "minecraft:chorus_flower");
        let s = l.block(AT);
        crate::behaviour(s).projectile_hit(&mut l, s, AT, [0.5, 2.0, 0.5], Dir::Up, &shot);
        (crate::state::name(l.block(AT)), dropped(&l))
    };
    let arrow = Shot {
        id: Some(31),
        may_break: true,
        ..Shot::of("minecraft:arrow")
    };
    let flower = vec![("minecraft:chorus_flower", 1)];
    assert_eq!(shoot(arrow), ("minecraft:air", flower));
    // Without the right to break blocks the shot does nothing.
    let soft = Shot {
        may_break: false,
        ..arrow
    };
    assert_eq!(shoot(soft), ("minecraft:chorus_flower", vec![]));
    // A flower nobody broke drops nothing.
    let mut l = TestLevel::new();
    l.put(AT, "minecraft:chorus_flower");
    crate::update::destroy_block_by(&mut l, AT, true, None, flags::LIMIT);
    assert_eq!(dropped(&l), []);
}

#[test]
fn a_shot_pot_breaks_into_its_sherds() {
    let mut l = TestLevel::new();
    l.put(AT, "minecraft:decorated_pot");
    let side = |id: &str| {
        let mut c = Compound::new();
        c.insert("id".into(), Tag::from(id));
        Tag::Compound(c)
    };
    let mut sides = Compound::new();
    sides.insert("front".into(), side("minecraft:angler_pottery_sherd"));
    sides.insert("back".into(), side("minecraft:brick"));
    let mut be = BlockEntity::new("minecraft:decorated_pot");
    be.data.insert("sherds".into(), Tag::Compound(sides));
    l.set_block_entity(AT, be);
    let s = l.block(AT);
    let shot = Shot {
        id: Some(31),
        may_break: true,
        ..Shot::of("minecraft:arrow")
    };
    crate::behaviour(s).projectile_hit(&mut l, s, AT, [0.5, 1.5, 0.0], Dir::North, &shot);
    let sherds = [
        ("minecraft:brick", 1),
        ("minecraft:angler_pottery_sherd", 1),
    ];
    assert_eq!(dropped(&l), sherds);
}

#[test]
fn block_tables_reach_the_slots_of_both_entities() {
    let from = |who: &str| {
        json!({"rolls": 1, "entries": [{
            "type": "minecraft:slots",
            "slot_source": {"type": "minecraft:slot_range", "source": who, "slots": "hotbar.0"}
        }]})
    };
    let table = json!({"pools": [from("this"), from("interacting_entity")]});
    set_pack_loot_tables(HashMap::from([("minecraft:blocks/barrier".into(), table)]));
    let mut l = TestLevel::new();
    l.party = vec![
        player(7, &[(0, "minecraft:diamond", 3)]),
        player(8, &[(0, "minecraft:emerald", 2)]),
    ];
    let barrier = crate::state::default_of("minecraft:barrier");
    let mut roll = |entity, interacting| {
        let params = LootParams {
            entity,
            interacting,
            ..Default::default()
        };
        named(&drops_with(&mut l, barrier, AT, &params))
    };
    assert_eq!(roll(Some(7), None), [("minecraft:diamond", 3)]);
    assert_eq!(
        roll(Some(7), Some(8)),
        [("minecraft:diamond", 3), ("minecraft:emerald", 2)]
    );
    // An entity nothing is known of has no slots.
    assert_eq!(roll(Some(9), None), []);
    set_pack_loot_tables(HashMap::new());
}
