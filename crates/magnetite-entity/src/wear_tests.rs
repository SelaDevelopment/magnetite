// Unit tests of what entities tell when they change their gear.

use super::same_item;
use crate::entity::{Effect, Entity, spawned};
use crate::gameevent::GameEvent;
use crate::item_info::{component, equip_slot, may_wear};
use crate::math::{Rng, Vec3};
use crate::mob::equip::{BODY, HEAD, MAINHAND, SADDLE};
use crate::mob::new_mob;
use crate::physics::tests::item;
use crate::put_component;
use crate::stand::{StandUse, new_stand};
use magnetite_data::entities;
use magnetite_data::registries::{DATA_COMPONENT_TYPE, SOUND_EVENT};
use magnetite_protocol::types::{ComponentValue, Holder, HolderIdSet, ItemStack, SoundDef};

const AT: Vec3 = Vec3::new(0.5, 0.0, 0.5);

fn kind(name: &str) -> u32 {
    entities::by_name(name).expect("kind").id
}

fn mob(name: &str) -> Entity<()> {
    let kind = entities::by_name(name).expect("kind");
    let mut e = spawned(new_mob(4, kind, AT, Rng::new(3)).expect("mob"));
    e.age = 5;
    e
}

// Paper that goes on a head with its own sound for one kind of wearer.
fn hat(wearer: Option<&str>) -> ItemStack {
    let mut stack = item("paper");
    let helmet = item("iron_helmet");
    let Some(ComponentValue::Equippable(worn)) = component(&helmet, "equippable") else {
        panic!("a helmet is worn");
    };
    let mut worn = worn.clone();
    worn.allowed_entities = wearer.map(|w| HolderIdSet::Ids(vec![kind(w) as i32]));
    worn.equip_sound = Some(Holder::Direct(SoundDef {
        id: "pack:hat".to_owned(),
        fixed_range: None,
    }));
    let id = DATA_COMPONENT_TYPE.id("equippable").expect("component") as i32;
    put_component(&mut stack, id, ComponentValue::Equippable(worn));
    stack
}

fn holds(fx: &Effect, text: &str) -> bool {
    let Effect::Sound { packet, .. } = fx else {
        return false;
    };
    packet.windows(text.len()).any(|w| w == text.as_bytes())
}

fn heard(fx: &[Effect]) -> Vec<GameEvent> {
    let event = |f: &Effect| match f {
        Effect::GameEvent(g) => Some(g.event),
        _ => None,
    };
    fx.iter().filter_map(event).collect()
}

#[test]
fn custom_wear_settings_count() {
    let any = hat(None);
    assert_eq!(equip_slot(&any), Some("head"));
    assert_eq!(equip_slot(&item("shield")), Some("offhand"));
    assert!(may_wear(&any, kind("minecraft:zombie")));
    let picky = hat(Some("minecraft:cow"));
    assert!(may_wear(&picky, kind("minecraft:cow")));
    assert!(!may_wear(&picky, kind("minecraft:zombie")));
    assert!(!may_wear(&item("paper"), kind("minecraft:zombie")));
    let z = mob("minecraft:zombie");
    assert!(holds(
        &z.equip_sound(HEAD, &any, 1).expect("sound"),
        "pack:hat"
    ));
    assert!(z.equip_sound(MAINHAND, &any, 1).is_none(), "not worn there");
}

#[test]
fn saddles_sound_like_their_mount() {
    let saddle = item("saddle");
    let of = |name: &str| {
        let e = mob(name);
        match e.equip_sound(SADDLE, &saddle, 1) {
            Some(Effect::Sound { packet, .. }) => packet,
            _ => panic!("{name} is silent"),
        }
    };
    let expected = |name: &str| crate::sound_packet(name, 6, AT, 1.0, 1.0, 1).expect("sound");
    assert_eq!(
        of("minecraft:horse"),
        expected("minecraft:entity.horse.saddle")
    );
    assert_eq!(of("minecraft:pig"), expected("minecraft:entity.pig.saddle"));
    assert!(
        SOUND_EVENT
            .id("minecraft:entity.camel_husk.saddle")
            .is_some()
    );
}

#[test]
fn listeners_hear_gear_go_on_and_off() {
    let mut z = mob("minecraft:zombie");
    let mut fx = Vec::new();
    z.set_equipment(HEAD, item("iron_helmet"));
    z.set_equipment(MAINHAND, item("stick"));
    z.set_equipment(HEAD, ItemStack::empty());
    z.sound_out_equipment(&mut fx);
    let expected = [GameEvent::Equip, GameEvent::Unequip, GameEvent::Unequip];
    assert_eq!(heard(&fx), expected);
    fx.clear();
    z.set_equipment(MAINHAND, item("stick"));
    z.leave_equipment(MAINHAND, ItemStack::empty());
    z.sound_out_equipment(&mut fx);
    assert!(
        fx.is_empty(),
        "the same item and a used up one stay unheard"
    );
    let mut young = mob("minecraft:horse");
    young.age = 0;
    young.set_equipment(BODY, item("iron_horse_armor"));
    young.sound_out_equipment(&mut fx);
    assert!(fx.is_empty(), "spawn gear is silent");
}

#[test]
fn a_stand_makes_the_sound_of_what_it_wears() {
    let mut e: Entity<()> = spawned(new_stand(7, AT, Rng::new(2)));
    e.age = 5;
    let mut fx = Vec::new();
    let open = &mut |_: usize, _: &ItemStack| false;
    let used = e.stand_use(&hat(None), false, 1.0, open, &mut fx);
    assert!(matches!(used, StandUse::Done(_)));
    assert!(same_item(&e.equipment(HEAD), &hat(None)));
    assert_eq!(heard(&fx), [GameEvent::Equip]);
    assert_eq!(fx.iter().filter(|f| holds(f, "pack:hat")).count(), 1);
    fx.clear();
    let shield = item("shield");
    let used = e.stand_use(&shield, false, 1.0, open, &mut fx);
    assert!(matches!(used, StandUse::Fail), "a stand without arms");
}
