// Tests for data driven dispense behaviours from item components, data packs and the dropper list.

use super::container::{read_items, write_items};
use super::testlevel::TestLevel;
use crate::level::Level;
use crate::ticking::testlevel::stack;
use magnetite_data::registries::DATA_COMPONENT_TYPE;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack, TypedComponent};
use magnetite_world::BlockEntity;
use std::collections::HashMap;

fn world() -> TestLevel {
    let mut l = TestLevel::new();
    l.floor(-6..=6, -6..=6);
    l
}

fn machine(l: &mut TestLevel, block: &str, item: ItemStack) {
    l.put([0, 1, 0], block, &[("facing", "east")]);
    let mut items = vec![ItemStack::empty(); 9];
    items[0] = item;
    write_items(l.block_entity_mut([0, 1, 0]).unwrap(), &items);
}

fn fire(l: &mut TestLevel) {
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(6);
}

fn first(l: &TestLevel) -> ItemStack {
    read_items(l.block_entity([0, 1, 0]).unwrap(), 9)[0].clone()
}

fn events(l: &TestLevel, id: i32) -> usize {
    l.level_events.iter().filter(|e| e.0 == id).count()
}

fn spawned(l: &TestLevel) -> Vec<&str> {
    l.spawned.iter().map(|s| s.0.as_str()).collect()
}

fn played(l: &TestLevel, sound: &str) -> bool {
    l.sounds.iter().any(|s| s == sound)
}

fn with_behavior(mut s: ItemStack, value: Tag) -> ItemStack {
    s.components.added.push(TypedComponent::named(
        "minecraft:dispense_behavior",
        ComponentValue::Nbt(value),
    ));
    s
}

fn entry(kind: &str, fields: Vec<(&str, Tag)>) -> Tag {
    let mut c = Compound::new();
    c.insert("type".into(), Tag::String(kind.into()));
    for (k, v) in fields {
        c.insert(k.into(), v);
    }
    Tag::Compound(c)
}

fn shot(sound: Option<Tag>) -> Tag {
    let mut fields = vec![
        (
            "offset",
            Tag::List(vec![Tag::Double(0.0), Tag::Double(0.1), Tag::Double(0.0)]),
        ),
        ("scale", Tag::Double(0.7)),
        ("power", Tag::Float(1.1)),
        ("uncertainty", Tag::Float(6.0)),
    ];
    if let Some(s) = sound {
        fields.push(("sound", s));
    }
    entry("minecraft:shoot_projectile", fields)
}

// Clears the data pack files of a test even when it fails.
struct Overlay;

impl Drop for Overlay {
    fn drop(&mut self) {
        magnetite_data::files::set_overlay(HashMap::new());
    }
}

#[test]
fn an_inline_list_tries_each_behaviour_in_order() {
    let mut l = world();
    let list = Tag::List(vec![shot(None), entry("minecraft:spawn_tnt", Vec::new())]);
    machine(
        &mut l,
        "dispenser",
        with_behavior(stack("minecraft:stick", 2), list),
    );
    fire(&mut l);
    assert_eq!(spawned(&l), ["minecraft:tnt"], "a stick is no projectile");
    assert_eq!(first(&l).count, 1);
    assert_eq!((events(&l, 1000), events(&l, 2000)), (1, 1));
    assert_eq!(events(&l, 1001), 0);
}

#[test]
fn a_registry_id_replaces_the_item_default() {
    let mut l = world();
    let ball = with_behavior(
        stack("minecraft:snowball", 2),
        Tag::String("minecraft:default".into()),
    );
    machine(&mut l, "dispenser", ball);
    fire(&mut l);
    assert_eq!(spawned(&l), ["minecraft:item"]);
    assert!(!played(&l, "minecraft:block.dispenser.launch"));
    assert_eq!(events(&l, 1000), 1);
    assert_eq!(first(&l).count, 1);
}

#[test]
fn a_data_pack_changes_a_registry_entry() {
    let mut l = world();
    machine(&mut l, "dispenser", stack("minecraft:armor_stand", 2));
    fire(&mut l);
    assert_eq!(spawned(&l), ["minecraft:armor_stand"]);
    assert!(played(&l, "minecraft:entity.armor_stand.place"));

    let mut l = world();
    machine(&mut l, "dispenser", stack("minecraft:armor_stand", 2));
    {
        let _reset = Overlay;
        let file = br#"[{"type": "minecraft:drop_item"}]"#.to_vec();
        magnetite_data::files::set_overlay(HashMap::from([(
            "dispense_behavior/armor_stand.json".to_owned(),
            file,
        )]));
        fire(&mut l);
    }
    assert_eq!(spawned(&l), ["minecraft:item"]);
    assert_eq!(first(&l).count, 1);
}

#[test]
fn the_dropper_inserts_or_drops_whatever_the_item() {
    let mut l = world();
    l.put([1, 1, 0], "chest", &[]);
    l.set_block_entity([1, 1, 0], BlockEntity::new("minecraft:chest"));
    machine(&mut l, "dropper", stack("minecraft:snowball", 2));
    fire(&mut l);
    let chest = read_items(l.block_entity([1, 1, 0]).unwrap(), 27);
    assert_eq!(chest.iter().map(|s| s.count).sum::<i32>(), 1);
    assert!(l.spawned.is_empty());
    let clicks = [1000, 1001, 2000].map(|id| events(&l, id));
    assert_eq!(clicks, [0, 0, 0], "inserting plays nothing");

    let mut l = world();
    machine(&mut l, "dropper", stack("minecraft:snowball", 2));
    fire(&mut l);
    assert_eq!(spawned(&l), ["minecraft:item"], "a dropper never shoots");
    assert_eq!((events(&l, 1000), events(&l, 2000)), (1, 1));
}

#[test]
fn an_item_without_the_component_only_clicks() {
    let mut l = world();
    let mut s = stack("minecraft:stick", 2);
    let kind = DATA_COMPONENT_TYPE
        .id("minecraft:dispense_behavior")
        .unwrap() as i32;
    s.components.removed.push(kind);
    machine(&mut l, "dispenser", s);
    fire(&mut l);
    assert!(l.spawned.is_empty());
    assert_eq!(first(&l).count, 2);
    assert_eq!((events(&l, 1001), events(&l, 2000)), (1, 1));
    assert_eq!(events(&l, 1000), 0);
}

#[test]
fn shots_play_their_sound_events() {
    let mut l = world();
    machine(&mut l, "dispenser", stack("minecraft:snowball", 1));
    fire(&mut l);
    assert_eq!(spawned(&l), ["minecraft:snowball"]);
    assert!(played(&l, "minecraft:block.dispenser.launch"));
    assert_eq!((events(&l, 1000), events(&l, 1002)), (0, 0));
    assert_eq!(events(&l, 2000), 1);

    let mut l = world();
    machine(&mut l, "dispenser", stack("minecraft:fire_charge", 1));
    fire(&mut l);
    assert_eq!(spawned(&l), ["minecraft:small_fireball"]);
    assert!(played(&l, "minecraft:entity.blaze.shoot"));
    assert_eq!(events(&l, 1018), 0);

    let mut l = world();
    let pitch = entry(
        "minecraft:uniform",
        vec![
            ("min_inclusive", Tag::Float(0.5)),
            ("max_exclusive", Tag::Float(1.0)),
        ],
    );
    let mut sound = Compound::new();
    sound.insert(
        "sound".into(),
        Tag::String("minecraft:entity.ghast.shoot".into()),
    );
    sound.insert("volume".into(), Tag::Float(1.0));
    sound.insert("pitch".into(), pitch);
    let list = Tag::List(vec![shot(Some(Tag::Compound(sound)))]);
    let ball = with_behavior(stack("minecraft:snowball", 1), list);
    machine(&mut l, "dispenser", ball);
    fire(&mut l);
    assert_eq!(spawned(&l), ["minecraft:snowball"]);
    assert!(played(&l, "minecraft:entity.ghast.shoot"));
    assert!(!played(&l, "minecraft:block.dispenser.launch"));
}

#[test]
fn honeycomb_waxes_copper_through_its_transformer() {
    let mut l = world();
    l.put([1, 1, 0], "copper_block", &[]);
    machine(&mut l, "dispenser", stack("minecraft:honeycomb", 2));
    fire(&mut l);
    assert_eq!(l.name([1, 1, 0]), "minecraft:waxed_copper_block");
    assert_eq!(first(&l).count, 1);
    assert!(l.spawned.is_empty());

    let mut l = world();
    l.put([1, 1, 0], "stone", &[]);
    machine(&mut l, "dispenser", stack("minecraft:honeycomb", 2));
    fire(&mut l);
    assert_eq!(spawned(&l), ["minecraft:item"], "nothing to wax drops it");
}

#[test]
fn flint_and_steel_with_nothing_to_light_fails() {
    let mut l = world();
    l.put([1, 1, 0], "stone", &[]);
    machine(&mut l, "dispenser", stack("minecraft:flint_and_steel", 1));
    fire(&mut l);
    assert_eq!(events(&l, 1001), 1);
    assert_eq!(crate::items::stack::damage(&first(&l)), 0);
    assert!(!played(&l, "minecraft:item.flintandsteel.use"));
}

#[test]
fn a_shulker_box_is_placed_facing_the_dispenser() {
    let mut l = world();
    l.put([1, 0, 0], "air", &[]);
    machine(&mut l, "dispenser", stack("minecraft:shulker_box", 1));
    fire(&mut l);
    assert_eq!(l.name([1, 1, 0]), "minecraft:shulker_box");
    assert_eq!(l.prop([1, 1, 0], "facing"), Some("east"));
    assert!(first(&l).is_empty());
    assert_eq!(events(&l, 1000), 1);
}
