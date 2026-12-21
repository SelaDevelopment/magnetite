// Curing zombie villagers.

use crate::advancements::{Arg, EntF};
use crate::game::Game;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::enchant_fx::has_component;
use magnetite_entity::mob::villager::GossipType;
use magnetite_entity::{Deed, entity_rng, new_item, spawned};
use magnetite_protocol::types::MetaValue;

// First inventory slot of a villager.
const INVENTORY: i32 = 300;
// Inventory places that take the bound gear of each equipment slot.
const STAYS: [i32; 8] = [0, 1, 0, 1, 2, 3, 0, 0];

impl Game {
    /// Two villagers met.
    pub(crate) fn villager_gossip(&mut self, villager: i32, target: i32) {
        if villager == target {
            return;
        }
        let now = self.world.game_time;
        // Safe because the commit phase runs alone and the two ids differ.
        let (Some(a), Some(b)) = (unsafe { self.entities.get_unchecked(villager) }, unsafe {
            self.entities.get_unchecked(target)
        }) else {
            return;
        };
        if a.is_alive() && b.is_alive() && a.gossip_with(b, now) {
            self.summon_golem(villager, 5);
        }
    }

    /// A villager remembers what somebody did.
    pub(crate) fn reputation(&mut self, villager: i32, by: i32, deed: Deed) {
        const ANGRY: i8 = 13;
        let Some((who, player)) = self
            .ent(by)
            .filter(|e| e.kind.is_living())
            .map(|e| (e.uuid, e.is_player()))
        else {
            return;
        };
        let (gossip, amount) = match deed {
            Deed::Trade => (GossipType::Trading, 2),
            Deed::Hurt => (GossipType::MinorNegative, 25),
            Deed::Kill => (GossipType::MajorNegative, 25),
        };
        let Some(v) = self.entities.get_mut(villager) else {
            return;
        };
        let alive = v.is_alive();
        if let Some(g) = v.villager_gossips() {
            g.add(who, gossip, amount);
        }
        if v.trading_player() == Some(by) {
            v.offers_changed();
        }
        if deed == Deed::Hurt && player && alive {
            self.entity_event(villager, ANGRY);
        }
    }

    /// Turns a zombie villager whose cure ended into a villager.
    pub(crate) fn cure_zombie_villager(&mut self, zombie: i32) {
        let Some(z) = self.entities.get_mut(zombie) else {
            return;
        };
        if z.removed || !z.is_alive() || !z.is_converting() {
            return;
        }
        let starter = z.cure_starter();
        let at = z.pos;
        let silent = matches!(z.meta.get(4), Some(MetaValue::Boolean(true)));
        // Items it picked up drop unless a curse binds them.
        let mut kept = Vec::new();
        let mut cursed = Vec::new();
        for (slot, place) in STAYS.into_iter().enumerate() {
            let item = z.equipment(slot);
            let picked = z.mob().is_some_and(|m| m.x.equip.drop[slot] > 1.0);
            if item.is_empty() {
                continue;
            }
            if has_component(&item, "prevent_armor_change") {
                cursed.push((place, item));
            } else if picked {
                kept.push(item);
            }
        }
        let zombie_f = EntF::of(z);
        let Some(villager) = z.cured_villager() else {
            return;
        };
        // Plugins may keep the zombie.
        let cured = magnetite_entity::life_events::reason::CURED;
        let Some(mut villager) = crate::conversions::transform(z, cured, villager) else {
            z.stop_curing();
            return;
        };
        villager.dim = z.dim;
        let player = starter.and_then(|u| {
            self.views
                .keys()
                .copied()
                .find(|id| self.entities.get(*id).is_some_and(|p| p.uuid == u))
        });
        if let Some(u) = starter.filter(|_| player.is_some())
            && let Some(g) = villager.villager_gossips()
        {
            // The cure reputation event.
            g.add(u, GossipType::MajorPositive, 20);
            g.add(u, GossipType::MinorPositive, 25);
        }
        for stack in kept {
            let item = new_item(0, at, stack, None, 10, entity_rng());
            self.add_entity(spawned(item));
        }
        for (place, item) in cursed {
            villager.set_slot_item(INVENTORY + place, item, &mut Vec::new());
        }
        let vid = self.finish_conversion(zombie, villager, SpawnReason::Cured);
        let villager_f = vid.and_then(|v| self.entities.get(v).map(EntF::of));
        if let (Some(pid), Some(vf)) = (player, villager_f)
            && let Some(p) = self.entities.get_mut(pid)
        {
            crate::advancements::fire(p, "minecraft:cured_zombie_villager", || {
                vec![
                    ("zombie", Arg::Entity(zombie_f)),
                    ("villager", Arg::Entity(vf)),
                ]
            });
        }
        if !silent {
            let b = [
                at.x.floor() as i32,
                at.y.floor() as i32,
                at.z.floor() as i32,
            ];
            self.entity_level_event(1027, b, 0);
        }
    }
}

// Villager type of a biome.
pub(crate) fn type_of_biome(biome: &str) -> &'static str {
    match biome.strip_prefix("minecraft:").unwrap_or(biome) {
        "badlands" | "desert" | "eroded_badlands" | "wooded_badlands" => "desert",
        "bamboo_jungle" | "jungle" | "sparse_jungle" => "jungle",
        "savanna_plateau" | "savanna" | "windswept_savanna" => "savanna",
        "deep_frozen_ocean" | "frozen_ocean" | "frozen_river" | "ice_spikes" | "snowy_beach"
        | "snowy_taiga" | "snowy_plains" | "grove" | "snowy_slopes" | "frozen_peaks"
        | "jagged_peaks" => "snow",
        "swamp" | "mangrove_swamp" => "swamp",
        "old_growth_spruce_taiga"
        | "old_growth_pine_taiga"
        | "windswept_gravelly_hills"
        | "windswept_hills"
        | "taiga"
        | "windswept_forest" => "taiga",
        _ => "plains",
    }
}

/// A new zombie villager takes the villager type of its biome.
pub(crate) fn finalize_type(game: &Game, e: &mut crate::game::GameEntity) {
    let villager = e.kind.name == "minecraft:villager";
    if e.kind.name != "minecraft:zombie_villager" && !villager {
        return;
    }
    let finalized = magnetite_data::entity_data::villager::DATA_VILLAGER_DATA_FINALIZED.index;
    if villager && matches!(e.meta.get(finalized), Some(MetaValue::Boolean(true))) {
        return;
    }
    let pos = [
        e.pos.x.floor() as i32,
        e.pos.y.floor() as i32,
        e.pos.z.floor() as i32,
    ];
    let biome = crate::world_tick::biome_at(&game.chunks, pos)
        .map_or("minecraft:plains", |b| b.name.as_str());
    if !villager {
        e.finalize_villager_type(type_of_biome(biome));
        return;
    }
    // A plain villager takes the type of its biome once.
    let index = magnetite_data::entity_data::villager::DATA_VILLAGER_DATA.index;
    if let Some(MetaValue::VillagerData(d)) = e.meta.get(index).cloned() {
        let kind = magnetite_data::registries::VILLAGER_TYPE
            .id(type_of_biome(biome))
            .map_or(d.kind, |i| i as i32);
        e.meta.set(
            index,
            MetaValue::VillagerData(magnetite_protocol::types::VillagerData { kind, ..d }),
        );
    }
    e.meta.set(finalized, MetaValue::Boolean(true));
}
