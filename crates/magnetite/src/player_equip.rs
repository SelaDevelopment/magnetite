// What other players see a player hold and wear, sent whenever one of those stacks changes.

use crate::game::{GameEntity, PlayerSim};
use magnetite_command::GameMode;
use magnetite_entity::{Effect, item_info, sound_packet};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::SetEquipment;
use magnetite_protocol::types::ItemStack;
use serde_json::Value;
use std::sync::Arc;

/// Inventory indexes of the off hand, feet, legs, chest and head, in protocol slot order.
pub(crate) const WORN: [usize; 5] = [40, 36, 37, 38, 39];

// Equippable slot names of the stacks at WORN.
const WORN_NAMES: [&str; 5] = ["offhand", "feet", "legs", "chest", "head"];

/// Equipment slots of a player by vanilla name, in protocol order.
pub(crate) const SLOTS: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

/// The stacks in every equipment slot of a player, in the order of SLOTS.
pub(crate) fn equipped(p: &PlayerSim) -> [&ItemStack; 8] {
    static EMPTY: std::sync::OnceLock<ItemStack> = std::sync::OnceLock::new();
    let empty = EMPTY.get_or_init(ItemStack::empty);
    let slot = |i: usize| p.inventory.slots.get(i).unwrap_or(empty);
    std::array::from_fn(|i| match i {
        0 => slot(p.inventory.selected.min(8)),
        6 | 7 => &p.menus.worn_extra[i - 6],
        _ => slot(WORN[i - 1]),
    })
}

/// The equipment of a player by slot name.
pub(crate) fn gear(p: &PlayerSim) -> Vec<(&'static str, ItemStack)> {
    SLOTS
        .into_iter()
        .zip(equipped(p).map(ItemStack::clone))
        .collect()
}

/// The stacks a player wears and holds in the off hand, in the order of WORN.
pub(crate) fn worn(e: &GameEntity) -> [ItemStack; 5] {
    let slots = e
        .player()
        .map(|p| p.inventory.slots.as_slice())
        .unwrap_or_default();
    std::array::from_fn(|i| slots.get(WORN[i]).cloned().unwrap_or_else(ItemStack::empty))
}

/// The equip sound vanilla ArmorSlot plays when a player puts a stack into a worn slot.
pub(crate) fn equip_sound(
    e: &GameEntity,
    slot: usize,
    old: &ItemStack,
    seed: i64,
) -> Option<Effect> {
    let p = e.player()?;
    let new = p.inventory.slots.get(slot)?;
    let name = WORN_NAMES[WORN.iter().position(|&i| i == slot)?];
    let same = old.item == new.item && old.components == new.components;
    if same || p.game_mode == GameMode::Spectator || e.is_silent() {
        return None;
    }
    if item_info::equip_slot(new)? != name {
        return None;
    }
    let sound = item_info::default_component(new, "equippable")
        .and_then(|v| v.get("equip_sound"))
        .and_then(Value::as_str)
        .unwrap_or("minecraft:item.armor.equip_generic");
    let packet = sound_packet(sound, 7, e.pos, 1.0, 1.0, seed)?;
    Some(Effect::Sound { pos: e.pos, packet })
}

/// The equipment of a player as its trackers last saw it.
#[derive(Default)]
pub(crate) struct PlayerEquip {
    seen: Option<[ItemStack; 8]>,
    /// What plugins last heard of, nothing worn before the first look.
    told: Option<Box<[ItemStack; 8]>>,
    packet: Option<Arc<Vec<u8>>>,
}

/// Tells plugins which equipment of a player changed since the last tick.
pub(crate) fn tell(e: &mut GameEntity) {
    let (id, name, pos) = (e.id, e.kind.name, e.pos.to_array());
    let Some(p) = e.player_mut() else {
        return;
    };
    let now = equipped(p);
    if let Some(told) = &p.equip.told
        && told.iter().zip(now).all(|(a, b)| a == b)
    {
        return;
    }
    let now = now.map(ItemStack::clone);
    let old = p.equip.told.replace(Box::new(now.clone()));
    let old = old.map_or_else(|| std::array::from_fn(|_| ItemStack::empty()), |o| *o);
    magnetite_entity::plugin_hooks::equipment_changed(id, name, pos, &old, &now);
}

/// The equipment packet of a player for new trackers and whether it changed since last time.
pub(crate) fn packet(e: &mut GameEntity) -> (Option<Arc<Vec<u8>>>, bool) {
    let id = e.id;
    let Some(p) = e.player_mut() else {
        return (None, false);
    };
    let now = equipped(p);
    if let Some(seen) = &p.equip.seen
        && seen.iter().zip(now).all(|(a, b)| a == b)
    {
        return (p.equip.packet.clone(), false);
    }
    let now = now.map(ItemStack::clone);
    let changed = p.equip.seen.is_some();
    // A player with nothing on needs no packet until that changes.
    p.equip.packet = (changed || now.iter().any(|s| !s.is_empty())).then(|| {
        let slots = now.iter().cloned().enumerate();
        Arc::new(
            SetEquipment {
                entity_id: id,
                slots: slots.map(|(i, s)| (i as u8, s)).collect(),
            }
            .to_bytes(),
        )
    });
    p.equip.seen = Some(now);
    (p.equip.packet.clone(), changed)
}

#[cfg(test)]
mod tests {
    use crate::game::test_server::TestServer;
    use magnetite_inventory::stack::item_id;
    use magnetite_protocol::packets::play::SetEquipment;
    use magnetite_protocol::types::ItemStack;
    use magnetite_protocol::{Decode, Packet};

    // The equipment packets about one entity among packets a player got.
    fn equipment(s: &mut TestServer, viewer: usize, of: i32) -> Vec<SetEquipment> {
        s.packets(viewer)
            .iter()
            .filter_map(|b| {
                let mut r = b.as_slice();
                let id = magnetite_protocol::read_varint(&mut r).ok()?;
                (id == SetEquipment::ID).then(|| SetEquipment::decode(&mut r).ok())?
            })
            .filter(|p| p.entity_id == of)
            .collect()
    }

    fn hold(s: &mut TestServer, id: i32, slot: usize, item: &str) {
        let e = s.game.entities.get_mut(id).unwrap();
        let p = e.player_mut().unwrap();
        p.inventory.slots[slot] = ItemStack::new(item_id(item), 1);
    }

    #[test]
    fn other_players_see_held_and_worn_items() {
        let mut s = TestServer::new("player-equip");
        s.join(0, 2, false);
        s.tick();
        let mut ids: Vec<i32> = s.game.views.keys().copied().collect();
        ids.sort_unstable();
        let (a, b) = (ids[0], ids[1]);
        for _ in 0..3 {
            s.tick();
        }
        s.drain();

        // Taking a spear in hand and a helmet on reaches the other player.
        hold(&mut s, a, 0, "minecraft:iron_spear");
        hold(&mut s, a, 39, "minecraft:diamond_helmet");
        s.tick();
        let seen = equipment(&mut s, 1, a);
        let last = seen
            .last()
            .expect("an equipment packet about the first player");
        let item = |slot: u8| {
            last.slots
                .iter()
                .find(|(s, _)| *s == slot)
                .map(|(_, i)| i.item)
        };
        assert_eq!(item(0), Some(item_id("minecraft:iron_spear")));
        assert_eq!(item(5), Some(item_id("minecraft:diamond_helmet")));
        assert!(
            equipment(&mut s, 0, a).is_empty(),
            "nobody is sent their own equipment"
        );

        // Nothing changed, nothing more is sent.
        s.tick();
        assert!(equipment(&mut s, 1, a).is_empty());

        // Switching the hotbar slot shows the stack there.
        s.game
            .entities
            .get_mut(a)
            .unwrap()
            .player_mut()
            .unwrap()
            .inventory
            .selected = 1;
        s.tick();
        let seen = equipment(&mut s, 1, a);
        let main = seen
            .last()
            .and_then(|p| p.slots.iter().find(|(s, _)| *s == 0).cloned());
        assert!(
            main.is_some_and(|(_, i)| i.is_empty()),
            "the empty slot shows an empty hand"
        );

        // Armor in the body slot and a saddle show as well.
        let e = s.game.entities.get_mut(a).unwrap();
        e.player_mut().unwrap().menus.worn_extra = [
            ItemStack::new(item_id("minecraft:wolf_armor"), 1),
            ItemStack::new(item_id("minecraft:saddle"), 1),
        ];
        s.tick();
        let seen = equipment(&mut s, 1, a);
        let slot = |n: u8| {
            let last = seen.last().expect("an equipment packet");
            last.slots
                .iter()
                .find(|(s, _)| *s == n)
                .map(|(_, i)| i.item)
        };
        assert_eq!(slot(6), Some(item_id("minecraft:wolf_armor")));
        assert_eq!(slot(7), Some(item_id("minecraft:saddle")));

        // Both ways round.
        hold(&mut s, b, 0, "minecraft:diamond_sword");
        s.tick();
        assert!(!equipment(&mut s, 0, b).is_empty());
    }

    #[test]
    fn a_dead_player_drops_its_body_armor_and_saddle() {
        let mut s = TestServer::new("player-equip-death");
        s.join(0, 1, false);
        s.tick();
        let id = *s.game.views.keys().next().expect("player");
        let worn = ["minecraft:wolf_armor", "minecraft:saddle"].map(item_id);
        let put_on = |s: &mut TestServer| {
            let p = s.game.entities.get_mut(id).unwrap().player_mut().unwrap();
            p.menus.worn_extra = worn.map(|i| ItemStack::new(i, 1));
        };
        let left = |s: &TestServer| {
            let p = s.game.ent(id).unwrap().player().unwrap();
            p.menus.worn_extra.iter().filter(|i| !i.is_empty()).count()
        };
        let lying = |s: &mut TestServer| {
            let ents = &mut s.game.entities;
            let mut out: Vec<i32> = ents
                .ids()
                .into_iter()
                .filter_map(|i| Some(ents.get(i)?.item()?.stack.item))
                .collect();
            out.sort_unstable();
            out
        };
        put_on(&mut s);
        s.game.run_console_capture("gamerule keep_inventory true");
        s.tick();
        s.game.run_console_capture("kill @a");
        s.tick();
        assert_eq!((left(&s), lying(&mut s).len()), (2, 0));
        s.game.run_console_capture("gamerule keep_inventory false");
        crate::survival::respawn_player(&mut s.game, id);
        s.tick();
        assert_eq!(left(&s), 2, "kept items come back");
        s.game.run_console_capture("kill @a");
        s.tick();
        let mut want = worn.to_vec();
        want.sort_unstable();
        assert_eq!((left(&s), lying(&mut s)), (0, want));
    }

    #[test]
    fn putting_armor_on_plays_its_equip_sound() {
        let mut s = TestServer::new("player-equip-sound");
        s.join(0, 1, false);
        s.tick();
        let id = *s.game.views.keys().next().expect("player");
        let none = ItemStack::empty();
        hold(&mut s, id, 39, "minecraft:diamond_helmet");
        hold(&mut s, id, 36, "minecraft:diamond_helmet");
        let e = s.game.entities.get(id).unwrap();
        let helmet = e.player().unwrap().inventory.slots[39].clone();
        assert!(
            super::equip_sound(e, 39, &none, 0).is_some(),
            "a helmet put on the head"
        );
        assert!(
            super::equip_sound(e, 39, &helmet, 0).is_none(),
            "the same helmet again"
        );
        assert!(
            super::equip_sound(e, 36, &none, 0).is_none(),
            "a helmet in the boots slot"
        );
        assert!(
            super::equip_sound(e, 0, &none, 0).is_none(),
            "a hotbar slot"
        );
    }
}
