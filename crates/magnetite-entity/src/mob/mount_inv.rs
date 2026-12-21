// Chest inventories of donkeys, mules and llamas.

use crate::enchant_fx::has_component;
use crate::entity::Entity;
use crate::item_nbt::{item_from_nbt, item_to_nbt};
use magnetite_data::entity_data::{abstract_chested_horse, llama};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Mobs with a mount inventory menu.
pub const MOUNTS: [&str; 11] = [
    "horse",
    "donkey",
    "mule",
    "skeleton_horse",
    "zombie_horse",
    "llama",
    "trader_llama",
    "camel",
    "camel_husk",
    "nautilus",
    "zombie_nautilus",
];

impl<P> Entity<P> {
    /// True when a chested mount carries a chest.
    pub fn has_chest(&self) -> bool {
        const CHESTED: [&str; 4] = ["donkey", "mule", "llama", "trader_llama"];
        self.mob().is_some_and(|m| CHESTED.contains(&m.x.name))
            && matches!(
                self.meta.get(abstract_chested_horse::DATA_ID_CHEST.index),
                Some(MetaValue::Boolean(true))
            )
    }

    /// Chest columns of a mount.
    pub fn mount_columns(&self) -> Option<usize> {
        let name = self.mob()?.x.name;
        if !MOUNTS.contains(&name) {
            return None;
        }
        if !self.has_chest() {
            return Some(0);
        }
        Some(match name {
            "donkey" | "mule" => 5,
            "llama" | "trader_llama" => match self.meta.get(llama::DATA_STRENGTH_ID.index) {
                Some(MetaValue::Int(s)) => (*s).clamp(1, 5) as usize,
                _ => 3,
            },
            _ => 0,
        })
    }

    /// Items of the mount chest sized to its columns.
    pub fn mount_items(&self) -> Vec<ItemStack> {
        let size = self.mount_columns().unwrap_or(0) * 3;
        let mut items = self
            .mob()
            .map_or_else(Vec::new, |m| m.x.mount_items.clone());
        items.resize(size, ItemStack::empty());
        items
    }

    /// Replaces the items of the mount chest.
    pub fn set_mount_items(&mut self, items: Vec<ItemStack>) {
        if let Some(m) = self.mob_mut() {
            m.x.mount_items = items;
        }
    }

    /// Writes the chest items when a chest is carried.
    pub(crate) fn save_mount_items(&self, tag: &mut Compound) {
        if !self.has_chest() {
            return;
        }
        let list: Vec<Tag> = self
            .mount_items()
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_empty())
            .map(|(i, s)| {
                let mut c = item_to_nbt(s);
                c.insert("Slot".into(), Tag::Byte(i as i8));
                Tag::Compound(c)
            })
            .collect();
        tag.insert("Items".into(), Tag::List(list));
    }

    /// Reads the chest items.
    pub(crate) fn load_mount_items(&mut self, tag: &Compound) {
        if !self.has_chest() {
            return;
        }
        let size = self.mount_columns().unwrap_or(0) * 3;
        let mut items = vec![ItemStack::empty(); size];
        if let Some(Tag::List(list)) = tag.get("Items") {
            for c in list.iter().filter_map(Tag::as_compound) {
                let slot = c.get("Slot").and_then(Tag::as_i64).unwrap_or(-1);
                if (0..size as i64).contains(&slot)
                    && let Some(s) = item_from_nbt(c)
                {
                    items[slot as usize] = s;
                }
            }
        }
        self.set_mount_items(items);
    }

    /// The chest of a mount and what is inside.
    pub(crate) fn mount_loot(&self, out: &mut Vec<ItemStack>) {
        if !self.has_chest() {
            return;
        }
        let stays = |s: &ItemStack| s.is_empty() || has_component(s, "prevent_equipment_drop");
        out.extend(self.mount_items().into_iter().filter(|s| !stays(s)));
        if let Some(id) = magnetite_data::registries::ITEM.id("chest") {
            out.push(ItemStack::new(id as i32, 1));
        }
    }

    /// Takes the chest off a mount.
    pub(crate) fn lose_mount_items(&mut self) {
        if !self.has_chest() {
            return;
        }
        self.meta.set(
            abstract_chested_horse::DATA_ID_CHEST.index,
            MetaValue::Boolean(false),
        );
        self.set_mount_items(Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::spawned;
    use crate::math::{Rng, Vec3};
    use magnetite_nbt::{Compound, Tag};
    use magnetite_protocol::types::{ItemStack, MetaValue};

    fn donkey() -> crate::Entity<()> {
        let kind = magnetite_data::entities::by_name("donkey").unwrap();
        spawned(super::super::new_mob(1, kind, Vec3::ZERO, Rng::new(3)).unwrap())
    }

    #[test]
    fn a_chested_donkey_keeps_fifteen_slots_through_nbt() {
        let mut d = donkey();
        assert_eq!(d.mount_columns(), Some(0));
        d.meta.set(
            magnetite_data::entity_data::abstract_chested_horse::DATA_ID_CHEST.index,
            MetaValue::Boolean(true),
        );
        assert_eq!(d.mount_columns(), Some(5));
        let apple = magnetite_data::registries::ITEM.id("apple").unwrap() as i32;
        let mut items = d.mount_items();
        assert_eq!(items.len(), 15);
        items[7] = ItemStack::new(apple, 4);
        items[8] = crate::enchant_fx::enchanted_stack("iron_boots", &[("vanishing_curse", 1)]);
        d.set_mount_items(items);
        let mut tag = Compound::new();
        d.save_mount_items(&mut tag);
        let mut back = donkey();
        back.meta.set(
            magnetite_data::entity_data::abstract_chested_horse::DATA_ID_CHEST.index,
            MetaValue::Boolean(true),
        );
        back.load_mount_items(&tag);
        assert_eq!(back.mount_items()[7].count, 4);
        let mut out = Vec::new();
        back.mount_loot(&mut out);
        back.lose_mount_items();
        assert_eq!(
            out.len(),
            2,
            "the apples and the chest drop and the curse stays"
        );
        assert!(!back.has_chest());
        assert!(matches!(tag.get("Items"), Some(Tag::List(l)) if l.len() == 2));
    }
}
