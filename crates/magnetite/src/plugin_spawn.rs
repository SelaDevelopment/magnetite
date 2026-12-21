// Entities that plugins spawn with the defaults or the rolls of vanilla.

use crate::host::GameHost;
use crate::host_mobs::MobRec;
use crate::host_ops::Pending;
use crate::mob_world::finalize_mob;
use crate::plugin_hanging::hang;
use crate::spawning::groups::NewMob;
use crate::spawning::rules::Reason;
use crate::world_access::game_mut;
use magnetite_entity::birth::{Birth, SpawnReason};
use magnetite_entity::falling_state_tag;
use magnetite_entity::{Effect, OrbOrigin, OrbReason, Rng, Vec3};
use magnetite_jvm::Host;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use std::sync::OnceLock;

// Ticks before a spawned item can be picked up.
const PICKUP_DELAY: i16 = 10;

/// Bits of a spawn request.
pub(crate) mod flag {
    /// Its looks and gear are rolled.
    pub const RANDOM: i32 = 1;
    /// It waits until the plugin adds it to a world.
    pub const KEPT: i32 = 2;
    /// Its data remembers how it first spawned.
    pub const SAVED: i32 = 4;
}

/// The data a new entity of a type saves.
pub(crate) fn defaults(kind: u32) -> &'static Compound {
    static ALL: OnceLock<Vec<OnceLock<Compound>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let count = magnetite_data::registries::ENTITY_TYPE.len();
        (0..count).map(|_| OnceLock::new()).collect()
    });
    all[kind as usize].get_or_init(|| {
        let saved = magnetite_data::entity_facts::of(kind).saved;
        let mut tag = magnetite_command::snbt::parse_compound(saved).unwrap_or_default();
        // Hanging entities take the block they spawn at.
        tag.shift_remove("block_pos");
        match magnetite_data::registries::ENTITY_TYPE.name(kind) {
            Some("minecraft:item") => {
                let mut stone = Compound::new();
                stone.insert("id".into(), Tag::from("minecraft:stone"));
                stone.insert("count".into(), Tag::Int(1));
                tag.insert("Item".into(), Tag::Compound(stone));
                tag.insert("PickupDelay".into(), Tag::Short(PICKUP_DELAY));
            }
            // Tridents hit harder than the arrows they are saved like.
            Some("minecraft:trident") => {
                tag.shift_remove("damage");
            }
            // Every zombie villager rolls its own profession.
            Some("minecraft:zombie_villager") => {
                tag.shift_remove("VillagerData");
            }
            // Every rocket rolls its own flight time.
            Some("minecraft:firework_rocket") => {
                tag.shift_remove("LifeTime");
            }
            _ => {}
        }
        tag
    })
}

// The way something faces that a plugin spawns at a place with a direction.
fn first_turn(kind: &str, turn: [f32; 2], rng: &mut Rng) -> [f32; 2] {
    let name = kind.strip_prefix("minecraft:").unwrap_or(kind);
    match name {
        "item" | "experience_orb" => [rng.next_float() * 360.0, 0.0],
        "evoker_fangs" => [turn[0], 0.0],
        "arrow" | "spectral_arrow" | "trident" | "ender_pearl" | "experience_bottle" | "egg"
        | "snowball" | "ice_ball" | "eye_of_ender" | "splash_potion" | "lingering_potion"
        | "end_crystal" | "lightning_bolt" | "cushion" | "marker" | "interaction" | "tnt"
        | "falling_block" | "firework_rocket" | "leash_knot" => [0.0; 2],
        _ if name.ends_with("minecart") => [0.0; 2],
        _ => turn,
    }
}

// The exact direction a place faces.
fn direction(yaw: f32, pitch: f32) -> Vec3 {
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    let flat = pitch.cos();
    Vec3::new(-flat * yaw.sin(), -pitch.sin(), flat * yaw.cos())
}

// The motion something starts with that faces a direction.
fn start_motion(kind: &str, yaw: f32, pitch: f32, random: bool, rng: &mut Rng) -> Option<Vec3> {
    let mut side = |size: f64| rng.next_double() * size * 2.0 - size;
    Some(match kind {
        "minecraft:fireball"
        | "minecraft:small_fireball"
        | "minecraft:dragon_fireball"
        | "minecraft:wither_skull"
        | "minecraft:wind_charge"
        | "minecraft:breeze_wind_charge" => direction(yaw, pitch),
        "minecraft:firework_rocket" if !random => Vec3::new(0.0, 0.05, 0.0),
        "minecraft:firework_rocket" => {
            let mut drift = || rng.triangle(0.0, 0.002297);
            Vec3::new(drift(), 0.05, drift())
        }
        _ if !random => return None,
        "minecraft:item" => Vec3::new(side(0.1), 0.2, side(0.1)),
        "minecraft:experience_orb" => Vec3::new(side(0.2), side(0.2).abs() * 2.0, side(0.2)),
        "minecraft:tnt" => {
            let turn = rng.next_double() * std::f64::consts::TAU;
            Vec3::new(-turn.sin() * 0.02, f64::from(0.2f32), -turn.cos() * 0.02)
        }
        _ => return None,
    })
}

// Rolls the looks and the gear of a mob in its world.
fn roll(dim: u8, e: &mut NewMob) -> Vec<Effect> {
    if e.mob().is_none() {
        return Vec::new();
    }
    let fx = game_mut(|g| g.with_dim(dim, |g| finalize_mob(g, e, Reason::Command))).flatten();
    let special = crate::loot_world::special_at(dim, e.pos);
    e.finalize_equipment(crate::survival::rules::difficulty(), special);
    fx.unwrap_or_default()
}

impl GameHost {
    /// Spawns an entity of a type from optional saved data and returns its record at once.
    pub(crate) fn mob_spawn(
        &self,
        dim: u8,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let kind = r.str().ok_or(-1)?.to_owned();
        let info = magnetite_data::entities::by_name(&kind).ok_or(-1)?;
        let pos = [
            r.double().ok_or(-1)?,
            r.double().ok_or(-1)?,
            r.double().ok_or(-1)?,
        ];
        let mut tag = defaults(info.id).clone();
        // Saved data may follow.
        let given = match r.bytes() {
            None | Some([]) => Compound::default(),
            Some(mut b) => match magnetite_nbt::read_network(&mut b) {
                Ok(Some(Tag::Compound(c))) => c,
                _ => return Err(-1),
            },
        };
        let falls = given.contains_key("BlockState");
        let hangs = given.contains_key("Facing") || given.contains_key("facing");
        tag.extend(given);
        let reason = match r.str() {
            Some(name) => SpawnReason::by_name(name).unwrap_or_default(),
            None => SpawnReason::Custom,
        };
        let flags = r.int().unwrap_or(0);
        let (random, kept) = (flags & flag::RANDOM != 0, flags & flag::KEPT != 0);
        let painting = kind == "minecraft:painting";
        // A hanging entity turns with its wall.
        let hanging = painting || kind.ends_with("item_frame");
        if let (Some(yaw), Some(pitch), false) = (
            r.double(),
            r.double(),
            hanging || tag.contains_key("Rotation"),
        ) {
            let mut rng = magnetite_entity::entity_rng();
            let turn = [yaw as f32, pitch as f32];
            let turn = if tag.contains_key("Motion") {
                turn
            } else {
                first_turn(&kind, turn, &mut rng)
            };
            if !tag.contains_key("Motion")
                && let Some(v) = start_motion(&kind, turn[0], turn[1], random, &mut rng)
            {
                tag.insert(
                    "Motion".into(),
                    Tag::List(v.to_array().map(Tag::Double).into()),
                );
            }
            tag.insert("Rotation".into(), Tag::List(turn.map(Tag::Float).into()));
        }
        let at = Vec3::from_array(pos);
        if kind == "minecraft:firework_rocket" && !tag.contains_key("LifeTime") {
            let item = tag.get("FireworksItem").and_then(Tag::as_compound);
            let item = item.and_then(magnetite_entity::item_from_nbt);
            let mut rng = magnetite_entity::entity_rng();
            let time = magnetite_entity::flight_time(&item.unwrap_or_default(), &mut rng);
            tag.insert("LifeTime".into(), Tag::Int(time));
        }
        if kind == "minecraft:falling_block" && !falls {
            // It takes the looks of the block at its place.
            let block = pos.map(|c| c.floor() as i32);
            let mut state = [0];
            if self.block_states(i32::from(dim), &block, &mut state) == 0 && state[0] >= 0 {
                tag.insert("BlockState".into(), falling_state_tag(state[0] as u32));
            }
        }
        if !hangs && hanging {
            let block = pos.map(|c| c.floor() as i32);
            let mut rng = magnetite_entity::entity_rng();
            tag.extend(hang(self, dim, block, painting, random, &mut rng));
        }
        let id = magnetite_entity::take_id(&self.entity_ids, &kind);
        let mut e = magnetite_entity::nbt::entity_from_nbt(&kind, at, &tag, id).ok_or(-1)?;
        crate::storage::resolve_cloud(&mut e, &tag);
        if let Some(o) = e.orb_mut().filter(|o| o.origin == OrbOrigin::default()) {
            o.origin.reason = OrbReason::Custom;
        }
        if let Some(m) = e.mob_mut() {
            m.x.equip.done = !random || kept;
            m.x.equip.pickup = matches!(tag.get("CanPickUpLoot"), Some(Tag::Byte(1)));
        }
        let company = if random && !kept {
            roll(dim, &mut e)
        } else {
            Vec::new()
        };
        let mut e = magnetite_entity::spawned(e);
        e.dim = dim;
        if flags & flag::SAVED != 0 {
            e.guess_spawn_reason();
            e.birth.told = Some(reason);
        } else {
            // One that waits gets its reason when it joins.
            let reason = if kept { SpawnReason::Default } else { reason };
            e.birth = Birth {
                reason,
                ..Birth::default()
            };
        }
        let rec = MobRec {
            joining: kept,
            ..MobRec::of(&e)
        };
        self.show_record(&rec, w);
        // Passengers load after their vehicle and ride it at once.
        let tags: Vec<Compound> = match tag.get("Passengers") {
            Some(Tag::List(l)) => l.iter().filter_map(|t| t.as_compound().cloned()).collect(),
            _ => Vec::new(),
        };
        let names = crate::storage::read_tags(&tag);
        if !names.is_empty() {
            self.entity_ops.lock().add_tags(id, names);
        }
        if tag.contains_key("locator_bar_icon") {
            let icon = crate::storage::read_icon(&tag);
            crate::world_access::game_mut(|g| g.world.cmd.set_icon(e.uuid, icon));
        }
        let mut ops = self.ops.lock();
        ops.mobs.insert(id, rec);
        if kept {
            ops.copied(e.uuid);
            ops.kept.insert(id);
            ops.asking.push(id);
        }
        ops.pending.push(Pending::Spawn(dim, Box::new(e)));
        if !company.is_empty() {
            ops.pending.push(Pending::Company {
                dim,
                of: id,
                effects: company,
            });
        }
        if !tags.is_empty() {
            ops.pending.push(Pending::Riders {
                dim,
                vehicle: id,
                tags,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "plugin_spawn_tests.rs"]
mod tests;
