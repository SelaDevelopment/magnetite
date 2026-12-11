// Ominous item spawners that drop or shoot an item above a trial, like vanilla OminousItemSpawner.

use crate::entity::{Effect, Entity, GameOp, Level};
use crate::ext::{Ext, make};
use crate::math::{Rng, Vec3, mth};
use crate::sound::{NEUTRAL, sound_packet};
use magnetite_data::entity_data::ominous_item_spawner::DATA_ITEM;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::convert::Infallible;

/// Ticks before the about to spawn sound, counted back from the drop.
const ABOUT_TO_SPAWN: i64 = 36;

/// State of an item spawner.
#[derive(Debug, Clone)]
pub struct ItemSpawnerData {
    /// Item it drops, empty once dropped.
    pub item: ItemStack,
    /// Age at which the item comes out.
    pub after: i64,
}

/// An item spawner at a position, dropping its item after one to six seconds.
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

// Projectile entity, power and uncertainty of an item, like the vanilla dispense configs.
fn projectile_of(item: &ItemStack) -> Option<(&'static str, f64, f64, Option<i32>)> {
    let name = magnetite_data::registries::ITEM.name(item.item as u32)?;
    Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
        "arrow" | "tipped_arrow" => ("minecraft:arrow", 1.1, 6.0, None),
        "spectral_arrow" => ("minecraft:spectral_arrow", 1.1, 6.0, None),
        "snowball" => ("minecraft:snowball", 1.1, 6.0, None),
        "egg" | "blue_egg" | "brown_egg" => ("minecraft:egg", 1.1, 6.0, None),
        "experience_bottle" => ("minecraft:experience_bottle", 1.375, 3.0, None),
        "splash_potion" => ("minecraft:splash_potion", 1.375, 3.0, None),
        "lingering_potion" => ("minecraft:lingering_potion", 1.375, 3.0, None),
        "fire_charge" => ("minecraft:small_fireball", 1.0, 6.6666665, Some(1018)),
        "wind_charge" => ("minecraft:wind_charge", 1.0, 6.6666665, Some(1051)),
        _ => return None,
    })
}

fn triangle(rng: &mut Rng, center: f64, spread: f64) -> f64 {
    center + spread * (rng.next_double() - rng.next_double())
}

impl<P> Entity<P> {
    /// One tick of an item spawner, like vanilla tickServer.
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
        if age == d.after - ABOUT_TO_SPAWN {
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
            self.spawn_item_from_spawner(&d.item, block, fx);
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: 3021,
                pos: block,
                data: 1,
            }));
            d.item = ItemStack::empty();
        }
        self.remove(fx);
    }

    // Shoots a projectile item straight down or drops any other item.
    fn spawn_item_from_spawner(&mut self, item: &ItemStack, block: [i32; 3], fx: &mut Vec<Effect>) {
        let mut one = item.clone();
        one.count = 1;
        if let Some((kind, power, uncertainty, event)) = projectile_of(item) {
            let spread = 0.0172275 * uncertainty;
            let r = &mut self.rng;
            let v = Vec3::new(
                triangle(r, 0.0, spread),
                triangle(r, -1.0, spread),
                triangle(r, 0.0, spread),
            ) * power;
            let mut tag = Compound::new();
            tag.insert(
                "Motion".into(),
                Tag::List(vec![Tag::Double(v.x), Tag::Double(v.y), Tag::Double(v.z)]),
            );
            tag.insert(
                "Item".into(),
                Tag::Compound(crate::item_nbt::item_to_nbt(&one)),
            );
            if kind == "minecraft:wind_charge" {
                tag.insert("acceleration_power".into(), Tag::Double(0.0));
            }
            if let Some(mut p) = crate::nbt::entity_from_nbt(kind, self.pos, &tag, 0) {
                p.vel = v;
                p.sync_velocity = true;
                if let Some(t) = p.thing_mut() {
                    t.owner = Some(self.id);
                    t.owner_is_player = false;
                }
                if let Some(event) = event {
                    fx.push(Effect::Game(GameOp::LevelEvent {
                        event,
                        pos: block,
                        data: 0,
                    }));
                }
                fx.push(Effect::Spawn(Box::new(p)));
                return;
            }
        }
        let drop = crate::item::new_item(0, self.pos, one, None, 0, crate::entity::entity_rng());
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
    // A missing time means at once, like vanilla getLongOr.
    let after = tag
        .get("spawn_item_after_ticks")
        .and_then(Tag::as_i64)
        .unwrap_or(0);
    new_item_spawner(id, pos, item, Some(after), crate::entity::entity_rng())
}
