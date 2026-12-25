// Unit tests of what entities tell when they change their gear.

use crate::entity::{Effect, Entity, spawned};
use crate::gameevent::GameEvent;
use crate::math::{Rng, Vec3};
use crate::mob::equip::{BODY, HEAD, MAINHAND};
use crate::mob::new_mob;
use crate::physics::tests::item;
use magnetite_data::entities;
use magnetite_protocol::types::ItemStack;

const AT: Vec3 = Vec3::new(0.5, 0.0, 0.5);

fn mob(name: &str) -> Entity<()> {
    let kind = entities::by_name(name).expect("kind");
    let mut e = spawned(new_mob(4, kind, AT, Rng::new(3)).expect("mob"));
    e.age = 5;
    e
}

fn heard(fx: &[Effect]) -> Vec<GameEvent> {
    let event = |f: &Effect| match f {
        Effect::GameEvent(g) => Some(g.event),
        _ => None,
    };
    fx.iter().filter_map(event).collect()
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
