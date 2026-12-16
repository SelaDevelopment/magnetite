// Dispensers acting on entities.

use crate::game::{Game, GameEntity};
use magnetite_block::{EntityUse, Pos};
use magnetite_command::GameMode;
use magnetite_data::entity_data::{
    abstract_chested_horse, abstract_horse, armor_stand, bogged, snow_golem, sulfur_cube,
};
use magnetite_entity::Gone;
use magnetite_entity::entity_hooks;
use magnetite_entity::mob::equip;
use magnetite_entity::{
    Aabb, Effect, LootContext, Rng, Store, Vec3, entity_rng, item_info, new_item, roll_loot,
    sound_packet,
};
use magnetite_protocol::types::{ItemStack, MetaValue};
use serde_json::Value;

fn cell_box(cell: Pos) -> Aabb {
    let min = Vec3::new(cell[0] as f64, cell[1] as f64, cell[2] as f64);
    Aabb::new(min, min + Vec3::new(1.0, 1.0, 1.0))
}

fn spectator(e: &GameEntity) -> bool {
    e.player()
        .is_some_and(|p| matches!(p.game_mode, GameMode::Spectator))
}

fn meta_byte(e: &GameEntity, index: u8) -> Option<i8> {
    match e.meta.get(index) {
        Some(MetaValue::Byte(b)) => Some(*b),
        _ => None,
    }
}

fn meta_bool(e: &GameEntity, index: u8) -> bool {
    matches!(e.meta.get(index), Some(MetaValue::Boolean(true)))
}

fn mob_name(e: &GameEntity) -> &'static str {
    e.mob().map_or("", |m| m.x.name)
}

fn baby(e: &GameEntity) -> bool {
    e.mob().is_some_and(|m| m.x.age < 0)
}

// Tamed.
fn tamed(e: &GameEntity) -> bool {
    e.mob().is_some_and(|m| m.x.owner.is_some())
        || meta_byte(e, abstract_horse::DATA_ID_FLAGS.index).is_some_and(|f| f & 2 != 0)
}

fn in_entity_tag(kind: u32, tag: &str) -> bool {
    magnetite_data::network::tags()
        .get("minecraft:entity_type")
        .and_then(|t| t.get(tag))
        .is_some_and(|v| v.contains(&(kind as i32)))
}

// Equipment slot of an item numbered like the network.
fn slot_of(item: &ItemStack) -> Option<usize> {
    Some(match item_info::equip_slot(item)? {
        "head" => equip::HEAD,
        "chest" => equip::CHEST,
        "legs" => equip::LEGS,
        "feet" => equip::FEET,
        "body" => equip::BODY,
        "saddle" => equip::SADDLE,
        "offhand" => equip::OFFHAND,
        _ => return None,
    })
}

// True when the equippable component lets a dispenser put the item on the entity type.
fn allowed(item: &ItemStack, e: &GameEntity) -> bool {
    let Some(v) = item_info::default_component(item, "equippable") else {
        return false;
    };
    if v.get("dispensable").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    let name = e.kind.name;
    match v.get("allowed_entities") {
        Some(Value::String(s)) => match s.strip_prefix('#') {
            Some(tag) => in_entity_tag(e.kind.id, tag),
            None => s == name,
        },
        Some(Value::Array(list)) => list.iter().any(|x| x.as_str() == Some(name)),
        _ => true,
    }
}

const HORSES: &[&str] = &[
    "horse",
    "donkey",
    "mule",
    "skeleton_horse",
    "zombie_horse",
    "llama",
    "trader_llama",
    "camel",
    "camel_husk",
];

// Slot rules of a mob.
fn mob_takes(e: &GameEntity, slot: usize) -> bool {
    let Some(m) = e.mob() else {
        return false;
    };
    let name = m.x.name;
    let pickup = m.x.equip.pickup;
    let saddle = slot == equip::SADDLE;
    let body = slot == equip::BODY;
    let can_use = match name {
        "donkey" | "mule" | "camel" | "camel_husk" if saddle => tamed(e) && !baby(e),
        "pig" | "strider" if saddle => !baby(e),
        "happy_ghast" if body => !baby(e),
        "nautilus" | "zombie_nautilus" if saddle || body => e.nautilus_can_use_slot(),
        _ => true,
    };
    let can_dispense = match name {
        "allay" | "dolphin" | "fox" | "panda" => false,
        _ if HORSES.contains(&name) => (saddle || body) && tamed(e) || pickup,
        "pig" | "strider" => saddle || pickup,
        "happy_ghast" => body,
        "nautilus" | "zombie_nautilus" => saddle || body || pickup,
        _ => pickup,
    };
    can_use && can_dispense && e.equipment(slot).is_empty()
}

fn stand_disabled(e: &GameEntity, slot: usize) -> bool {
    const FILTER: [i32; 6] = [0, 5, 1, 2, 3, 4];
    let arms = meta_byte(e, armor_stand::DATA_CLIENT_FLAGS.index).is_some_and(|f| f & 4 != 0);
    e.stand_disabled() & (1 << FILTER[slot]) != 0 || (slot <= equip::OFFHAND && !arms)
}

fn player_slot(slot: usize) -> Option<usize> {
    match slot {
        equip::FEET => Some(36),
        equip::LEGS => Some(37),
        equip::CHEST => Some(38),
        equip::HEAD => Some(39),
        equip::OFFHAND => Some(40),
        _ => None,
    }
}

// Slot a dispenser puts the item into on an entity.
fn equip_slot(e: &GameEntity, item: &ItemStack) -> Option<usize> {
    if !e.is_alive() || spectator(e) || !allowed(item, e) {
        return None;
    }
    let slot = slot_of(item)?;
    if let Some(p) = e.player() {
        let inv = player_slot(slot)?;
        return p.inventory.slots[inv].is_empty().then_some(slot);
    }
    if e.kind.name == "minecraft:armor_stand" {
        let free = slot < 6
            && !stand_disabled(e, slot)
            && e.stand_slots(true)
                .iter()
                .any(|(i, s)| *i as usize == slot && s.is_empty());
        return free.then_some(slot);
    }
    mob_takes(e, slot).then_some(slot)
}

/// True when a shearable mob is ready.
pub(crate) fn ready_for_shearing(e: &GameEntity) -> bool {
    if !e.is_alive() {
        return false;
    }
    let Some(m) = e.mob() else {
        return false;
    };
    match m.x.name {
        "sheep" => !m.sheared && m.x.age >= 0,
        "mooshroom" => m.x.age >= 0,
        "snow_golem" => meta_byte(e, snow_golem::DATA_PUMPKIN_ID.index).is_none_or(|b| b & 16 != 0),
        "bogged" => !meta_bool(e, bogged::DATA_SHEARED.index),
        "copper_golem" => {
            let antenna = e.equipment(equip::SADDLE);
            !antenna.is_empty()
                && magnetite_block::items::stack::in_tag(
                    "minecraft:item",
                    "minecraft:shearable_from_copper_golem",
                    antenna.item,
                )
        }
        _ => false,
    }
}

// A sulfur cube that would swallow the item.
fn swallows(e: &GameEntity, item: &ItemStack) -> bool {
    let body = e.equipment(equip::BODY);
    mob_name(e) == "sulfur_cube"
        && e.is_alive()
        && !baby(e)
        && (body.is_empty() || body.item != item.item)
}

// A sulfur cube holding something explosive and not lit yet.
fn explosive(e: &GameEntity) -> bool {
    let body = e.equipment(equip::BODY);
    let lit = matches!(
        e.meta.get(sulfur_cube::MAX_FUSE.index),
        Some(MetaValue::Int(f)) if *f > 0
    );
    mob_name(e) == "sulfur_cube"
        && e.is_alive()
        && !lit
        && !body.is_empty()
        && magnetite_block::items::stack::in_tag(
            "minecraft:item",
            "minecraft:sulfur_cube_archetype/explosive",
            body.item,
        )
}

fn chest_ready(e: &GameEntity) -> bool {
    matches!(mob_name(e), "donkey" | "mule" | "llama" | "trader_llama")
        && e.is_alive()
        && tamed(e)
        && !meta_bool(e, abstract_chested_horse::DATA_ID_CHEST.index)
}

// True when the entity holds a lead or other entities are tied to it.
pub(crate) fn leash_links(store: &Store<GameEntity>, near: &[i32], e: &GameEntity) -> bool {
    e.leash.is_some()
        || near.iter().any(|&id| {
            // Safe because entities do not change while block code runs.
            unsafe { store.get_shared(id) }.is_some_and(|o| !o.removed && o.leash == Some(e.id))
        })
}

/// Something a dispenser does to an entity.
#[derive(Debug, Clone)]
pub struct EntityAct {
    pub id: i32,
    pub how: EntityUse,
    pub item: ItemStack,
    /// What shears take off a ready mob.
    pub drops: Vec<ItemStack>,
}

/// The first entity in a cell a dispenser use applies to.
pub(crate) fn pick(
    store: &Store<GameEntity>,
    ids: &[i32],
    near: &[i32],
    cell: Pos,
    item: &ItemStack,
    how: EntityUse,
    taken: &[i32],
) -> Option<i32> {
    let area = cell_box(cell);
    for &id in ids {
        if taken.contains(&id) {
            continue;
        }
        // Safe because entities do not change while block code runs.
        let Some(e) = (unsafe { store.get_shared(id) }) else {
            continue;
        };
        if e.removed || !e.bbox().intersects(&area) {
            continue;
        }
        let fits = match how {
            EntityUse::Shear => {
                !spectator(e) && (leash_links(store, near, e) || ready_for_shearing(e))
            }
            EntityUse::Equip => equip_slot(e, item).is_some(),
            EntityUse::Chest => chest_ready(e),
            EntityUse::Brush => {
                mob_name(e) == "armadillo" && !spectator(e) && e.is_alive() && !baby(e)
            }
            EntityUse::Swallow => swallows(e, item),
            EntityUse::Ignite => explosive(e),
        };
        if fits {
            return Some(id);
        }
    }
    None
}

fn sound(e: &mut GameEntity, name: &str, source: i32, fx: &mut Vec<Effect>) {
    let seed = e.rng.next_long();
    if let Some(packet) = sound_packet(name, source, e.pos, 1.0, 1.0, seed) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
}

// Rolls a shearing or interaction loot table of an entity.
pub(crate) fn loot(e: &GameEntity, table: &str, rng: &mut Rng) -> Vec<ItemStack> {
    let this = e.loot_entity();
    let ctx = LootContext {
        this: Some(&this),
        origin: Some(e.pos.to_array()),
        ..Default::default()
    };
    roll_loot(table, &ctx, rng)
}

// One particle at a point for the players around it.
pub(crate) fn particle(name: &str, at: Vec3, fx: &mut Vec<Effect>) {
    use magnetite_protocol::Packet;
    let kind = magnetite_data::registries::PARTICLE_TYPE
        .id(name)
        .unwrap_or(0) as i32;
    let packet = magnetite_protocol::packets::play::LevelParticles {
        particle: magnetite_protocol::types::Particle {
            kind,
            options: magnetite_protocol::types::ParticleOptions::None,
        },
        override_limiter: false,
        always_show: false,
        x: at.x,
        y: at.y,
        z: at.z,
        x_dist: 0.0,
        y_dist: 0.0,
        z_dist: 0.0,
        x_max_speed: 0.0,
        y_max_speed: 0.0,
        z_max_speed: 0.0,
        count: 1,
        randomization: 0,
    };
    fx.push(Effect::Sound {
        pos: at,
        packet: std::sync::Arc::new(packet.to_bytes()),
    });
}

pub(crate) fn drop_at(e: &mut GameEntity, stack: ItemStack, height: f64, fx: &mut Vec<Effect>) {
    let it = new_item(
        0,
        e.pos + Vec3::new(0.0, height, 0.0),
        stack,
        None,
        10,
        entity_rng(),
    );
    fx.push(Effect::Spawn(Box::new(it)));
}

const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// Rolls what shearing a ready mob gives.
pub(crate) fn shear_drops(e: &GameEntity, rng: &mut Rng) -> Vec<ItemStack> {
    match mob_name(e) {
        "sheep" => {
            let color = e.mob().map_or(0, |m| m.sheep_color) as usize & 15;
            loot(e, &format!("shearing/sheep/{}", DYES[color]), rng)
        }
        "snow_golem" => loot(e, "shearing/snow_golem", rng),
        "bogged" => loot(e, "shearing/bogged", rng),
        "mooshroom" => loot(e, crate::conversions::mooshroom_table(e), rng),
        "copper_golem" => vec![e.equipment(equip::SADDLE)],
        _ => Vec::new(),
    }
}

/// Shears a ready mob and drops the given stacks.
pub(crate) fn shear(e: &mut GameEntity, source: i32, drops: Vec<ItemStack>, fx: &mut Vec<Effect>) {
    match mob_name(e) {
        "sheep" => {
            sound(e, "minecraft:entity.sheep.shear", source, fx);
            let color = e.mob().map_or(0, |m| m.sheep_color) as usize & 15;
            for stack in drops {
                for _ in 0..stack.count {
                    let mut one = stack.clone();
                    one.count = 1;
                    let mut it = new_item(
                        0,
                        e.pos + Vec3::new(0.0, 1.0, 0.0),
                        one,
                        None,
                        10,
                        entity_rng(),
                    );
                    it.vel = it.vel
                        + Vec3::new(
                            (e.rng.next_float() - e.rng.next_float()) as f64 * 0.1,
                            e.rng.next_float() as f64 * 0.05,
                            (e.rng.next_float() - e.rng.next_float()) as f64 * 0.1,
                        );
                    fx.push(Effect::Spawn(Box::new(it)));
                }
            }
            if let Some(m) = e.mob_mut() {
                m.sheared = true;
            }
            e.meta.set(
                magnetite_data::entity_data::sheep::DATA_WOOL_ID.index,
                MetaValue::Byte(color as i8 | 0x10),
            );
        }
        "snow_golem" => {
            sound(e, "minecraft:entity.snow_golem.shear", source, fx);
            let cur = meta_byte(e, snow_golem::DATA_PUMPKIN_ID.index).unwrap_or(16);
            e.meta.set(
                snow_golem::DATA_PUMPKIN_ID.index,
                MetaValue::Byte(cur & !16),
            );
            let eye = e.eye_height();
            for stack in drops {
                drop_at(e, stack, eye, fx);
            }
        }
        "bogged" => {
            sound(e, "minecraft:entity.bogged.shear", source, fx);
            let h = f64::from(e.size().height);
            for stack in drops {
                drop_at(e, stack, h, fx);
            }
            e.meta
                .set(bogged::DATA_SHEARED.index, MetaValue::Boolean(true));
        }
        "copper_golem" => {
            sound(e, "minecraft:entity.copper_golem.shear", source, fx);
            e.set_equipment(equip::SADDLE, ItemStack::empty());
            for stack in drops {
                drop_at(e, stack, 1.5, fx);
            }
        }
        "mooshroom" => {
            sound(e, "minecraft:entity.mooshroom.shear", source, fx);
            if let Some(m) = e.mob_mut() {
                m.x.equip.shorn = Some(drops);
            }
            // The game turns it into a cow.
            fx.push(Effect::Game(magnetite_entity::GameOp::Convert {
                mob: e.id,
                how: magnetite_entity::mob::convert::Conversion::Sheared,
            }));
        }
        _ => {}
    }
}

/// Sound of a stack going into an equipment slot.
pub(crate) fn equip_sound(e: &GameEntity, slot: usize, item: &ItemStack) -> String {
    if slot == equip::SADDLE {
        match mob_name(e) {
            "pig" => return "minecraft:entity.pig.saddle".into(),
            "strider" => return "minecraft:entity.strider.saddle".into(),
            "camel" | "camel_husk" => return "minecraft:entity.camel.saddle".into(),
            "nautilus" | "zombie_nautilus" => return e.nautilus_saddle_sound().into(),
            n if HORSES.contains(&n) => return "minecraft:entity.horse.saddle".into(),
            _ => {}
        }
    }
    item_info::default_component(item, "equippable")
        .and_then(|v| v.get("equip_sound"))
        .and_then(Value::as_str)
        .unwrap_or("minecraft:item.armor.equip_generic")
        .to_owned()
}

impl Game {
    /// Carries out a dispenser use on an entity in the commit phase.
    pub(crate) fn dispense_on_entity(&mut self, act: &EntityAct) {
        let (id, how, item) = (act.id, act.how, &act.item);
        if how == EntityUse::Ignite {
            crate::sulfur::prime(self, id, false, false);
            return;
        }
        let mut fx = Vec::new();
        let mut tied = Vec::new();
        if how == EntityUse::Shear
            && let Some(e) = self.entities.get(id)
        {
            // Leads tied to the entity within sixteen blocks come off too.
            let b = e.bbox();
            let center = (b.min + b.max) * 0.5;
            let area = Aabb::new(center, center).inflate(16.0, 16.0, 16.0);
            tied = self.ids_in(&area);
            tied.retain(|o| {
                // Safe because entities do not tick during the commit phase.
                unsafe { self.entities.get_shared(*o) }.is_some_and(|x| x.leash == Some(id))
            });
        }
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        if e.removed {
            return;
        }
        match how {
            EntityUse::Shear => {
                if e.leash.is_some() || !tied.is_empty() {
                    if let Some(drop) = entity_hooks::unleash(e, "UNKNOWN", None, true) {
                        e.unleash(drop, &mut fx);
                    }
                    sound(e, "minecraft:item.shears.snip", 4, &mut fx);
                } else if ready_for_shearing(e) {
                    shear(e, 4, act.drops.clone(), &mut fx);
                }
            }
            EntityUse::Equip => {
                let Some(slot) = equip_slot(e, item) else {
                    return;
                };
                let mut one = item.clone();
                one.count = 1;
                let snd = equip_sound(e, slot, &one);
                let source = if e.is_player() { 7 } else { 6 };
                if e.is_player() {
                    if let Some(inv) = player_slot(slot) {
                        crate::mobs::set_slot(e, inv, one);
                    }
                } else if e.kind.name == "minecraft:armor_stand" {
                    e.stand_put(slot, one, &mut fx);
                } else {
                    e.set_equipment(slot, one);
                    if let Some(m) = e.mob_mut() {
                        if slot < 6 {
                            m.x.equip.drop[slot] = 2.0;
                        }
                        m.x.persistent = true;
                    }
                }
                sound(e, &snd, source, &mut fx);
            }
            EntityUse::Chest => {
                if chest_ready(e) {
                    e.meta.set(
                        abstract_chested_horse::DATA_ID_CHEST.index,
                        MetaValue::Boolean(true),
                    );
                    let name = mob_name(e);
                    let snd = if name.contains("llama") {
                        "minecraft:entity.llama.chest"
                    } else {
                        "minecraft:entity.donkey.chest"
                    };
                    // The dispenser plays it as a block sound with a random pitch.
                    let pitch = (e.rng.next_float() - e.rng.next_float()) * 0.2 + 1.0;
                    let seed = e.rng.next_long();
                    if let Some(packet) = sound_packet(snd, 4, e.pos, 1.0, pitch, seed) {
                        fx.push(Effect::Sound { pos: e.pos, packet });
                    }
                }
            }
            EntityUse::Swallow => {
                if swallows(e, item) {
                    e.sulfur_swallow(item, &mut fx);
                }
            }
            EntityUse::Ignite => {}
            EntityUse::Brush => {
                if mob_name(e) == "armadillo" {
                    e.brush_off_scute(&mut fx);
                }
            }
        }
        e.needs_sync = true;
        let state = e.pub_state();
        if let Some(p) = self.entities.published(id) {
            p.publish(&state);
        }
        for t in tied {
            if let Some(o) = self.entities.get_mut(t)
                && let Some(drop) = entity_hooks::unleash(o, "UNKNOWN", None, true)
            {
                o.unleash(drop, &mut fx);
            }
        }
        self.apply_effects(fx);
    }
}

/// Keeps the fuse in the saved data.
pub(crate) fn save_fuse(e: &mut GameEntity, left: i32) {
    e.nbt_rest
        .get_or_insert_with(Default::default)
        .insert("fuse".into(), magnetite_nbt::Tag::Int(left));
}

/// Lights the fuse again of a sulfur cube loaded with one.
pub(crate) fn resume_fuse(game: &mut Game, id: i32) {
    let Some(e) = game.entities.get(id) else {
        return;
    };
    if e.kind.name != "minecraft:sulfur_cube" {
        return;
    }
    let left = e
        .nbt_rest
        .as_ref()
        .and_then(|r| r.get("fuse"))
        .and_then(magnetite_nbt::Tag::as_i64)
        .unwrap_or(-1) as i32;
    if left >= 0 && !game.sulfur_fuses.iter().any(|f| f.0 == id) {
        game.sulfur_fuses.push((id, left.max(1)));
    }
}

/// Counts down lit sulfur cubes and blows them up.
pub(crate) fn tick_fuses(game: &mut Game) {
    if game.sulfur_fuses.is_empty() {
        return;
    }
    let fuses = std::mem::take(&mut game.sulfur_fuses);
    let mut keep = Vec::new();
    for (id, left) in fuses {
        let Some(e) = game.entities.get(id) else {
            continue;
        };
        if e.removed || !e.is_alive() {
            continue;
        }
        if left > 1 {
            keep.push((id, left - 1));
            if let Some(e) = game.entities.get_mut(id) {
                save_fuse(e, left - 1);
            }
            continue;
        }
        let (at, power, fire) = crate::sulfur::blast(e);
        let rules = &game.world.cmd.rules;
        let interaction = if rules.bool(magnetite_command::rules::id::MOB_GRIEFING) {
            magnetite_entity::ExplosionInteraction::Tnt
        } else {
            magnetite_entity::ExplosionInteraction::None
        };
        let allowed = rules.bool(magnetite_command::rules::id::TNT_EXPLODES);
        game.remove_entity(id, Gone::Explode);
        if allowed {
            game.explode(magnetite_entity::Explosion {
                pos: at,
                power,
                fire,
                breaks_blocks: true,
                source: Some(id),
                direct: None,
                by_player: false,
                damage_kind: magnetite_entity::DamageSource::kind_of("minecraft:explosion"),
                interaction,
                block: None,
            });
        }
    }
    keep.extend(std::mem::take(&mut game.sulfur_fuses));
    game.sulfur_fuses = keep;
}
