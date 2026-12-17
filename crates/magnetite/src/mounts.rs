// Saddles and harnesses on mounts.

use crate::advancements::{Arg, EntF};
use crate::game::{Game, GameEntity, Shared};
use magnetite_entity::item_info;
use magnetite_entity::mob::equip::{BODY, SADDLE};
use magnetite_entity::mob::{MountUse, is_mount};
use magnetite_entity::{Effect, VehicleOp};
use magnetite_protocol::types::ItemStack;

pub(crate) fn in_entity_tag(kind: u32, tag: &str) -> bool {
    magnetite_data::network::tags()
        .get("minecraft:entity_type")
        .and_then(|t| t.get(tag))
        .is_some_and(|v| v.contains(&(kind as i32)))
}

// Saddle or body slot an item goes in on this mob.
fn interact_slot(item: &ItemStack, e: &GameEntity, on_interact: bool) -> Option<usize> {
    if on_interact && !item_info::equippable(item)?.equip_on_interact {
        return None;
    }
    let slot = match item_info::equip_slot(item)? {
        "saddle" => SADDLE,
        "body" => BODY,
        _ => return None,
    };
    item_info::may_wear(item, e.kind.id).then_some(slot)
}

// Slot rules of mounts.
fn can_use(e: &GameEntity, slot: usize) -> bool {
    let Some(m) = e.mob() else {
        return false;
    };
    let adult = m.x.age >= 0 && e.is_alive();
    match m.x.name {
        "horse" | "donkey" | "mule" if slot == SADDLE => adult && e.horse_tamed(),
        "camel" | "camel_husk" | "pig" | "strider" if slot == SADDLE => adult,
        "happy_ghast" if slot == BODY => adult,
        "skeleton_horse" | "zombie_horse" => true,
        "nautilus" | "zombie_nautilus" if slot == SADDLE || slot == BODY => {
            e.nautilus_can_use_slot()
        }
        _ => false,
    }
}

/// A right click on a mount a trader may lead. Some true means the held item was used up.
pub(crate) fn click(
    p: &GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    sneaking: bool,
    led: bool,
    fx: &mut Vec<Effect>,
) -> Option<bool> {
    let name = e.mob()?.x.name;
    if !is_mount(name) {
        return None;
    }
    let food = name != "skeleton_horse" && e.eats(held);
    if !held.is_empty()
        && !food
        && let Some(slot) = interact_slot(held, e, true)
        && can_use(e, slot)
        && e.equipment(slot).is_empty()
    {
        put_on(e, slot, held, fx);
        return Some(true);
    }
    // A tamed horse takes armor by hand.
    if magnetite_entity::mob::HORSES.contains(&name)
        && !held.is_empty()
        && !food
        && !sneaking
        && e.horse_tamed()
        && e.passengers.is_empty()
        && e.mob().is_some_and(|m| m.x.age >= 0)
        && interact_slot(held, e, false) == Some(BODY)
        && e.equipment(BODY).is_empty()
    {
        put_on(e, BODY, held, fx);
        return Some(true);
    }
    match e.mount_use(held, food, sneaking) {
        MountUse::Ride if led => Some(false),
        MountUse::Ride => {
            e.ready_for_rider();
            fx.push(Effect::Vehicle(VehicleOp::Mount {
                passenger: p.id,
                vehicle: e.id,
                force: false,
            }));
            Some(false)
        }
        MountUse::Mad => {
            e.make_horse_mad(fx);
            Some(false)
        }
        MountUse::Pass => None,
    }
}

/// True for a llama of a trader that lets nobody ride it.
pub(crate) fn led_by_trader(shared: &Shared<'_>, e: &GameEntity) -> bool {
    let trader = magnetite_data::entities::by_name("wandering_trader").map(|t| t.id);
    e.kind.name == "minecraft:trader_llama"
        && e.leash
            .and_then(|id| shared.entities.published(id))
            .is_some_and(|l| Some(l.read().kind) == trader)
}

// One of the item goes on the mob with its equip sound.
fn put_on(e: &mut GameEntity, slot: usize, held: &ItemStack, fx: &mut Vec<Effect>) {
    let mut one = held.clone();
    one.count = 1;
    e.set_equipment(slot, one);
    let seed = e.rng.next_long();
    fx.extend(e.equip_sound(slot, held, seed));
}

/// The sound of a chest on a mount.
pub(crate) fn chest_sound(name: &str) -> &'static str {
    match name {
        "mule" => "minecraft:entity.mule.chest",
        "llama" | "trader_llama" => "minecraft:entity.llama.chest",
        _ => "minecraft:entity.donkey.chest",
    }
}

/// The items a player holds in both hands.
pub(crate) fn held_items(p: &GameEntity) -> Vec<ItemStack> {
    p.player().map_or_else(Vec::new, |s| {
        vec![
            s.inventory.slots[s.inventory.selected].clone(),
            s.inventory.slots[40].clone(),
        ]
    })
}

impl Game {
    /// A rider tamed a horse.
    pub(crate) fn horse_tamed(&mut self, horse: i32, player: i32) {
        let Some(uuid) = self
            .entities
            .get(player)
            .filter(|p| p.is_player())
            .map(|p| p.uuid)
        else {
            return;
        };
        let mut fx = Vec::new();
        let Some(h) = self.entities.get_mut(horse) else {
            return;
        };
        if h.horse_tamed() {
            return;
        }
        h.tame_horse(uuid, &mut fx);
        let hf = EntF::of(h);
        if let Some(p) = self.entities.get_mut(player) {
            crate::advancements::fire(p, "minecraft:tame_animal", || {
                vec![("entity", Arg::Entity(hf))]
            });
        }
        self.apply_effects(fx);
    }
}
