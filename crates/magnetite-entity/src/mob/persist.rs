// Saved fields of allays, villagers and zombie villagers beside the common mob data.

use super::villager::Gossips;
use crate::entity::Entity;
use crate::item_nbt::{uuid_from_tag, uuid_tag};
use magnetite_data::entity_data::zombie_villager;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{MerchantOffer, MetaValue};

// Saved form of the offers.
pub(super) fn offers_tag(offers: &[MerchantOffer]) -> Tag {
    let mut c = Compound::new();
    if !offers.is_empty() {
        let list = offers.iter().map(super::nbt::offer_tag).collect();
        c.insert("Recipes".into(), Tag::List(list));
    }
    Tag::Compound(c)
}

// Saved offers. None when they were never made.
pub(super) fn offers_of(tag: &Compound) -> Option<Vec<MerchantOffer>> {
    let c = tag.get("Offers").and_then(Tag::as_compound)?;
    Some(match c.get("Recipes") {
        Some(Tag::List(l)) => l.iter().filter_map(super::nbt::offer_of).collect(),
        _ => Vec::new(),
    })
}

impl<P> Entity<P> {
    /// Writes the fields only some species save.
    pub(crate) fn save_species_fields(&self, tag: &mut Compound) {
        let Some(m) = self.mob() else {
            return;
        };
        if let Some(t) = &m.x.trading
            && m.x.name == "villager"
        {
            tag.insert("Gossips".into(), t.gossips.to_nbt());
            tag.insert("LastGossipDecay".into(), Tag::Long(t.last_decay));
        }
        self.save_villager_brain(tag);
        if m.x.name == "mannequin" {
            self.save_mannequin(tag);
        }
        self.save_conversion(tag);
        self.save_grief(tag);
        self.save_anger(tag);
        if let Some(t) = &m.x.trading
            && m.x.name == "wandering_trader"
        {
            tag.insert("DespawnDelay".into(), Tag::Int(t.despawn_delay));
            if let Some(w) = t.wander_target {
                tag.insert("wander_target".into(), Tag::IntArray(w.to_vec()));
            }
            // The home restriction.
            if let Some((h, r)) = t.home {
                tag.insert("home_radius".into(), Tag::Int(r));
                tag.insert("home_pos".into(), Tag::IntArray(h.to_vec()));
            }
        }
        if let Some(z) = &m.x.zombie_villager {
            tag.insert("VillagerDataFinalized".into(), Tag::from(z.finalized));
            if let Some(o) = &z.offers {
                tag.insert("Offers".into(), offers_tag(o));
            }
            if !z.gossips.entries.is_empty() {
                tag.insert("Gossips".into(), z.gossips.to_nbt());
            }
            let time = if z.conversion >= 0 { z.conversion } else { -1 };
            tag.insert("ConversionTime".into(), Tag::Int(time));
            if let Some(u) = z.starter {
                tag.insert("ConversionPlayer".into(), uuid_tag(&u));
            }
            tag.insert("Xp".into(), Tag::Int(z.xp));
        }
        // The home of a nautilus.
        if let Some((h, r)) = self.nautilus_home() {
            tag.insert("home_radius".into(), Tag::Int(r));
            tag.insert("home_pos".into(), Tag::IntArray(h.to_vec()));
        }
        if m.x.name == "allay" {
            self.save_allay(tag);
        }
        if m.x.name == "frog" {
            self.save_frog(tag);
        }
        self.save_memories(super::memories::timers(m.x.name), tag);
        self.save_feud(tag);
        if m.x.name == "sulfur_cube" {
            self.save_sulfur(tag);
        }
        if super::mount::HORSES.contains(&m.x.name) {
            tag.insert("Temper".into(), Tag::Int(self.horse_temper()));
            if let Some(u) = self.horse_owner() {
                tag.insert("Owner".into(), uuid_tag(&u));
            }
        }
    }

    /// Reads the fields save_species_fields wrote and their synched data.
    pub(crate) fn load_species_fields(&mut self, tag: &Compound) {
        let name = match self.mob() {
            Some(m) => m.x.name,
            None => return,
        };
        self.load_conversion(tag);
        self.load_grief(tag);
        self.load_anger(tag);
        let gossips = tag.get("Gossips").map(Gossips::from_nbt);
        if name == "villager"
            && let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_mut())
        {
            if let Some(g) = gossips.clone() {
                t.gossips = g;
            }
            t.last_decay = tag
                .get("LastGossipDecay")
                .and_then(Tag::as_i64)
                .unwrap_or(0);
        }
        if name == "villager" {
            self.load_villager_brain(tag);
        }
        if name == "frog" {
            self.load_frog(tag);
        }
        self.load_memories(super::memories::timers(name), tag);
        self.load_feud(tag);
        if name == "wandering_trader" {
            let delay = tag.get("DespawnDelay").and_then(Tag::as_i64).unwrap_or(0) as i32;
            let target = match tag.get("wander_target") {
                Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
                _ => None,
            };
            self.set_trader_plan(delay, target);
            let radius = tag.get("home_radius").and_then(Tag::as_i64).unwrap_or(-1) as i32;
            let home = match tag.get("home_pos") {
                Some(Tag::IntArray(a)) if a.len() == 3 && radius >= 0 => Some([a[0], a[1], a[2]]),
                _ => None,
            };
            self.set_trader_home(home.map(|h| (h, radius)));
        }
        if matches!(name, "nautilus" | "zombie_nautilus") {
            let radius = tag.get("home_radius").and_then(Tag::as_i64).unwrap_or(-1) as i32;
            let home = match tag.get("home_pos") {
                Some(Tag::IntArray(a)) if a.len() == 3 && radius >= 0 => Some([a[0], a[1], a[2]]),
                _ => None,
            };
            self.set_nautilus_home(home.map(|h| (h, radius)));
        }
        if name == "allay" {
            self.load_allay(tag);
        }
        if name == "sulfur_cube" {
            self.load_sulfur(tag);
        }
        if name == "mannequin" {
            self.load_mannequin(tag);
        }
        if super::mount::HORSES.contains(&name) {
            let temper = tag.get("Temper").and_then(Tag::as_i64).unwrap_or(0) as i32;
            let owner = tag.get("Owner").and_then(uuid_from_tag);
            self.load_horse(temper, owner);
        }
        if name != "zombie_villager" {
            return;
        }
        let finalized = tag
            .get("VillagerDataFinalized")
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0)
            || tag.contains_key("VillagerData");
        let offers = offers_of(tag);
        let conversion = tag
            .get("ConversionTime")
            .and_then(Tag::as_i64)
            .unwrap_or(-1) as i32;
        let starter = tag.get("ConversionPlayer").and_then(uuid_from_tag);
        let xp = tag.get("Xp").and_then(Tag::as_i64).unwrap_or(0) as i32;
        let Some(z) = self.zv_mut() else {
            return;
        };
        z.finalized = finalized;
        z.offers = offers;
        z.gossips = gossips.unwrap_or_default();
        z.xp = xp;
        if finalized {
            self.meta.set(
                zombie_villager::DATA_VILLAGER_DATA_FINALIZED.index,
                MetaValue::Boolean(true),
            );
        }
        if conversion >= 0 {
            // A saved cure starts over from its saved time.
            self.start_converting(starter, conversion, &mut Vec::new());
        }
    }
}
