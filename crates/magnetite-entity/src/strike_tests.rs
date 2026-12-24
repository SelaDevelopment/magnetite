use super::*;
use crate::entity::NearPlayer;
use crate::mob::new_mob;
use crate::{BlockView, Rng, spawned};

struct Flat;

impl BlockView for Flat {
    fn block(&self, _x: i32, y: i32, _z: i32) -> u32 {
        u32::from(y < 0)
    }
}

impl Level for Flat {
    fn tick(&self) -> u64 {
        1
    }

    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }

    fn player(&self, _id: i32) -> Option<NearPlayer> {
        None
    }
}

// The arrow a mob shoots at a player ten blocks away.
fn arrow_of(name: &str, bow: &ItemStack) -> Entity<std::convert::Infallible> {
    arrow_with(name, bow, 1.0)
}

fn arrow_with(name: &str, bow: &ItemStack, power: f32) -> Entity<std::convert::Infallible> {
    let kind = magnetite_data::entities::by_name(name).expect("type");
    let mob = new_mob(1, kind, Vec3::ZERO, Rng::new(3)).expect("a mob");
    let mut e: Entity<()> = spawned(mob);
    e.set_equipment(MAINHAND, bow.clone());
    let t = NearPlayer {
        id: 2,
        pos: Vec3::new(10.0, 0.0, 0.0),
        eye_height: 1.62,
        attackable: true,
    };
    let mut fx = Vec::new();
    e.shoot_arrow_at(&t, power, &Flat, &mut fx);
    fx.into_iter()
        .find_map(|f| match f {
            Effect::Spawn(a) => Some(*a),
            _ => None,
        })
        .expect("an arrow")
}

fn bow(enchants: &[(&str, i32)]) -> ItemStack {
    crate::enchant_fx::enchanted_stack("bow", enchants)
}

#[test]
fn a_stray_tips_its_arrows() {
    let a = arrow_of("minecraft:stray", &bow(&[]));
    let item = a.thing().and_then(|t| t.api.item.clone()).expect("item");
    let effects = item_info::potion_contents(&item).custom_effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].details.duration, 600);
    let plain = arrow_of("minecraft:skeleton", &bow(&[]));
    let item = plain
        .thing()
        .and_then(|t| t.api.item.clone())
        .expect("item");
    assert!(item_info::potion_contents(&item).custom_effects.is_empty());
}

#[test]
fn a_weak_shot_hurts_less() {
    let damage = |power| {
        let a = arrow_with("minecraft:skeleton", &bow(&[]), power);
        match a.thing().map(|t| &t.kind) {
            Some(ThingKind::Arrow { base_damage, .. }) => *base_damage,
            _ => panic!("an arrow"),
        }
    };
    let (full, weak) = (damage(1.0), damage(0.1));
    assert!(full > 1.4 && weak < 1.1, "{full} and {weak}");
}

#[test]
fn a_skeleton_uses_the_enchantments_of_its_bow() {
    let a = arrow_of("minecraft:skeleton", &bow(&[("flame", 1), ("punch", 2)]));
    let Some(ThingKind::Arrow { base_damage, .. }) = a.thing().map(|t| &t.kind) else {
        panic!("an arrow");
    };
    assert!((1.4..=2.9).contains(base_damage), "{base_damage}");
    let items = a.shot_items();
    let names: Vec<&str> = items.iter().map(|i| item_info::item_name(i.item)).collect();
    assert_eq!(names, ["arrow", "bow"]);
}
