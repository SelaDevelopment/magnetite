// The data a spawn group shares and the finalize step of each mob.

use super::biome_tagged;
use super::rules::{self, Reason, SpawnLevel, short};
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_data::entity_data as data;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::mob::allowed_in_peaceful;
use magnetite_entity::mob::equip::{MAINHAND, OFFHAND, SADDLE};
use magnetite_entity::mob::herd::HerdOp;
use magnetite_entity::{Effect, GameOp, Rng, Vec3, VehicleOp, mth, new_mob};
use magnetite_protocol::types::{ItemStack, MetaValue};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, OnceLock};

/// A mob made by a spawner before it joins the world.
pub(crate) type NewMob = magnetite_entity::Entity<Infallible>;

/// Baby odds a group shares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ageable {
    /// Members finalized so far.
    pub size: i32,
    /// Later members may be babies.
    pub babies: bool,
    /// Chance of a later member to be a baby.
    pub chance: f32,
}

impl Ageable {
    fn new(babies: bool, chance: f32) -> Self {
        Self {
            size: 0,
            babies,
            chance,
        }
    }
}

/// Zombie group state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zombies {
    /// Every member is a baby.
    pub baby: bool,
    /// Babies may ride chickens.
    pub jockey: bool,
}

/// Data one spawn group shares.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Group {
    /// The first member is still to come.
    #[default]
    None,
    /// Baby odds only.
    Ageable(Ageable),
    /// One horse coat.
    Horse(Ageable, i32),
    /// One llama coat.
    Llama(Ageable, i32),
    /// One rabbit type.
    Rabbit(Ageable, i32),
    /// One fox type.
    Fox(Ageable, i32),
    /// One wolf variant by network id.
    Wolf(Ageable, u32),
    /// Two axolotl colors the members pick from.
    Axolotl(Ageable, [i32; 2]),
    /// Fish behind one leader.
    School(i32),
    /// Tropical fish behind one leader with one packed pattern.
    Tropical(i32, i32),
    /// Zombie babies and jockeys.
    Zombie(Zombies),
    /// One effect a spider group carries.
    Spider(Option<i32>),
}

impl Group {
    fn ageable(&mut self) -> Option<&mut Ageable> {
        match self {
            Group::Ageable(a)
            | Group::Horse(a, _)
            | Group::Llama(a, _)
            | Group::Rabbit(a, _)
            | Group::Fox(a, _)
            | Group::Wolf(a, _)
            | Group::Axolotl(a, _) => Some(a),
            _ => None,
        }
    }
}

/// What finalizing needs besides the mob.
pub(crate) struct Ctx<'a, L: SpawnLevel> {
    /// The level the mob joins.
    pub level: &'a L,
    /// Why it spawns.
    pub reason: Reason,
    /// The level random.
    pub rng: &'a mut Rng,
    /// Reserves an entity id.
    pub reserve: &'a dyn Fn() -> i32,
    /// Spawns, mounts and effects that follow the mob.
    pub out: Vec<Effect>,
}

fn block_pos(at: Vec3) -> [i32; 3] {
    [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)]
}

fn kind(name: &str) -> Option<&'static EntityTypeInfo> {
    entities::by_name(name)
}

fn stack(name: &str) -> ItemStack {
    magnetite_data::registries::ITEM
        .id(name)
        .map_or_else(ItemStack::empty, |id| ItemStack::new(id as i32, 1))
}

fn set_int(mob: &mut NewMob, index: u8, v: i32) {
    mob.meta.set(index, MetaValue::Int(v));
}

fn ensure_id<L: SpawnLevel>(mob: &mut NewMob, cx: &Ctx<'_, L>) -> i32 {
    if mob.id <= 0 {
        mob.id = (cx.reserve)();
    }
    mob.id
}

/// Types of the AgeableMob class.
pub(crate) fn ageable(kind: &EntityTypeInfo) -> bool {
    rules::animal_class(kind)
        || matches!(
            short(kind),
            "villager" | "wandering_trader" | "dolphin" | "squid" | "glow_squid"
        )
}

// Makes an ageable mob a baby.
fn make_baby(mob: &mut NewMob) {
    let age = if mob.kind.name == "minecraft:sniffer" {
        -48000
    } else {
        -24000
    };
    mob.apply_age(age);
}

// Baby odds of later members.
fn ageable_step(mob: &mut NewMob, group: &mut Group, rng: &mut Rng) {
    if *group == Group::None {
        *group = Group::Ageable(Ageable::new(true, 0.05));
    }
    let Some(a) = group.ageable() else {
        return;
    };
    let baby = a.babies && a.size > 0 && rng.next_float() <= a.chance;
    a.size += 1;
    if baby {
        make_baby(mob);
    }
}

// The follow range bonus draw and the main hand.
fn mob_step(mob: &mut NewMob, rng: &mut Rng) {
    rng.triangle(0.0, 0.11485000000000001);
    let left = rng.next_float() < 0.05;
    let index = data::mob::DATA_MOB_FLAGS_ID.index;
    let flags = match mob.meta.get(index) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    };
    let flags = if left { flags | 2 } else { flags & !2 };
    mob.meta.set(index, MetaValue::Byte(flags));
}

// Random horse health, speed and jump.
fn randomize_horse(mob: &mut NewMob, rng: &mut Rng) {
    let mut health = || 15.0 + rng.next_int(8) as f64 + rng.next_int(9) as f64;
    match short(mob.kind) {
        "horse" => {
            let h = health();
            let speed = (0.449_999_988_079_071_04
                + rng.next_double() * 0.3
                + rng.next_double() * 0.3
                + rng.next_double() * 0.3)
                * 0.25;
            let jump = 0.400_000_005_960_464_5
                + rng.next_double() * 0.2
                + rng.next_double() * 0.2
                + rng.next_double() * 0.2;
            set_health(mob, h);
            mob.set_mob_attribute_base("movement_speed", speed);
            mob.set_mob_attribute_base("jump_strength", jump);
        }
        "donkey" | "mule" | "llama" | "trader_llama" => {
            let h = health();
            set_health(mob, h);
        }
        "skeleton_horse" => {
            let jump = 0.400_000_005_960_464_5
                + rng.next_double() * 0.2
                + rng.next_double() * 0.2
                + rng.next_double() * 0.2;
            mob.set_mob_attribute_base("jump_strength", jump);
        }
        "zombie_horse" => {
            let step = 0.066_666_666_666_666_67;
            let jump = 0.5
                + rng.next_double() * step
                + rng.next_double() * step
                + rng.next_double() * step;
            let speed = (9.0 + rng.next_double() + rng.next_double() + rng.next_double())
                / 42.159_999_847_412_11;
            mob.set_mob_attribute_base("jump_strength", jump);
            mob.set_mob_attribute_base("movement_speed", speed);
        }
        _ => {}
    }
}

fn set_health(mob: &mut NewMob, max: f64) {
    mob.set_mob_attribute_base("max_health", max);
    let h = mob.mob().map_or(max as f32, |m| m.health);
    mob.meta.set(
        data::living_entity::DATA_HEALTH_ID.index,
        MetaValue::Float(h),
    );
}

// Default group odds and the random stats of every horse.
fn horse_step(mob: &mut NewMob, group: &mut Group, rng: &mut Rng) {
    if *group == Group::None {
        *group = Group::Ageable(Ageable::new(true, 0.2));
    }
    randomize_horse(mob, rng);
}

// Spawn conditions of one variant entry.
#[derive(Clone, Debug)]
enum Cond {
    Always,
    Biome(Vec<String>),
    Structure(Vec<String>),
    Moon(Option<f64>, Option<f64>),
}

// Ids of a holder set.
fn holders(v: &serde_json::Value) -> Vec<String> {
    match v {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Array(a) => a
            .iter()
            .filter_map(|e| e.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

// Structure ids of a structure tag.
fn structure_tag(tag: &str, out: &mut Vec<String>, depth: u32) {
    let path = tag.strip_prefix("minecraft:").unwrap_or(tag);
    let Some(t) = magnetite_data::files::data_json(&format!("tags/worldgen/structure/{path}.json"))
    else {
        return;
    };
    for v in holders(&t["values"]) {
        match v.strip_prefix('#') {
            Some(inner) if depth < 8 => structure_tag(inner, out, depth + 1),
            Some(_) => {}
            None => out.push(v),
        }
    }
}

fn cond_of(v: &serde_json::Value) -> Cond {
    let ty = v["type"].as_str().unwrap_or("");
    match ty.strip_prefix("minecraft:").unwrap_or(ty) {
        "biome" => Cond::Biome(holders(&v["biomes"])),
        "structure" => {
            let mut out = Vec::new();
            for h in holders(&v["structures"]) {
                match h.strip_prefix('#') {
                    Some(tag) => structure_tag(tag, &mut out, 0),
                    None => out.push(h),
                }
            }
            Cond::Structure(out)
        }
        "moon_brightness" => {
            let r = &v["range"];
            match r.as_f64() {
                Some(x) => Cond::Moon(Some(x), Some(x)),
                None => Cond::Moon(r["min"].as_f64(), r["max"].as_f64()),
            }
        }
        _ => Cond::Always,
    }
}

/// Selectors of a variant registry.
type Selectors = Arc<Vec<(u32, i32, Cond)>>;

// Selectors of every entry of a variant registry in id order.
fn selectors(registry: &str) -> Selectors {
    static CACHE: OnceLock<RwLock<HashMap<String, Selectors>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(s) = cache.read().get(registry) {
        return s.clone();
    }
    let mut out = Vec::new();
    let folder = registry.strip_prefix("minecraft:").unwrap_or(registry);
    if let Some(reg) = magnetite_data::network::registry(registry) {
        for (i, e) in reg.entries.iter().enumerate() {
            let name = e.id.strip_prefix("minecraft:").unwrap_or(&e.id);
            let Some(json) = magnetite_data::files::data_json(&format!("{folder}/{name}.json"))
            else {
                continue;
            };
            for s in json["spawn_conditions"].as_array().into_iter().flatten() {
                let priority = s["priority"].as_i64().unwrap_or(0) as i32;
                let cond = s.get("condition").map_or(Cond::Always, cond_of);
                out.push((i as u32, priority, cond));
            }
        }
    }
    let arc = Arc::new(out);
    cache.write().insert(registry.to_owned(), arc.clone());
    arc
}

fn cond_holds(l: &impl SpawnLevel, c: &Cond, p: [i32; 3]) -> bool {
    match c {
        Cond::Always => true,
        Cond::Biome(set) => l.biome(p).is_some_and(|b| {
            set.iter().any(|h| match h.strip_prefix('#') {
                Some(tag) => biome_tagged(b, tag),
                None => {
                    magnetite_data::network::registry("minecraft:worldgen/biome")
                        .and_then(|r| r.id_of(h))
                        == Some(b)
                }
            })
        }),
        Cond::Structure(set) => l.in_structure(p, &|id| set.iter().any(|s| s == id)),
        Cond::Moon(min, max) => {
            let f = l.facts();
            let moon = f64::from(rules::MOON_BRIGHTNESS[rules::moon_phase(f.dim, f.day_time)]);
            min.is_none_or(|m| moon >= m) && max.is_none_or(|m| moon <= m)
        }
    }
}

/// The variant a registry gives a spot by its spawn conditions.
pub(crate) fn select_variant(
    l: &impl SpawnLevel,
    registry: &str,
    p: [i32; 3],
    rng: &mut Rng,
) -> Option<u32> {
    let all = selectors(registry);
    let mut sorted: Vec<&(u32, i32, Cond)> = all.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(e.1));
    let mut best = i32::MIN;
    let mut picked = Vec::new();
    for e in sorted {
        if e.1 < best {
            continue;
        }
        if cond_holds(l, &e.2, p) {
            best = e.1;
            picked.push(e.0);
        }
    }
    if picked.is_empty() {
        return None;
    }
    Some(picked[rng.next_int(picked.len() as i32) as usize])
}

// A random entry of a registry.
fn random_entry(registry: &str, rng: &mut Rng) -> Option<u32> {
    let n = magnetite_data::network::registry(registry)?.entries.len();
    (n > 0).then(|| rng.next_int(n as i32) as u32)
}

// Wool color by the biome climate.
fn sheep_color(l: &impl SpawnLevel, p: [i32; 3], rng: &mut Rng) -> u8 {
    const WHITE: u8 = 0;
    const PINK: u8 = 6;
    const GRAY: u8 = 7;
    const LIGHT_GRAY: u8 = 8;
    const BROWN: u8 = 12;
    const BLACK: u8 = 15;
    let biome = l.biome(p);
    let tagged = |t: &str| biome.is_some_and(|b| biome_tagged(b, t));
    let (rare, common) = if tagged("minecraft:spawns_warm_variant_farm_animals") {
        ([GRAY, LIGHT_GRAY, WHITE, BLACK], BROWN)
    } else if tagged("minecraft:spawns_cold_variant_farm_animals") {
        ([LIGHT_GRAY, GRAY, WHITE, BROWN], BLACK)
    } else {
        ([BLACK, GRAY, LIGHT_GRAY, BROWN], WHITE)
    };
    match rng.next_int(100) {
        r @ 0..15 => rare[(r / 5) as usize],
        15..18 => rare[3],
        _ => {
            if rng.next_int(500) < 499 {
                common
            } else {
                PINK
            }
        }
    }
}

// Rabbit type by the biome.
pub(crate) fn rabbit_of(biome: Option<u32>, rng: &mut Rng) -> i32 {
    let r = rng.next_int(100);
    if biome.is_some_and(|b| biome_tagged(b, "minecraft:spawns_white_rabbits")) {
        if r < 80 { 1 } else { 3 }
    } else if biome.is_some_and(|b| biome_tagged(b, "minecraft:spawns_gold_rabbits")) {
        4
    } else if r < 50 {
        0
    } else if r < 90 {
        5
    } else {
        2
    }
}

// Packed tropical fish patterns of the common variants.
const TROPICAL_COMMON: [(i32, i32, i32); 22] = [
    (0x101, 1, 7),
    (0x001, 7, 7),
    (0x001, 7, 11),
    (0x501, 0, 7),
    (0x100, 11, 7),
    (0x000, 1, 0),
    (0x500, 6, 3),
    (0x301, 10, 4),
    (0x501, 0, 14),
    (0x500, 0, 4),
    (0x201, 0, 7),
    (0x501, 0, 1),
    (0x300, 9, 6),
    (0x400, 5, 3),
    (0x401, 14, 0),
    (0x200, 7, 14),
    (0x301, 14, 0),
    (0x001, 0, 4),
    (0x000, 14, 0),
    (0x100, 7, 0),
    (0x400, 15, 1),
    (0x300, 15, 0),
];

const TROPICAL_PATTERNS: [i32; 12] = [
    0x000, 0x100, 0x200, 0x300, 0x400, 0x500, 0x001, 0x101, 0x201, 0x301, 0x401, 0x501,
];

fn pack_tropical(pattern: i32, base: i32, color: i32) -> i32 {
    (pattern & 0xffff) | (base & 0xff) << 16 | (color & 0xff) << 24
}

// A rider made for a jockey. Peaceful refuses the kinds it never holds.
fn rider<L: SpawnLevel>(name: &str, at: Vec3, yaw: f32, cx: &mut Ctx<'_, L>) -> Option<NewMob> {
    if cx.level.facts().difficulty == 0 && !allowed_in_peaceful(name) {
        return None;
    }
    let mut m = new_mob(0, kind(name)?, at, magnetite_entity::entity_rng())?;
    m.yaw = yaw;
    m.body_yaw = yaw;
    m.head_yaw = yaw;
    m.id = (cx.reserve)();
    m.birth.reason = match m.kind.name {
        "minecraft:chicken" | "minecraft:camel_husk" | "minecraft:zombie_nautilus" => {
            SpawnReason::Mount
        }
        _ => SpawnReason::Jockey,
    };
    Some(m)
}

// Spawns a finalized rider and puts it on a vehicle.
fn mount<L: SpawnLevel>(mut passenger: NewMob, vehicle: i32, cx: &mut Ctx<'_, L>) {
    let mut group = Group::None;
    let mut more = Vec::new();
    std::mem::swap(&mut more, &mut cx.out);
    finalize(&mut passenger, &mut group, cx);
    let theirs = std::mem::replace(&mut cx.out, more);
    let id = passenger.id;
    cx.out.push(Effect::Spawn(Box::new(passenger)));
    cx.out.extend(theirs);
    cx.out.push(Effect::Vehicle(VehicleOp::Seat {
        passenger: id,
        vehicle,
    }));
}

// Gives a mob the gear of its spot.
fn dress<L: SpawnLevel>(mob: &mut NewMob, cx: &Ctx<'_, L>) {
    let special = rules::special_multiplier(cx.level, block_pos(mob.pos));
    mob.finalize_equipment(cx.level.facts().difficulty, special);
}

// Zombie babies, chicken jockeys and door breaking odds.
fn zombie_step<L: SpawnLevel>(mob: &mut NewMob, group: &mut Group, cx: &mut Ctx<'_, L>) {
    mob_step(mob, cx.rng);
    let special = rules::special_multiplier(cx.level, block_pos(mob.pos));
    let pickup = cx.rng.next_float() < 0.55 * special;
    if let Some(m) = mob.mob_mut() {
        m.x.equip.pickup = pickup;
    }
    if *group == Group::None {
        let baby = cx.rng.next_float() < 0.05;
        *group = Group::Zombie(Zombies { baby, jockey: true });
    }
    let Group::Zombie(z) = *group else {
        return;
    };
    if z.baby {
        mob.meta
            .set(data::zombie::DATA_BABY_ID.index, MetaValue::Boolean(true));
        if z.jockey && cx.rng.next_float() < 0.05 {
            let near = mob.bbox().inflate(5.0, 3.0, 5.0);
            if let Some(chicken) = cx.level.free_chicken(&near) {
                let passenger = ensure_id(mob, cx);
                let op = VehicleOp::Jockey { passenger, chicken };
                cx.out.push(Effect::Vehicle(op));
            }
        } else if z.jockey && cx.rng.next_float() < 0.05 {
            let id = ensure_id(mob, cx);
            if let Some(mut chicken) = rider("minecraft:chicken", mob.pos, mob.yaw, cx) {
                chicken.mark_chicken_jockey();
                let cid = chicken.id;
                let mut group = Group::None;
                let saved = std::mem::take(&mut cx.out);
                finalize(&mut chicken, &mut group, cx);
                let theirs = std::mem::replace(&mut cx.out, saved);
                cx.out.push(Effect::Spawn(Box::new(chicken)));
                cx.out.extend(theirs);
                cx.out.push(Effect::Vehicle(VehicleOp::Seat {
                    passenger: id,
                    vehicle: cid,
                }));
            }
        }
    }
    cx.rng.next_float();
}

/// Finalizes a new mob of a spawn group.
pub(crate) fn finalize<L: SpawnLevel>(mob: &mut NewMob, group: &mut Group, cx: &mut Ctx<'_, L>) {
    let p = block_pos(mob.pos);
    let name = short(mob.kind);
    if cx.reason == Reason::Structure {
        mob.stays_a_follower();
    }
    match name {
        "horse" => {
            let v = match group {
                Group::Horse(_, v) => *v,
                _ => {
                    let v = cx.rng.next_int(7);
                    *group = Group::Horse(Ageable::new(true, 0.05), v);
                    v
                }
            };
            let markings = cx.rng.next_int(5);
            set_int(
                mob,
                data::horse::DATA_ID_TYPE_VARIANT.index,
                (v & 0xff) | ((markings << 8) & 0xff00),
            );
            horse_step(mob, group, cx.rng);
        }
        "llama" | "trader_llama" => {
            let max = if cx.rng.next_float() < 0.04 { 5 } else { 3 };
            let strength = 1 + cx.rng.next_int(max);
            set_int(mob, data::llama::DATA_STRENGTH_ID.index, strength);
            let v = match group {
                Group::Llama(_, v) => *v,
                _ => {
                    let v = cx.rng.next_int(4);
                    *group = Group::Llama(Ageable::new(true, 0.05), v);
                    v
                }
            };
            set_int(mob, data::llama::DATA_VARIANT_ID.index, v);
            horse_step(mob, group, cx.rng);
        }
        "donkey" | "mule" | "skeleton_horse" | "camel" | "camel_husk" => {
            horse_step(mob, group, cx.rng)
        }
        "zombie_horse" => {
            if cx.reason == Reason::Natural {
                let vehicle = ensure_id(mob, cx);
                if let Some(mut z) = rider("minecraft:zombie", mob.pos, mob.yaw, cx) {
                    let mut g = Group::None;
                    let saved = std::mem::take(&mut cx.out);
                    finalize(&mut z, &mut g, cx);
                    let theirs = std::mem::replace(&mut cx.out, saved);
                    dress(&mut z, cx);
                    z.set_equipment(MAINHAND, stack("iron_spear"));
                    let id = z.id;
                    cx.out.push(Effect::Spawn(Box::new(z)));
                    cx.out.extend(theirs);
                    cx.out.push(Effect::Vehicle(VehicleOp::Seat {
                        passenger: id,
                        vehicle,
                    }));
                }
            }
            horse_step(mob, group, cx.rng);
        }
        "rabbit" => {
            let mut v = rabbit_of(cx.level.biome(p), cx.rng);
            match group {
                Group::Rabbit(_, g) => v = *g,
                _ => *group = Group::Rabbit(Ageable::new(true, 1.0), v),
            }
            set_int(mob, data::rabbit::DATA_TYPE_ID.index, v);
        }
        "fox" => {
            let snow = cx
                .level
                .biome(p)
                .is_some_and(|b| biome_tagged(b, "minecraft:spawns_snow_foxes"));
            let mut v = i32::from(snow);
            let mut baby = false;
            match group {
                Group::Fox(a, g) => {
                    v = *g;
                    baby = a.size >= 2;
                }
                _ => *group = Group::Fox(Ageable::new(false, 0.05), v),
            }
            set_int(mob, data::fox::DATA_TYPE_ID.index, v);
            if baby {
                mob.apply_age(-24000);
            }
        }
        "wolf" => {
            match group {
                Group::Wolf(_, v) => {
                    let v = *v as i32;
                    mob.meta
                        .set(data::wolf::DATA_VARIANT_ID.index, MetaValue::WolfVariant(v));
                }
                _ => {
                    if let Some(v) = select_variant(cx.level, "minecraft:wolf_variant", p, cx.rng) {
                        mob.meta.set(
                            data::wolf::DATA_VARIANT_ID.index,
                            MetaValue::WolfVariant(v as i32),
                        );
                        *group = Group::Wolf(Ageable::new(false, 0.05), v);
                    }
                }
            }
            if let Some(s) = random_entry("minecraft:wolf_sound_variant", cx.rng) {
                mob.meta.set(
                    data::wolf::DATA_SOUND_VARIANT_ID.index,
                    MetaValue::WolfSoundVariant(s as i32),
                );
            }
        }
        "cow" | "pig" | "chicken" => {
            let (reg, sounds, index, make): (_, _, _, fn(i32) -> MetaValue) = match name {
                "cow" => (
                    "minecraft:cow_variant",
                    "minecraft:cow_sound_variant",
                    data::cow::DATA_VARIANT_ID.index,
                    MetaValue::CowVariant,
                ),
                "pig" => (
                    "minecraft:pig_variant",
                    "minecraft:pig_sound_variant",
                    data::pig::DATA_VARIANT_ID.index,
                    MetaValue::PigVariant,
                ),
                _ => (
                    "minecraft:chicken_variant",
                    "minecraft:chicken_sound_variant",
                    data::chicken::DATA_VARIANT_ID.index,
                    MetaValue::ChickenVariant,
                ),
            };
            if let Some(v) = select_variant(cx.level, reg, p, cx.rng) {
                mob.meta.set(index, make(v as i32));
            }
            // The sound variant stays the one the new mob picked.
            random_entry(sounds, cx.rng);
        }
        "frog" => {
            if let Some(v) = select_variant(cx.level, "minecraft:frog_variant", p, cx.rng) {
                mob.meta.set(
                    data::frog::DATA_VARIANT_ID.index,
                    MetaValue::FrogVariant(v as i32),
                );
            }
            cx.rng.next_int(41);
        }
        "nautilus" => mob.calm_nautilus(),
        "zombie_nautilus" => {
            let all = "minecraft:zombie_nautilus_variant";
            if let Some(v) = select_variant(cx.level, all, p, cx.rng) {
                mob.meta.set(
                    data::zombie_nautilus::DATA_VARIANT_ID.index,
                    MetaValue::ZombieNautilusVariant(v as i32),
                );
            }
            mob.calm_nautilus();
        }
        "phantom" => mob.set_phantom_anchor([p[0], p[1] + 5, p[2]]),
        "sheep" => {
            let color = sheep_color(cx.level, p, cx.rng);
            if let Some(m) = mob.mob_mut() {
                m.sheep_color = color;
                m.sheared = false;
            }
            mob.meta.set(
                data::sheep::DATA_WOOL_ID.index,
                MetaValue::Byte(color as i8),
            );
        }
        "ocelot" | "polar_bear" if *group == Group::None => {
            *group = Group::Ageable(Ageable::new(true, 1.0));
        }
        "parrot" => {
            let v = cx.rng.next_int(5);
            set_int(mob, data::parrot::DATA_VARIANT_ID.index, v);
            if *group == Group::None {
                *group = Group::Ageable(Ageable::new(false, 0.05));
            }
        }
        "panda" => {
            let main = magnetite_entity::panda_gene(cx.rng);
            let hidden = magnetite_entity::panda_gene(cx.rng);
            mob.meta
                .set(data::panda::MAIN_GENE_ID.index, MetaValue::Byte(main));
            mob.meta
                .set(data::panda::HIDDEN_GENE_ID.index, MetaValue::Byte(hidden));
            mob.build_panda();
            if *group == Group::None {
                *group = Group::Ageable(Ageable::new(true, 0.2));
            }
        }
        "goat" => {
            cx.rng.next_int(601);
            cx.rng.next_int(5401);
            let screaming = cx.rng.next_double() < 0.02;
            mob.meta.set(
                data::goat::DATA_IS_SCREAMING_GOAT.index,
                MetaValue::Boolean(screaming),
            );
            let adult = mob.mob().is_none_or(|m| m.x.age >= 0);
            if adult && cx.rng.next_float() < 0.1 {
                let horn = if cx.rng.next_bool() {
                    data::goat::DATA_HAS_LEFT_HORN.index
                } else {
                    data::goat::DATA_HAS_RIGHT_HORN.index
                };
                mob.meta.set(horn, MetaValue::Boolean(false));
            }
        }
        "dolphin" if *group == Group::None => {
            *group = Group::Ageable(Ageable::new(true, 0.1));
        }
        "axolotl" => {
            let mut baby = false;
            match group {
                Group::Axolotl(a, _) => baby = a.size >= 2,
                _ => {
                    let a = cx.rng.next_int(4);
                    let b = cx.rng.next_int(4);
                    *group = Group::Axolotl(Ageable::new(false, 0.05), [a, b]);
                }
            }
            if let Group::Axolotl(_, types) = group {
                let v = types[cx.rng.next_int(2) as usize];
                set_int(mob, data::axolotl::DATA_VARIANT.index, v);
            }
            if baby {
                mob.apply_age(-24000);
            }
        }
        "strider" => strider_step(mob, group, cx),
        "hoglin" if cx.rng.next_float() < 0.2 => make_baby(mob),
        "zoglin" if cx.rng.next_float() < 0.2 => mob.zoglin_born_young(),
        "copper_golem" => {
            mob.play_sound("minecraft:entity.copper_golem.spawn", 1.0, 1.0, &mut cx.out);
        }
        _ => {}
    }
    if ageable(mob.kind) {
        ageable_step(mob, group, cx.rng);
    }
    match name {
        "zombie" | "husk" | "drowned" | "frostbite" | "zombie_villager" | "zombified_piglin" => {
            zombie_step(mob, group, cx);
            match name {
                "husk" => husk_step(mob, cx),
                "drowned" => drowned_step(mob, cx),
                _ => {}
            }
        }
        "cod" | "salmon" | "tropical_fish" => {
            mob_step(mob, cx.rng);
            school_step(mob, group, cx);
        }
        "spider" => spider_step(mob, group, cx),
        // Cave spiders skip the whole finalize chain.
        "cave_spider" => {}
        "slime" | "magma_cube" => {
            if *group == Group::None {
                *group = Group::Ageable(Ageable::new(false, 0.05));
            }
            mob_step(mob, cx.rng);
            let special = rules::special_multiplier(cx.level, p);
            let mut scale = cx.rng.next_int(3);
            if scale < 2 && cx.rng.next_float() < 0.5 * special {
                scale += 1;
            }
            mob.set_cube_size(1 << scale);
        }
        "piglin" => {
            mob.rest_from_hunting();
            if cx.reason == Reason::Structure {
                let special = rules::special_multiplier(cx.level, p);
                mob.finalize_bastion_piglin(special);
            } else if cx.rng.next_float() < 0.2 {
                mob.meta
                    .set(data::piglin::DATA_BABY_ID.index, MetaValue::Boolean(true));
            }
            mob_step(mob, cx.rng);
        }
        "cat" => {
            mob_step(mob, cx.rng);
            if let Some(v) = select_variant(cx.level, "minecraft:cat_variant", p, cx.rng) {
                mob.meta.set(
                    data::cat::DATA_VARIANT_ID.index,
                    MetaValue::CatVariant(v as i32),
                );
            }
            if let Some(s) = random_entry("minecraft:cat_sound_variant", cx.rng) {
                mob.meta.set(
                    data::cat::DATA_SOUND_VARIANT_ID.index,
                    MetaValue::CatSoundVariant(s as i32),
                );
            }
        }
        _ => mob_step(mob, cx.rng),
    }
}

// Riders and the group odds of striders.
fn strider_step<L: SpawnLevel>(mob: &mut NewMob, group: &mut Group, cx: &mut Ctx<'_, L>) {
    if mob.mob().is_some_and(|m| m.x.age < 0) {
        return;
    }
    if cx.rng.next_int(30) == 0 && cx.level.facts().monsters {
        let vehicle = ensure_id(mob, cx);
        if let Some(mut piglin) = rider("minecraft:zombified_piglin", mob.pos, mob.yaw, cx) {
            let mut g = Group::Zombie(Zombies {
                baby: cx.rng.next_float() < 0.05,
                jockey: false,
            });
            let saved = std::mem::take(&mut cx.out);
            finalize(&mut piglin, &mut g, cx);
            let theirs = std::mem::replace(&mut cx.out, saved);
            dress(&mut piglin, cx);
            piglin.set_equipment(MAINHAND, stack("warped_fungus_on_a_stick"));
            let id = piglin.id;
            cx.out.push(Effect::Spawn(Box::new(piglin)));
            cx.out.extend(theirs);
            cx.out.push(Effect::Vehicle(VehicleOp::Seat {
                passenger: id,
                vehicle,
            }));
            mob.hold(SADDLE, stack("saddle"));
        }
        *group = Group::Ageable(Ageable::new(true, 0.0));
    } else if cx.rng.next_int(10) == 0 {
        let vehicle = ensure_id(mob, cx);
        if let Some(mut baby) = rider("minecraft:strider", mob.pos, mob.yaw, cx) {
            baby.apply_age(-24000);
            mount(baby, vehicle, cx);
        }
        *group = Group::Ageable(Ageable::new(true, 0.0));
    } else {
        *group = Group::Ageable(Ageable::new(true, 0.5));
    }
}

// The camel husk a natural husk may ride with a parched.
fn husk_step<L: SpawnLevel>(mob: &mut NewMob, cx: &mut Ctx<'_, L>) {
    if cx.reason != Reason::Natural {
        return;
    }
    let Some(camel_kind) = kind("minecraft:camel_husk") else {
        return;
    };
    let at = Vec3::new(
        f64::from(mth::floor(mob.pos.x)) + 0.5,
        f64::from(mth::floor(mob.pos.y)),
        f64::from(mth::floor(mob.pos.z)) + 0.5,
    );
    if cx.level.collides(&rules::spawn_box(camel_kind, at)) {
        return;
    }
    if cx.rng.next_float() >= 0.1 {
        return;
    }
    dress(mob, cx);
    mob.set_equipment(MAINHAND, stack("iron_spear"));
    let husk = ensure_id(mob, cx);
    let Some(mut camel) = rider("minecraft:camel_husk", mob.pos, mob.yaw, cx) else {
        return;
    };
    let mut g = Group::None;
    let saved = std::mem::take(&mut cx.out);
    finalize(&mut camel, &mut g, cx);
    let theirs = std::mem::replace(&mut cx.out, saved);
    let camel_id = camel.id;
    cx.out.push(Effect::Spawn(Box::new(camel)));
    cx.out.extend(theirs);
    cx.out.push(Effect::Vehicle(VehicleOp::Seat {
        passenger: husk,
        vehicle: camel_id,
    }));
    if let Some(parched) = rider("minecraft:parched", mob.pos, mob.yaw, cx) {
        mount(parched, camel_id, cx);
    }
}

// The nautilus shell and the zombie nautilus a trident drowned may ride.
fn drowned_step<L: SpawnLevel>(mob: &mut NewMob, cx: &mut Ctx<'_, L>) {
    let wild = matches!(cx.reason, Reason::Natural | Reason::Structure);
    // The trident in its hand decides about the mount.
    if wild {
        dress(mob, cx);
    }
    if mob.equipment(OFFHAND).is_empty() && cx.rng.next_float() < 0.03 {
        mob.set_equipment(OFFHAND, stack("nautilus_shell"));
        if let Some(m) = mob.mob_mut() {
            m.x.equip.drop[OFFHAND] = 2.0;
        }
    }
    let grown = mob.mob().is_some_and(|m| m.x.age >= 0);
    let trident = grown && mob.equipment(MAINHAND).item == stack("trident").item;
    if !wild || !trident || cx.rng.next_float() >= 0.5 {
        return;
    }
    let p = block_pos(mob.pos);
    let frequent = cx
        .level
        .biome(p)
        .is_some_and(|b| biome_tagged(b, "minecraft:more_frequent_drowned_spawns"));
    let baby = matches!(
        mob.meta.get(data::zombie::DATA_BABY_ID.index),
        Some(MetaValue::Boolean(true))
    );
    if frequent || baby {
        return;
    }
    let passenger = ensure_id(mob, cx);
    let Some(mut nautilus) = rider("minecraft:zombie_nautilus", mob.pos, mob.yaw, cx) else {
        return;
    };
    if let Some(m) = nautilus.mob_mut() {
        m.x.persistent = cx.reason == Reason::Structure;
    }
    let mut g = Group::None;
    let saved = std::mem::take(&mut cx.out);
    finalize(&mut nautilus, &mut g, cx);
    let theirs = std::mem::replace(&mut cx.out, saved);
    let vehicle = nautilus.id;
    cx.out.push(Effect::Spawn(Box::new(nautilus)));
    cx.out.extend(theirs);
    cx.out
        .push(Effect::Vehicle(VehicleOp::Seat { passenger, vehicle }));
}

// The school and tropical patterns of fish.
fn school_step<L: SpawnLevel>(mob: &mut NewMob, group: &mut Group, cx: &mut Ctx<'_, L>) {
    if short(mob.kind) == "salmon" {
        // Salmon pick their size with their own random.
        let r = mob.rng.next_int(95);
        let size = if r < 30 {
            0
        } else if r < 80 {
            1
        } else {
            2
        };
        set_int(mob, data::salmon::DATA_TYPE.index, size);
    }
    match *group {
        Group::School(leader) | Group::Tropical(leader, _) => {
            let join = HerdOp::Join {
                mob: ensure_id(mob, cx),
                leader,
            };
            cx.out.push(Effect::Game(GameOp::Herd(join)));
        }
        _ => *group = Group::School(ensure_id(mob, cx)),
    }
    if short(mob.kind) != "tropical_fish" {
        return;
    }
    let variant = match *group {
        Group::Tropical(_, v) => v,
        Group::School(_) => {
            if cx.rng.next_float() < 0.9 {
                let (pat, base, color) = TROPICAL_COMMON[cx.rng.next_int(22) as usize];
                let v = pack_tropical(pat, base, color);
                // The next fish follow the one that chose the look.
                *group = Group::Tropical(ensure_id(mob, cx), v);
                v
            } else {
                let pat = TROPICAL_PATTERNS[cx.rng.next_int(12) as usize];
                let base = cx.rng.next_int(16);
                let color = cx.rng.next_int(16);
                pack_tropical(pat, base, color)
            }
        }
        _ => return,
    };
    set_int(
        mob,
        data::tropical_fish::DATA_ID_TYPE_VARIANT.index,
        variant,
    );
}

/// True when a tropical fish of the group swims alone.
pub(crate) fn lone_fish(kind: &EntityTypeInfo, group: &Group) -> bool {
    short(kind) == "tropical_fish" && matches!(group, Group::School(_))
}

// Skeleton jockeys and the effect a hard spider group shares.
fn spider_step<L: SpawnLevel>(mob: &mut NewMob, group: &mut Group, cx: &mut Ctx<'_, L>) {
    mob_step(mob, cx.rng);
    if cx.rng.next_int(100) == 0 {
        let vehicle = ensure_id(mob, cx);
        if let Some(skeleton) = rider("minecraft:skeleton", mob.pos, mob.yaw, cx) {
            mount(skeleton, vehicle, cx);
        }
    }
    if *group == Group::None {
        let mut effect = None;
        let p = block_pos(mob.pos);
        let hard = cx.level.facts().difficulty >= 3;
        if hard && cx.rng.next_float() < 0.1 * rules::special_multiplier(cx.level, p) {
            let name = match cx.rng.next_int(5) {
                0 | 1 => "speed",
                2 => "strength",
                3 => "regeneration",
                _ => "invisibility",
            };
            effect = magnetite_data::registries::MOB_EFFECT
                .id(name)
                .map(|i| i as i32);
        }
        *group = Group::Spider(effect);
    }
    if let Group::Spider(Some(effect)) = *group {
        let target = ensure_id(mob, cx);
        cx.out
            .push(Effect::MobEffect(magnetite_entity::EffectApply {
                target,
                spec: magnetite_entity::EffectSpec {
                    effect,
                    amplifier: 0,
                    duration: -1,
                    ambient: false,
                    visible: true,
                    icon: true,
                    hidden: None,
                },
                scale: 1.0,
                source: None,
                origin: None,
                cause: magnetite_entity::entity_events::cause::SPIDER_SPAWN,
            }));
    }
}

#[cfg(test)]
#[path = "spawn_groups_tests.rs"]
mod tests;
