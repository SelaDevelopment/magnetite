// Zombie villagers remember their villager life and are cured with a golden apple.

use super::villager::{Gossips, Trading, villager_meta};
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::potion::EffectSpec;
use magnetite_data::entity_data::{villager, zombie_villager};
use magnetite_data::registries::{MOB_EFFECT, VILLAGER_PROFESSION};
use magnetite_protocol::types::{ItemStack, MerchantOffer, MetaValue};
use std::convert::Infallible;
use uuid::Uuid;

/// Shortest cure time in ticks.
const CONVERSION_MIN: i32 = 3600;
/// Spread of the cure time in ticks.
const CONVERSION_SPREAD: i32 = 2401;
/// Most curing blocks that speed up one check.
const MAX_SPECIAL_BLOCKS: i32 = 14;
/// Reach of the curing block check.
const SPECIAL_BLOCK_RADIUS: i32 = 4;

/// What a zombie villager remembers and its cure.
#[derive(Debug, Clone)]
pub struct ZombieVillagerState {
    /// Experience from its villager life.
    pub xp: i32,
    /// Trade offers it kept, none when it never traded.
    pub offers: Option<Vec<MerchantOffer>>,
    /// What it heard about players.
    pub gossips: Gossips,
    /// The villager data was decided.
    pub finalized: bool,
    /// Ticks until the cure ends, minus one when it is not curing.
    pub conversion: i32,
    /// Player who fed the golden apple.
    pub starter: Option<Uuid>,
}

impl Default for ZombieVillagerState {
    fn default() -> Self {
        Self {
            xp: 0,
            offers: None,
            gossips: Gossips::default(),
            finalized: false,
            conversion: -1,
            starter: None,
        }
    }
}

fn effect(name: &str, amplifier: i32, duration: i32) -> Option<EffectSpec> {
    Some(EffectSpec {
        effect: MOB_EFFECT.id(name)? as i32,
        amplifier,
        duration,
        ambient: false,
        visible: true,
        icon: true,
    })
}

fn block_id(state: u32) -> i32 {
    magnetite_data::blocks::block_of_state(state)
        .and_then(|b| magnetite_data::registries::BLOCK.id(b.name))
        .map_or(-1, |id| id as i32)
}

impl<P> Entity<P> {
    /// Gives a new zombie villager a random profession, like vanilla initializeZombieVillagerData.
    pub(crate) fn init_zombie_villager(&mut self) {
        let count = VILLAGER_PROFESSION.len() as i32;
        let pick = if count > 0 {
            self.rng.next_int(count) as u32
        } else {
            0
        };
        let name = VILLAGER_PROFESSION.name(pick).unwrap_or("minecraft:none");
        let profession = name.strip_prefix("minecraft:").unwrap_or(name);
        self.meta.init(
            zombie_villager::DATA_VILLAGER_DATA.index,
            villager_meta(profession, 1),
        );
        self.m().x.zombie_villager = Some(Box::default());
    }

    pub(crate) fn zv(&self) -> Option<&ZombieVillagerState> {
        self.mob()?.x.zombie_villager.as_deref()
    }

    pub(crate) fn zv_mut(&mut self) -> Option<&mut ZombieVillagerState> {
        self.mob_mut()?.x.zombie_villager.as_deref_mut()
    }

    /// True while a zombie villager is being cured.
    pub fn is_converting(&self) -> bool {
        self.zv().is_some_and(|z| z.conversion >= 0)
    }

    /// Starts the cure, like vanilla startConverting.
    pub fn start_converting(&mut self, starter: Option<Uuid>, time: i32, fx: &mut Vec<Effect>) {
        if let Some(z) = self.zv_mut() {
            z.starter = starter;
            z.conversion = time;
        }
        self.meta.set(
            zombie_villager::DATA_CONVERTING_ID.index,
            MetaValue::Boolean(true),
        );
        let conversion =
            crate::entity_events::EffectCause::of(crate::entity_events::cause::CONVERSION);
        self.remove_mob_effect_by("minecraft:weakness", conversion);
        if let Some(s) = effect("minecraft:strength", 0, time) {
            self.add_mob_effect_by(s, conversion);
        }
        self.broadcast_event(16, fx);
    }

    /// A player uses a golden apple on a weakened zombie villager, true when the apple is used.
    pub fn feed_golden_apple(
        &mut self,
        player: Uuid,
        item: &ItemStack,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let apple = magnetite_data::registries::ITEM.name(item.item as u32)
            == Some("minecraft:golden_apple");
        if !apple || self.zv().is_none() || !self.has_mob_effect("minecraft:weakness") {
            return false;
        }
        let time = self.rng.next_int(CONVERSION_SPREAD) + CONVERSION_MIN;
        self.start_converting(Some(player), time, fx);
        true
    }

    // Iron bars and beds near the zombie speed the cure up, like vanilla getConversionProgress.
    fn conversion_progress(&mut self, level: &impl Level) -> i32 {
        let mut amount = 1;
        if self.rng.next_float() >= 0.01 {
            return amount;
        }
        let tag = magnetite_data::network::tags()
            .get("minecraft:block")
            .and_then(|t| t.get("minecraft:speeds_up_zombie_villager_curing"));
        let Some(tag) = tag else {
            return amount;
        };
        // Vanilla casts the position to whole numbers, which rounds toward zero.
        let (bx, by, bz) = (self.pos.x as i32, self.pos.y as i32, self.pos.z as i32);
        let r = SPECIAL_BLOCK_RADIUS;
        let mut found = 0;
        'scan: for x in bx - r..bx + r {
            for y in by - r..by + r {
                for z in bz - r..bz + r {
                    if found >= MAX_SPECIAL_BLOCKS {
                        break 'scan;
                    }
                    if tag.contains(&block_id(level.block(x, y, z))) {
                        if self.rng.next_float() < 0.3 {
                            amount += 1;
                        }
                        found += 1;
                    }
                }
            }
        }
        amount
    }

    /// Counts the cure down and asks the game to finish it, like vanilla ZombieVillager tick.
    pub(crate) fn tick_zombie_villager(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.is_converting() {
            return;
        }
        let amount = self.conversion_progress(level);
        let left = self.zv().map_or(0, |z| z.conversion) - amount;
        if let Some(z) = self.zv_mut() {
            z.conversion = left.max(0);
        }
        if left <= 0 {
            fx.push(Effect::Game(GameOp::CureZombieVillager { zombie: self.id }));
        }
    }

    /// Player who started the cure.
    pub fn cure_starter(&self) -> Option<Uuid> {
        self.zv()?.starter
    }

    // Profession and level of the synched villager data.
    fn zombie_profession(&self) -> (String, i32) {
        match self.meta.get(zombie_villager::DATA_VILLAGER_DATA.index) {
            Some(MetaValue::VillagerData(d)) => {
                let name = VILLAGER_PROFESSION
                    .name(d.profession as u32)
                    .unwrap_or("minecraft:none");
                (
                    name.strip_prefix("minecraft:").unwrap_or(name).to_owned(),
                    d.level.clamp(1, 5),
                )
            }
            _ => ("none".to_owned(), 1),
        }
    }

    /// The villager a finished cure turns the zombie into, like vanilla finishConversion.
    pub fn cured_villager(&mut self) -> Option<Entity<Infallible>> {
        let z = self.zv()?.clone();
        let (profession, level) = self.zombie_profession();
        let kind = magnetite_data::entities::by_name("minecraft:villager")?;
        let mut v = super::new_mob(0, kind, self.pos, crate::entity::entity_rng())?;
        v.yaw = self.yaw;
        v.pitch = self.pitch;
        v.head_yaw = self.head_yaw;
        v.body_yaw = self.body_yaw;
        v.vel = self.vel;
        v.on_ground = self.on_ground;
        v.fall_distance = self.fall_distance;
        // Custom name, its visibility and silence carry over.
        for idx in [2u8, 3, 4] {
            if let Some(m) = self.meta.get(idx).cloned() {
                v.meta.set(idx, m);
            }
        }
        let (persistent, no_ai, fire) = self.mob().map_or((false, false, 0), |m| {
            (m.x.persistent, m.x.no_ai, m.x.fire_ticks)
        });
        let effects = self.mob_effects.clone();
        if let Some(m) = v.mob_mut() {
            m.x.persistent = persistent;
            m.x.no_ai = no_ai;
            m.x.fire_ticks = fire;
            m.x.trading = Some(Box::new(Trading {
                profession: profession.clone(),
                level,
                xp: z.xp,
                offers: z.offers.unwrap_or_default(),
                gossips: z.gossips,
                ..Default::default()
            }));
        }
        // The villager keeps the type, profession and level, like vanilla setVillagerData.
        let data = self
            .meta
            .get(zombie_villager::DATA_VILLAGER_DATA.index)
            .cloned()
            .unwrap_or_else(|| villager_meta(&profession, level));
        v.meta.set(villager::DATA_VILLAGER_DATA.index, data);
        v.meta.set(
            villager::DATA_VILLAGER_DATA_FINALIZED.index,
            MetaValue::Boolean(z.finalized),
        );
        for e in effects {
            v.add_mob_effect(e);
        }
        if let Some(n) = effect("minecraft:nausea", 0, 200) {
            v.add_mob_effect(n);
        }
        if let Some(z) = self.zv_mut() {
            z.conversion = -1;
        }
        Some(v)
    }

    /// Sets the villager type from the biome once, like vanilla finalizeVillagerType.
    pub fn finalize_villager_type(&mut self, kind: &str) {
        if self.zv().is_none_or(|z| z.finalized) {
            return;
        }
        let index = zombie_villager::DATA_VILLAGER_DATA.index;
        if let Some(MetaValue::VillagerData(d)) = self.meta.get(index).cloned() {
            let id = magnetite_data::registries::VILLAGER_TYPE
                .id(kind)
                .map_or(d.kind, |i| i as i32);
            self.meta.set(
                index,
                MetaValue::VillagerData(magnetite_protocol::types::VillagerData { kind: id, ..d }),
            );
        }
        if let Some(z) = self.zv_mut() {
            z.finalized = true;
        }
        self.meta.set(
            zombie_villager::DATA_VILLAGER_DATA_FINALIZED.index,
            MetaValue::Boolean(true),
        );
    }

    /// Gossip of a villager, for the reputation events of the game.
    pub fn villager_gossips(&mut self) -> Option<&mut Gossips> {
        Some(&mut self.mob_mut()?.x.trading.as_mut()?.gossips)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::spawned;
    use crate::mob::villager::GossipType;

    #[test]
    fn cured_zombie_villager_keeps_its_life() {
        let kind = magnetite_data::entities::by_name("minecraft:zombie_villager").unwrap();
        let mut z: Entity<()> = spawned(
            super::super::new_mob(1, kind, crate::math::Vec3::ZERO, crate::math::Rng::new(5))
                .unwrap(),
        );
        assert!(z.zv().is_some());
        let mut fx = Vec::new();
        let apple = ItemStack::new(
            magnetite_data::registries::ITEM
                .id("minecraft:golden_apple")
                .unwrap() as i32,
            1,
        );
        let player = Uuid::from_u64_pair(1, 2);
        assert!(!z.feed_golden_apple(player, &apple, &mut fx));
        z.add_mob_effect(effect("minecraft:weakness", 0, 600).unwrap());
        assert!(z.feed_golden_apple(player, &apple, &mut fx));
        assert!(z.is_converting() && !z.has_mob_effect("minecraft:weakness"));
        let mut tag = magnetite_nbt::Compound::new();
        z.save_species_fields(&mut tag);
        let time = tag
            .get("ConversionTime")
            .and_then(magnetite_nbt::Tag::as_i64)
            .unwrap();
        assert!(time >= 3600, "{time}");
        z.meta.set(
            zombie_villager::DATA_VILLAGER_DATA.index,
            villager_meta("farmer", 3),
        );
        let mut v: Entity<()> = spawned(z.cured_villager().unwrap());
        let t = v.mob().unwrap().x.trading.as_ref().unwrap();
        assert_eq!((t.profession.as_str(), t.level), ("farmer", 3));
        assert!(v.has_mob_effect("minecraft:nausea") && v.has_mob_effect("minecraft:strength"));
        let g = v.villager_gossips().unwrap();
        g.add(player, GossipType::MajorPositive, 20);
        g.add(player, GossipType::MinorPositive, 25);
        assert_eq!(g.reputation(player), 125);
    }
}
