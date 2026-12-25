// Ominous item spawners that drop or shoot an item above a trial.

use crate::Gone;
use crate::birth::SpawnReason;
use crate::dispense;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::ext::{Ext, make};
use crate::math::{Rng, Vec3, mth};
use crate::sound::{NEUTRAL, sound_packet};
use magnetite_data::entity_data::ominous_item_spawner::DATA_ITEM;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::convert::Infallible;

/// Ticks before the about to spawn sound.
const ABOUT_TO_SPAWN: i64 = 36;

/// State of an item spawner.
#[derive(Debug, Clone)]
pub struct ItemSpawnerData {
    /// Item it drops.
    pub item: ItemStack,
    /// Age at which the item comes out.
    pub after: i64,
}

/// An item spawner at a position.
pub fn new_item_spawner(
    id: i32,
    pos: Vec3,
    item: ItemStack,
    after: Option<i64>,
    mut rng: Rng,
) -> Entity<Infallible> {
    let after = after.unwrap_or_else(|| rng.int_between(60, 120) as i64);
    let mut e = make(
        "minecraft:ominous_item_spawner",
        id,
        pos,
        rng,
        Ext::ItemSpawner(Box::new(ItemSpawnerData {
            item: item.clone(),
            after,
        })),
    );
    e.no_gravity = true;
    e.meta.init(DATA_ITEM.index, MetaValue::ItemStack(item));
    e
}

fn triangle(rng: &mut Rng, center: f64, spread: f64) -> f64 {
    center + spread * (rng.next_double() - rng.next_double())
}

impl<P> Entity<P> {
    /// One tick of an item spawner.
    pub(crate) fn tick_item_spawner(
        &mut self,
        _level: &impl Level,
        d: &mut ItemSpawnerData,
        fx: &mut Vec<Effect>,
    ) {
        let age = self.thing().map_or(0, |t| t.age) as i64;
        let block = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        if age == d.after.saturating_sub(ABOUT_TO_SPAWN) {
            let at = Vec3::new(
                block[0] as f64 + 0.5,
                block[1] as f64 + 0.5,
                block[2] as f64 + 0.5,
            );
            let seed = self.rng.next_long();
            if let Some(packet) = sound_packet(
                "minecraft:block.trial_spawner.about_to_spawn_item",
                NEUTRAL,
                at,
                1.0,
                1.0,
                seed,
            ) {
                fx.push(Effect::Sound { pos: at, packet });
            }
        }
        if age < d.after {
            return;
        }
        if !d.item.is_empty() {
            self.spawn_item_from_spawner(&d.item, fx);
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: 3021,
                pos: block,
                data: 1,
            }));
            d.item = ItemStack::empty();
        }
        self.end_by(Gone::Death, fx);
    }

    // Shoots a projectile item straight down with its first shot or drops any other item.
    fn spawn_item_from_spawner(&mut self, item: &ItemStack, fx: &mut Vec<Effect>) {
        let mut one = item.clone();
        one.count = 1;
        if let Some(kind) = dispense::projectile_entity(item) {
            let shot = dispense::first_shot(item);
            if let Some(sound) = &shot.sound {
                let volume = sound.volume.sample(&mut self.rng);
                let pitch = sound.pitch.sample(&mut self.rng);
                let seed = self.rng.next_long();
                let at = self.pos;
                if let Some(packet) = sound_packet(&sound.sound, NEUTRAL, at, volume, pitch, seed) {
                    fx.push(Effect::Sound { pos: at, packet });
                }
            }
            let spread = 0.0172275 * f64::from(shot.uncertainty);
            let r = &mut self.rng;
            let v = Vec3::new(
                triangle(r, 0.0, spread),
                triangle(r, -1.0, spread),
                triangle(r, 0.0, spread),
            ) * f64::from(shot.power);
            let tag = dispense::projectile_data(kind, &one, [v.x, v.y, v.z]);
            if let Some(mut p) = crate::nbt::entity_from_nbt(kind, self.pos, &tag, 0) {
                p.vel = v;
                p.sync_velocity = true;
                p.birth.reason = SpawnReason::OminousItemSpawner;
                if let Some(t) = p.thing_mut() {
                    t.owner = Some(self.id);
                    t.owner_is_player = false;
                }
                fx.push(Effect::Spawn(Box::new(p)));
                return;
            }
        }
        let mut drop =
            crate::item::new_item(0, self.pos, one, None, 0, crate::entity::entity_rng());
        drop.birth.reason = SpawnReason::OminousItemSpawner;
        fx.push(Effect::Spawn(Box::new(drop)));
    }
}

/// Saved fields of an item spawner.
pub(crate) fn save(d: &ItemSpawnerData, tag: &mut Compound) {
    if !d.item.is_empty() {
        tag.insert(
            "item".into(),
            Tag::Compound(crate::item_nbt::item_to_nbt(&d.item)),
        );
    }
    tag.insert("spawn_item_after_ticks".into(), Tag::Long(d.after));
}

/// An item spawner from saved data.
pub(crate) fn load(id: i32, pos: Vec3, tag: &Compound) -> Entity<Infallible> {
    let item = tag
        .get("item")
        .and_then(Tag::as_compound)
        .and_then(crate::item_nbt::item_from_nbt)
        .unwrap_or_else(ItemStack::empty);
    // A missing time means at once.
    let after = tag
        .get("spawn_item_after_ticks")
        .and_then(Tag::as_i64)
        .unwrap_or(0);
    new_item_spawner(id, pos, item, Some(after), crate::entity::entity_rng())
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::registries::ITEM;

    fn drop_of(name: &str) -> Vec<Effect> {
        let item = ItemStack::new(ITEM.id(name).unwrap() as i32, 1);
        let at = Vec3::new(0.5, 10.0, 0.5);
        let mut e = new_item_spawner(1, at, item.clone(), Some(0), Rng::new(7));
        let mut fx = Vec::new();
        e.spawn_item_from_spawner(&item, &mut fx);
        fx
    }

    fn spawned(fx: &[Effect]) -> Vec<(&'static str, Vec3)> {
        fx.iter()
            .filter_map(|f| match f {
                Effect::Spawn(e) => Some((e.kind.name, e.vel)),
                _ => None,
            })
            .collect()
    }

    fn sounds(fx: &[Effect]) -> usize {
        fx.iter()
            .filter(|f| matches!(f, Effect::Sound { .. }))
            .count()
    }

    #[test]
    fn projectile_items_shoot_down_with_their_shot_sound() {
        let fx = drop_of("minecraft:wind_charge");
        let got = spawned(&fx);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "minecraft:wind_charge");
        assert!(got[0].1.y < -0.5, "{:?}", got[0].1);
        assert_eq!(sounds(&fx), 1, "the wind charge shot names a sound");
        let fx = drop_of("minecraft:arrow");
        assert_eq!(spawned(&fx)[0].0, "minecraft:arrow");
        assert_eq!(sounds(&fx), 0, "the default shot plays nothing");
    }

    #[test]
    fn other_items_drop_as_items() {
        let fx = drop_of("minecraft:stick");
        assert_eq!(spawned(&fx)[0].0, "minecraft:item");
        assert_eq!(sounds(&fx), 0);
    }

    #[test]
    fn what_comes_out_remembers_the_spawner() {
        for name in ["minecraft:stick", "minecraft:arrow"] {
            let born = drop_of(name).into_iter().find_map(|f| match f {
                Effect::Spawn(e) => Some(e.birth.reason),
                _ => None,
            });
            assert!(
                matches!(born, Some(SpawnReason::OminousItemSpawner)),
                "{name}"
            );
        }
    }
}
