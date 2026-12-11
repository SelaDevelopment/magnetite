// The horse inventory of tamed mounts and chests on donkeys, mules and llamas.

use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_entity::mob::equip::{BODY, SADDLE};
use magnetite_entity::{Effect, NEUTRAL, sound_packet};
use magnetite_inventory::MountFacts;
use magnetite_protocol::read_varint;
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;
use magnetite_world::ChunkPos;
use serde_json::Value;

fn in_entity_tag(kind: u32, tag: &str) -> bool {
    magnetite_data::network::tags()
        .get("minecraft:entity_type")
        .and_then(|t| t.get(tag))
        .is_some_and(|v| v.contains(&(kind as i32)))
}

fn name_of(e: &GameEntity) -> &'static str {
    e.mob().map_or("", |m| m.x.name)
}

fn adult(e: &GameEntity) -> bool {
    e.mob().is_some_and(|m| m.x.age >= 0)
}

// Tamed by riding for horses and by food for nautiluses.
fn tamed(e: &GameEntity) -> bool {
    if e.is_nautilus() {
        e.nautilus_tame()
    } else {
        e.horse_tamed()
    }
}

// Which mount slots the menu shows, like the isActive checks of HorseInventoryMenu.
fn facts(e: &GameEntity) -> MountFacts {
    // Both slots of a nautilus follow canUseSlot, like NautilusInventoryMenu.
    if e.is_nautilus() {
        let usable = e.nautilus_can_use_slot();
        return MountFacts {
            kind: e.kind.id,
            saddle: usable,
            body: usable,
        };
    }
    let name = name_of(e);
    let llama = matches!(name, "llama" | "trader_llama");
    // Horses, llamas and the undead horses may always use the saddle slot, like canUseSlot.
    let use_saddle = match name {
        "horse" | "llama" | "trader_llama" | "skeleton_horse" | "zombie_horse" => true,
        _ => e.is_alive() && adult(e) && e.horse_tamed(),
    };
    MountFacts {
        kind: e.kind.id,
        saddle: use_saddle && in_entity_tag(e.kind.id, "minecraft:can_equip_saddle"),
        body: in_entity_tag(e.kind.id, "minecraft:can_wear_horse_armor") || llama,
    }
}

/// Saddle, body armor and chest items of a mount in menu order.
pub(crate) fn read(e: &GameEntity) -> Option<Vec<ItemStack>> {
    e.mount_columns()?;
    let mut out = vec![e.equipment(SADDLE), e.equipment(BODY)];
    out.extend(e.mount_items());
    Some(out)
}

/// Writes the menu items back to the mount, playing the equip sound of a new saddle or armor.
pub(crate) fn write(e: &mut GameEntity, items: &[ItemStack], fx: &mut Vec<Effect>) {
    if e.mount_columns().is_none() || items.len() < 2 {
        return;
    }
    for (slot, new) in [(SADDLE, &items[0]), (BODY, &items[1])] {
        let old = e.equipment(slot);
        if old == *new {
            continue;
        }
        e.set_equipment(slot, new.clone());
        let mut sound = magnetite_entity::item_info::default_component(new, "equippable")
            .and_then(|v| v.get("equip_sound"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        // A nautilus has its own saddle sounds, like AbstractNautilus getEquipSound.
        if slot == SADDLE && sound.is_some() && e.is_nautilus() {
            sound = Some(e.nautilus_saddle_sound().to_owned());
        }
        if let Some(sound) = sound
            && let Some(packet) = sound_packet(&sound, NEUTRAL, e.pos, 1.0, 1.0, e.id as i64)
        {
            fx.push(Effect::Sound { pos: e.pos, packet });
        }
    }
    e.set_mount_items(items[2..].to_vec());
}

/// Opens the horse inventory of a tamed mount, like openCustomInventoryScreen.
pub(crate) fn open(ctx: &mut PlayerCtx<'_, '_, '_>, mount: &GameEntity) -> bool {
    let Some(cols) = mount.mount_columns() else {
        return false;
    };
    let ridden_by_other = !mount.passengers.is_empty() && !mount.passengers.contains(&ctx.id);
    if ridden_by_other || !tamed(mount) {
        return false;
    }
    let Some(items) = read(mount) else {
        return false;
    };
    let title = Component::translate(format!("entity.minecraft.{}", name_of(mount)), vec![]);
    crate::containers::open_mount(ctx, mount.id, cols, facts(mount), title, items);
    true
}

/// A right click on a mount, opening its inventory or putting on a chest, like mobInteract.
pub(crate) fn interact(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    mount: &mut GameEntity,
    sneaking: bool,
) -> bool {
    if mount.mount_columns().is_none() || !mount.passengers.is_empty() || !adult(mount) {
        return false;
    }
    if tamed(mount) && sneaking {
        return open(ctx, mount);
    }
    let chested = matches!(name_of(mount), "donkey" | "mule" | "llama" | "trader_llama");
    let Some(p) = ctx.player.player() else {
        return false;
    };
    let slot = p.inventory.selected;
    let held = p.inventory.slots[slot].clone();
    let creative = p.creative;
    let is_chest =
        magnetite_data::registries::ITEM.name(held.item as u32) == Some("minecraft:chest");
    if !chested || !is_chest || held.is_empty() || !mount.horse_tamed() || mount.has_chest() {
        return false;
    }
    mount.meta.set(
        magnetite_data::entity_data::abstract_chested_horse::DATA_ID_CHEST.index,
        magnetite_protocol::types::MetaValue::Boolean(true),
    );
    let pitch = (mount.rng.next_float() - mount.rng.next_float()) * 0.2 + 1.0;
    if let Some(packet) = sound_packet(
        "minecraft:entity.donkey.chest",
        NEUTRAL,
        mount.pos,
        1.0,
        pitch,
        mount.id as i64,
    ) {
        ctx.out.effects.push(Effect::Sound {
            pos: mount.pos,
            packet,
        });
    }
    if !creative {
        let mut left = held;
        left.count -= 1;
        crate::mobs::set_slot(ctx.player, slot, left);
    }
    true
}

/// True while a mount menu may stay open, like AbstractMountInventoryMenu.stillValid.
pub(crate) fn still_valid(ctx: &mut PlayerCtx<'_, '_, '_>, mount: i32, cols: usize) -> bool {
    let Some(s) = ctx.shared.entities.published(mount).map(|p| p.read()) else {
        return false;
    };
    if !s.alive || !ctx.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
        return false;
    }
    // Safe because the mount sits in a chunk of this lease and is not the player.
    let Some(e) = (unsafe { ctx.shared.entities.get_unchecked(mount) }) else {
        return false;
    };
    if e.removed || !e.is_alive() || e.mount_columns() != Some(cols) {
        return false;
    }
    // The entity interaction range plus four, like isWithinEntityInteractionRange.
    let range = crate::survival::state(ctx.player)
        .map_or(3.0, |st| st.attrs.value("entity_interaction_range"))
        + 4.0;
    let eye = ctx.player.pos + magnetite_entity::Vec3::new(0.0, ctx.player.eye_height(), 0.0);
    e.bbox().distance_sqr(eye) < range * range
}

/// The open inventory key while riding a mount, like the OPEN_INVENTORY player command.
pub(crate) fn command(ctx: &mut PlayerCtx<'_, '_, '_>, body: &[u8]) {
    let r = &mut &body[..];
    if read_varint(r).ok() != Some(5) {
        return;
    }
    let Some(vid) = ctx.player.vehicle else {
        return;
    };
    let Some(s) = ctx.shared.entities.published(vid).map(|p| p.read()) else {
        return;
    };
    if !ctx.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
        return;
    }
    // Safe because the mount sits in a chunk of this lease and is not the player.
    if let Some(v) = unsafe { ctx.shared.entities.get_unchecked(vid) } {
        open(ctx, v);
    }
}
