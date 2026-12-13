// Slots entries of mob loot that reach the attacker, the direct attacker and the last player.

use super::*;
use crate::entity::spawned;
use crate::loot::{KillerGear, LootEntity, set_pack_loot_tables, with_killers};
use crate::physics::tests::TestWorld;
use crate::{DamageSource, SlotSnapshot};
use magnetite_protocol::types::ItemStack;
use std::collections::HashMap;
use std::sync::Arc;

const PLAYER: i32 = 40;
const ARROW: i32 = 41;

fn item(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).unwrap();
    ItemStack::new(id as i32, count)
}

fn party(id: i32, kind: &str, held: &'static str) -> KillerGear {
    KillerGear {
        entity: LootEntity {
            id,
            kind: kind.into(),
            ..Default::default()
        },
        slots: Some(Arc::new(SlotSnapshot::of(id, |n| {
            (n == 98).then(|| item(held, 2))
        }))),
        ..Default::default()
    }
}

// A world whose only player is known to the loot of mobs.
struct Home(TestWorld);

impl crate::physics::BlockView for Home {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block(x, y, z)
    }
}

impl Level for Home {
    fn tick(&self) -> u64 {
        1
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::entity::NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<crate::entity::NearPlayer> {
        None
    }
    fn loot_party(&self, id: i32) -> Option<KillerGear> {
        (id == PLAYER).then(|| party(PLAYER, "minecraft:player", "diamond"))
    }
}

// A cow whose table drops what three roles of the kill hold in the main hand.
fn cow() -> Entity<()> {
    let roles = ["attacker", "direct_attacker", "attacking_player"];
    let pools: Vec<_> = roles
        .iter()
        .map(|who| {
            serde_json::json!({"rolls": 1, "entries": [{
                "type": "minecraft:slots",
                "slot_source": {"type": "minecraft:slot_range", "source": who, "slots": "weapon.mainhand"}
            }]})
        })
        .collect();
    let table = serde_json::json!({ "pools": pools });
    set_pack_loot_tables(HashMap::from([("test:roles".to_string(), table)]));
    let kind = magnetite_data::entities::by_name("cow").unwrap();
    let mut e = spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).unwrap());
    e.set_death_loot_table(Some("test:roles"));
    e
}

fn dropped(fx: &[Effect]) -> Vec<(i32, i32)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Spawn(e) => e.item().map(|i| (i.stack.item, i.stack.count)),
            _ => None,
        })
        .collect()
}

fn pair(name: &str) -> (i32, i32) {
    (item(name, 2).item, 2)
}

#[test]
fn a_player_blow_gives_the_same_slots_to_every_role() {
    let mut c = cow();
    let src = DamageSource::player_attack(PLAYER, Vec3::ZERO);
    let mut fx = Vec::new();
    with_killers(vec![party(PLAYER, "minecraft:player", "diamond")], || {
        c.hurt(&src, 100.0, 5, &mut fx)
    });
    assert_eq!(dropped(&fx), [pair("diamond"); 3]);
}

#[test]
fn a_projectile_is_the_direct_attacker() {
    let mut c = cow();
    let src = DamageSource::player_attack(PLAYER, Vec3::ZERO).dealt_by(ARROW);
    let gear = vec![
        party(PLAYER, "minecraft:player", "diamond"),
        party(ARROW, "minecraft:arrow", "arrow"),
    ];
    let mut fx = Vec::new();
    with_killers(gear, || c.hurt(&src, 100.0, 5, &mut fx));
    let all = [pair("diamond"), pair("arrow"), pair("diamond")];
    assert_eq!(dropped(&fx), all);
}

#[test]
fn the_last_player_still_counts_after_a_fall() {
    let mut c = cow();
    let mut fx = Vec::new();
    let home = Home(TestWorld::default());
    let src = DamageSource::player_attack(PLAYER, Vec3::ZERO);
    c.hurt(&src, 1.0, 1, &mut fx);
    c.tick_mob(&home, &mut fx);
    fx.clear();
    c.hurt(&DamageSource::fall(), 100.0, 60, &mut fx);
    assert_eq!(
        dropped(&fx),
        [pair("diamond")],
        "only the player role is left"
    );
}
