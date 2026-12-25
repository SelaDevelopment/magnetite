// Entities in the vanilla saved format. A new kind needs an arm in save_kind and load_kind.

use crate::entity::{Body, Entity};
use crate::item::ItemData;
use crate::item_nbt::{item_from_nbt, item_to_nbt, text_from_tag, uuid_from_tag, uuid_tag};
use crate::math::Vec3;
use crate::thing::{Pickup, ThingKind, Throwable, new_fireball, new_tnt, throw_item};
use crate::{entity_rng, new_item, new_mob, new_orb};
use magnetite_data::entities;
use magnetite_data::entity_data::{end_crystal, entity as base, primed_tnt, wither_skull};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{BlockPos, ItemStack, MetaValue};
use std::convert::Infallible;

// Shared flag bits of the first synched byte.
const INVISIBLE_BIT: i8 = 0x20;
const GLOWING_BIT: i8 = 0x40;
const GLIDING_BIT: i8 = -0x80;

// Keys never kept from a load because the game writes them itself or vanilla drops them.
const NOT_KEPT: &[&str] = &[
    "id",
    "Pos",
    "Motion",
    "Rotation",
    "UUID",
    "Passengers",
    "Tags",
    "Team",
    "locator_bar_icon",
    "CustomName",
    "CustomNameVisible",
    "leash",
    "active_effects",
    "RaidId",
    "power",
    "potion_duration_scale",
];

// Compound keys whose inner entries the server does not model are kept one by one.
const MERGED: &[&str] = &["equipment", "drop_chances"];

fn doubles(v: [f64; 3]) -> Tag {
    Tag::List(v.iter().map(|&d| Tag::Double(d)).collect())
}

fn floats(v: [f32; 2]) -> Tag {
    Tag::List(v.iter().map(|&d| Tag::Float(d)).collect())
}

/// A saved number that is finite.
pub(crate) fn finite(t: &Tag) -> Option<f64> {
    t.as_f64().filter(|v| v.is_finite())
}

/// Same as finite for a field that holds a float.
pub(crate) fn finite32(t: &Tag) -> Option<f32> {
    t.as_f64().map(|v| v as f32).filter(|v| v.is_finite())
}

fn read_doubles<const N: usize>(tag: &Compound, key: &str) -> Option<[f64; N]> {
    let Tag::List(l) = tag.get(key)? else {
        return None;
    };
    let mut out = [0.0; N];
    if l.len() < N {
        return None;
    }
    for (o, t) in out.iter_mut().zip(l) {
        *o = t.as_f64()?;
    }
    Some(out)
}

fn flag(tag: &Compound, key: &str) -> Option<bool> {
    tag.get(key).and_then(Tag::as_i64).map(|v| v != 0)
}

fn int(tag: &Compound, key: &str) -> Option<i32> {
    tag.get(key).and_then(Tag::as_i64).map(|v| v as i32)
}

fn float(tag: &Compound, key: &str) -> Option<f32> {
    finite32(tag.get(key)?)
}

fn block_pos(tag: &Compound, key: &str) -> Option<BlockPos> {
    match tag.get(key)? {
        Tag::IntArray(a) if a.len() == 3 => Some(BlockPos {
            x: a[0],
            y: a[1],
            z: a[2],
        }),
        _ => None,
    }
}

fn pos_tag(p: &BlockPos) -> Tag {
    Tag::IntArray(vec![p.x, p.y, p.z])
}

/// Key of the owner uuid in the saved data of a kind.
pub fn owner_key(kind: &str) -> &'static str {
    if kind == "minecraft:tnt" {
        "owner"
    } else {
        "Owner"
    }
}

/// Position of a saved entity. None when it is no real place.
pub fn entity_pos(tag: &Compound) -> Option<Vec3> {
    read_doubles::<3>(tag, "Pos")
        .filter(|p| p.iter().all(|n| n.is_finite()))
        .map(Vec3::from_array)
}

/// Saved form of a non player entity.
pub fn entity_to_nbt<P>(entity: &Entity<P>) -> Option<Compound> {
    // A plugin may keep an entity out of the save.
    if !entity.persists() {
        return None;
    }
    let tag = save_core(entity)?;
    Some(finish(entity, tag))
}

/// Data of a non player entity that may never be saved.
pub fn entity_state_nbt<P>(entity: &Entity<P>) -> Compound {
    let mut tag = Compound::new();
    // A kind that is never saved still has the shared fields.
    let _ = save_kind(entity, &mut tag);
    save_shared(entity, &mut tag);
    finish(entity, tag)
}

// Adds the kept fields and the ones every save has.
fn finish<P>(entity: &Entity<P>, mut tag: Compound) -> Compound {
    if let Some(rest) = &entity.nbt_rest {
        merge_rest(&mut tag, rest);
    }
    defaults(entity, &mut tag);
    tag
}

// Adds the kept fields under the ones the server wrote.
fn merge_rest(tag: &mut Compound, rest: &Compound) {
    for (k, v) in rest {
        match (tag.get_mut(k), v) {
            (Some(Tag::Compound(mine)), Tag::Compound(kept)) if MERGED.contains(&k.as_str()) => {
                for (ik, iv) in kept {
                    mine.entry(ik.clone()).or_insert_with(|| iv.clone());
                }
            }
            (Some(_), _) => {}
            (None, v) => {
                tag.insert(k.clone(), v.clone());
            }
        }
    }
}

// Saved fields of a load that the server did not write itself.
fn rest_of<P>(e: &Entity<P>, tag: &Compound) -> Option<Box<Compound>> {
    let core = save_core(e).unwrap_or_default();
    let mut rest = Compound::new();
    for (k, v) in tag {
        if NOT_KEPT.contains(&k.as_str()) {
            continue;
        }
        match (core.get(k), v) {
            (Some(Tag::Compound(mine)), Tag::Compound(loaded)) if MERGED.contains(&k.as_str()) => {
                let left: Compound = loaded
                    .iter()
                    .filter(|(ik, _)| !mine.contains_key(*ik))
                    .map(|(ik, iv)| (ik.clone(), iv.clone()))
                    .collect();
                if !left.is_empty() {
                    rest.insert(k.clone(), Tag::Compound(left));
                }
            }
            (Some(_), _) => {}
            (None, v) => {
                rest.insert(k.clone(), v.clone());
            }
        }
    }
    (!rest.is_empty()).then(|| Box::new(rest))
}

// Vanilla fields every save has.
fn defaults<P>(e: &Entity<P>, tag: &mut Compound) {
    tag.entry("Fire".into()).or_insert(Tag::Short(0));
    tag.entry("Air".into()).or_insert(Tag::Short(300));
    tag.entry("Invulnerable".into()).or_insert(Tag::from(false));
    tag.entry("PortalCooldown".into()).or_insert(Tag::Int(0));
    let living = e.kind.is_living();
    if living {
        tag.entry("HurtTime".into()).or_insert(Tag::Short(0));
        tag.entry("DeathTime".into()).or_insert(Tag::Short(0));
        tag.entry("AbsorptionAmount".into())
            .or_insert(Tag::Float(0.0));
        tag.entry("Brain".into()).or_insert_with(|| {
            let mut b = Compound::new();
            b.insert("memories".into(), Tag::Compound(Compound::new()));
            Tag::Compound(b)
        });
    }
    if let Some(m) = e.mob() {
        m.save_defaults(e.kind, tag);
    } else if living {
        tag.entry("Health".into()).or_insert(Tag::Float(20.0));
    }
    if is_projectile(e)
        && let Some(t) = e.thing()
    {
        tag.entry("HasBeenShot".into())
            .or_insert(Tag::from(t.api.shot));
        if t.left_owner() {
            tag.entry("LeftOwner".into()).or_insert(Tag::from(true));
        }
    }
}

// Projectiles carry an owner and the shot flag.
fn is_projectile<P>(e: &Entity<P>) -> bool {
    match e.thing().map(|t| &t.kind) {
        Some(ThingKind::Arrow { .. } | ThingKind::Thrown(_) | ThingKind::Fireball { .. }) => true,
        Some(ThingKind::Ext(x)) => match &**x {
            crate::Ext::Potion(_) | crate::Ext::Firework(_) => true,
            crate::Ext::Missile(m) => m.is_projectile(),
            _ => false,
        },
        _ => false,
    }
}

// The fields this server models.
fn save_core<P>(entity: &Entity<P>) -> Option<Compound> {
    if entity.removed || entity.dead || !entity.is_alive() {
        return None;
    }
    let mut tag = Compound::new();
    save_kind(entity, &mut tag)?;
    save_shared(entity, &mut tag);
    Some(tag)
}

// The fields of every entity.
fn save_shared<P>(entity: &Entity<P>, tag: &mut Compound) {
    if let Some(u) = entity.thing().and_then(|t| t.owner_uuid) {
        tag.insert(owner_key(entity.kind.name).into(), uuid_tag(&u));
    }
    tag.insert("id".into(), Tag::from(entity.kind.name));
    tag.insert(
        "Pos".into(),
        doubles([entity.pos.x, entity.pos.y, entity.pos.z]),
    );
    tag.insert(
        "Motion".into(),
        doubles([entity.vel.x, entity.vel.y, entity.vel.z]),
    );
    tag.insert("Rotation".into(), floats([entity.yaw, entity.pitch]));
    tag.insert("UUID".into(), uuid_tag(&entity.uuid));
    tag.insert("fall_distance".into(), Tag::Double(entity.fall_distance));
    tag.insert("OnGround".into(), Tag::from(entity.on_ground));
    entity.birth.save(tag, entity.dim);
    crate::birth::save_lived(tag, entity.lived());
    // Paper reads some fields only next to this.
    tag.insert("Bukkit.updateLevel".into(), Tag::Int(2));
    if entity.mob().is_some() {
        tag.insert("Bukkit.Aware".into(), Tag::from(entity.plugin_aware()));
    }
    if let Some(state) = entity.plugin_state() {
        state.save(tag);
    }
    if entity.burn > 0 {
        tag.insert("Fire".into(), Tag::Short(entity.burn as i16));
    }
    if let Some(MetaValue::Int(a)) = entity.meta.get(base::DATA_AIR_SUPPLY_ID.index) {
        tag.insert("Air".into(), Tag::Short(*a as i16));
    }
    match entity.leash_save {
        Some(crate::LeashSave::Uuid(u)) => {
            let mut c = Compound::new();
            c.insert("UUID".into(), uuid_tag(&u));
            tag.insert("leash".into(), Tag::Compound(c));
        }
        Some(crate::LeashSave::Knot(p)) => {
            tag.insert("leash".into(), Tag::IntArray(p.to_vec()));
        }
        None => {}
    }
    let meta_flag = |slot: u8| matches!(entity.meta.get(slot), Some(MetaValue::Boolean(true)));
    // Things keep the server gravity choice to themselves.
    let no_gravity = meta_flag(base::DATA_NO_GRAVITY.index)
        || (entity.no_gravity && !matches!(entity.body, Body::Thing(_)));
    if no_gravity {
        tag.insert("NoGravity".into(), Tag::from(true));
    }
    if meta_flag(base::DATA_SILENT.index) {
        tag.insert("Silent".into(), Tag::from(true));
    }
    if entity.kind.is_living() {
        let shared = entity.meta.get(base::DATA_SHARED_FLAGS_ID.index);
        let glides = matches!(shared, Some(MetaValue::Byte(b)) if b & GLIDING_BIT != 0);
        tag.insert("FallFlying".into(), Tag::from(glides));
    }
    if let Some(MetaValue::Int(t)) = entity.meta.get(base::DATA_TICKS_FROZEN.index)
        && *t > 0
    {
        tag.insert("TicksFrozen".into(), Tag::Int(*t));
    }
    if let Some(MetaValue::OptionalComponent(Some(name))) =
        entity.meta.get(base::DATA_CUSTOM_NAME.index)
    {
        tag.insert("CustomName".into(), name.to_nbt());
    }
    if meta_flag(base::DATA_CUSTOM_NAME_VISIBLE.index) {
        tag.insert("CustomNameVisible".into(), Tag::from(true));
    }
}

// Kind specific fields.
fn save_kind<P>(e: &Entity<P>, tag: &mut Compound) -> Option<()> {
    match &e.body {
        Body::Player(_) => return None,
        Body::Item(i) => {
            tag.insert("Item".into(), Tag::Compound(item_to_nbt(&i.stack)));
            tag.insert("Age".into(), Tag::Short(i.age as i16));
            tag.insert("PickupDelay".into(), Tag::Short(i.pickup_delay as i16));
            tag.insert("Health".into(), Tag::Short(i.health as i16));
            if let Some(o) = &i.owner {
                tag.insert("Owner".into(), uuid_tag(o));
            }
            if let Some(t) = &i.thrower {
                tag.insert("Thrower".into(), uuid_tag(t));
            }
        }
        Body::Orb(o) => {
            tag.insert("Value".into(), Tag::Short(o.value as i16));
            tag.insert("Count".into(), Tag::Int(o.count));
            tag.insert("Age".into(), Tag::Short(o.age as i16));
            tag.insert("Health".into(), Tag::Short(o.health as i16));
            o.origin.save(tag);
        }
        Body::Mob(_) => e.save_mob(tag),
        Body::Falling(f) => f.save(tag),
        Body::Thing(t) => match &t.kind {
            ThingKind::Tnt { fuse, power } => {
                tag.insert("fuse".into(), Tag::Short(*fuse as i16));
                let state = match e.meta.get(primed_tnt::DATA_BLOCK_STATE_ID.index) {
                    Some(MetaValue::BlockState(s)) => u32::try_from(*s).ok(),
                    _ => magnetite_data::blocks::default_state("minecraft:tnt"),
                };
                if let Some(s) = state {
                    tag.insert("block_state".into(), crate::falling::state_tag(s));
                }
                if *power != 4.0 {
                    tag.insert("explosion_power".into(), Tag::Float(*power));
                }
            }
            ThingKind::Arrow { .. } => save_arrow(e, tag),
            ThingKind::Thrown(what) => {
                let item = crate::thing::thrown_item(e, *what);
                tag.insert("Item".into(), Tag::Compound(item_to_nbt(&item)));
            }
            ThingKind::Fireball {
                power,
                skull,
                accel,
                ..
            } => {
                tag.insert("acceleration_power".into(), Tag::Double(*accel));
                match e.kind.name {
                    "minecraft:fireball" | "minecraft:small_fireball" => {
                        let item = item_to_nbt(&e.fireball_item());
                        tag.insert("Item".into(), Tag::Compound(item));
                    }
                    _ => {}
                }
                if e.kind.name == "minecraft:fireball" {
                    tag.insert("ExplosionPower".into(), Tag::Byte(*power as i8));
                }
                if *skull {
                    let dangerous = matches!(
                        e.meta.get(wither_skull::DATA_DANGEROUS.index),
                        Some(MetaValue::Boolean(true))
                    );
                    tag.insert("dangerous".into(), Tag::from(dangerous));
                }
            }
            ThingKind::Static if e.kind.name == "minecraft:armor_stand" => save_stand(e, tag),
            ThingKind::Static => e.save_display(tag),
            ThingKind::Crystal => {
                let bottom = !matches!(
                    e.meta.get(end_crystal::DATA_SHOW_BOTTOM.index),
                    Some(MetaValue::Boolean(false))
                );
                tag.insert("ShowBottom".into(), Tag::from(bottom));
                if let Some(MetaValue::OptionalBlockPos(Some(p))) =
                    e.meta.get(end_crystal::DATA_BEAM_TARGET.index)
                {
                    tag.insert("beam_target".into(), pos_tag(p));
                }
            }
            ThingKind::Ext(x) if matches!(**x, crate::Ext::Stand(_)) => save_stand(e, tag),
            ThingKind::Ext(x) => {
                if !crate::ext::save(x, e.thing().map_or(0, |t| t.age), tag) {
                    return None;
                }
                e.save_cart_display(tag);
            }
            // Lightning and fishing bobbers are never saved.
            ThingKind::Lightning | ThingKind::Bobber(_) => return None,
        },
    }
    Some(())
}

// Arrow, spectral arrow and trident fields.
fn save_arrow<P>(e: &Entity<P>, tag: &mut Compound) {
    let Some(ThingKind::Arrow {
        in_ground,
        base_damage,
        crit,
        pickup,
        shake,
        life,
        trident,
        pierce,
        dealt,
        weapon,
        ..
    }) = e.thing().map(|t| &t.kind)
    else {
        return;
    };
    tag.insert("life".into(), Tag::Short(*life as i16));
    tag.insert("shake".into(), Tag::Byte(*shake as i8));
    tag.insert("inGround".into(), Tag::from(*in_ground));
    let p = match pickup {
        Pickup::No => 0,
        Pickup::Yes => 1,
        Pickup::CreativeOnly => 2,
    };
    tag.insert("pickup".into(), Tag::Byte(p));
    tag.insert("damage".into(), Tag::Double(*base_damage));
    tag.insert("crit".into(), Tag::from(*crit));
    tag.insert("PierceLevel".into(), Tag::Byte(*pierce as i8));
    let Some(t) = e.thing() else {
        return;
    };
    tag.insert(
        "SoundEvent".into(),
        Tag::from(t.hit_sound_of(e.kind.name).as_str()),
    );
    let item = t.arrow_item(e.kind.name);
    tag.insert("item".into(), Tag::Compound(item_to_nbt(&item)));
    if !*trident && let Some(w) = weapon.as_deref() {
        tag.insert("weapon".into(), Tag::Compound(item_to_nbt(w)));
    }
    if e.kind.name == "minecraft:spectral_arrow" {
        tag.insert("Duration".into(), Tag::Int(t.api.glow_ticks.unwrap_or(200)));
    }
    if *trident {
        tag.insert("DealtDamage".into(), Tag::from(*dealt));
    }
}

/// Entity of a type from saved data at a position.
pub fn entity_from_nbt(
    kind: &str,
    pos: Vec3,
    tag: &Compound,
    id: i32,
) -> Option<Entity<Infallible>> {
    let mut e = load_kind(kind, pos, tag, id)?;
    apply_common(&mut e, tag);
    e.nbt_rest = rest_of(&e, tag);
    if e.mob().is_some() && flag(tag, "Bukkit.Aware") == Some(false) {
        e.set_plugin_aware(false);
    }
    Some(e)
}

/// Entity from a saved compound that names its own type and position.
pub fn entity_from_tag(tag: &Compound, id: i32) -> Option<Entity<Infallible>> {
    let kind = tag.get("id")?.as_str()?;
    entity_from_nbt(kind, entity_pos(tag)?, tag, id)
}

// Builds the entity of a kind with its own fields.
fn load_kind(kind: &str, pos: Vec3, tag: &Compound, id: i32) -> Option<Entity<Infallible>> {
    match kind {
        "minecraft:item" => {
            let stack = item_from_nbt(tag.get("Item")?.as_compound()?)?;
            let mut e = new_item(id, pos, stack, Some(Vec3::ZERO), 10, entity_rng());
            if let Body::Item(ItemData {
                age,
                pickup_delay,
                health,
                owner,
                thrower,
                ..
            }) = &mut e.body
            {
                *thrower = tag.get("Thrower").and_then(uuid_from_tag);
                *age = int(tag, "Age").unwrap_or(0);
                *pickup_delay = int(tag, "PickupDelay").unwrap_or(0);
                *health = int(tag, "Health").unwrap_or(5);
                *owner = tag.get("Owner").and_then(uuid_from_tag);
            }
            Some(e)
        }
        "minecraft:experience_orb" => {
            let value = int(tag, "Value").unwrap_or(0).max(0);
            let mut e = new_orb(id, pos, Vec3::ZERO, value, entity_rng());
            if let Body::Orb(o) = &mut e.body {
                o.count = int(tag, "Count").unwrap_or(1).max(1);
                o.age = int(tag, "Age").unwrap_or(0);
                o.health = int(tag, "Health").unwrap_or(5);
                o.origin = crate::OrbOrigin::load(tag);
            }
            Some(e)
        }
        "minecraft:snowball"
        | "minecraft:egg"
        | "minecraft:ender_pearl"
        | "minecraft:experience_bottle"
        | "minecraft:ice_ball" => {
            let what = Throwable::of_entity(kind)?;
            let mut e = throw_item(id, what, pos, 0.0, 0.0, 0.0, None, false, entity_rng());
            if let Some(item) = tag
                .get("Item")
                .and_then(Tag::as_compound)
                .and_then(item_from_nbt)
            {
                crate::thing::set_thrown_item(&mut e, &item);
            }
            Some(e)
        }
        "minecraft:fireball"
        | "minecraft:small_fireball"
        | "minecraft:wither_skull"
        | "minecraft:dragon_fireball" => {
            let [x, y, z] = read_doubles::<3>(tag, "Motion")
                .filter(|v| v.iter().any(|c| *c != 0.0) && v.iter().all(|c| c.is_finite()))
                .unwrap_or([0.0, 0.0, 1.0]);
            let mut e = new_fireball(id, kind, pos, Vec3::new(x, y, z), None, false, entity_rng());
            if let Some(p) = int(tag, "ExplosionPower")
                && let Some(ThingKind::Fireball { power, .. }) = e.thing_mut().map(|t| &mut t.kind)
            {
                *power = f32::from(p as i8);
            }
            if let Some(a) = acceleration(tag)
                && let Some(ThingKind::Fireball { accel, .. }) = e.thing_mut().map(|t| &mut t.kind)
            {
                *accel = a;
            }
            if flag(tag, "dangerous") == Some(true) {
                e.meta
                    .init(wither_skull::DATA_DANGEROUS.index, MetaValue::Boolean(true));
            }
            if matches!(kind, "minecraft:fireball" | "minecraft:small_fireball")
                && let Some(item) = tag
                    .get("Item")
                    .and_then(Tag::as_compound)
                    .and_then(item_from_nbt)
                    .filter(|s| !s.is_empty())
            {
                e.set_slot_item(0, item, &mut Vec::new());
            }
            Some(e)
        }
        "minecraft:falling_block" => crate::falling::from_nbt(id, pos, tag, entity_rng()),
        "minecraft:tnt" => {
            let mut e = new_tnt(
                id,
                pos,
                int(tag, "fuse").unwrap_or(80),
                None,
                false,
                entity_rng(),
            );
            if let Some(p) = float(tag, "explosion_power")
                && let Some(ThingKind::Tnt { power, .. }) = e.thing_mut().map(|t| &mut t.kind)
            {
                *power = p.clamp(0.0, 128.0);
            }
            if let Some(s) = tag
                .get("block_state")
                .and_then(crate::falling::state_from_tag)
                .filter(|s| magnetite_data::blocks::default_state("minecraft:tnt") != Some(*s))
            {
                e.meta.init(
                    primed_tnt::DATA_BLOCK_STATE_ID.index,
                    MetaValue::BlockState(s as i32),
                );
            }
            Some(e)
        }
        _ => {
            if let Some(mut x) = crate::ext::load(kind, pos, tag, id) {
                x.load_cart_display(tag);
                return Some(x);
            }
            if let Some(mut a) = crate::thing::thing_from_nbt(kind, pos, tag, id) {
                match kind {
                    "minecraft:armor_stand" => load_stand(&mut a, tag),
                    "minecraft:block_display"
                    | "minecraft:item_display"
                    | "minecraft:text_display"
                    | "minecraft:interaction" => a.load_display(tag),
                    "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:trident" => {
                        load_arrow(&mut a, tag)
                    }
                    "minecraft:end_crystal" => {
                        if flag(tag, "ShowBottom") == Some(false) {
                            a.meta.init(
                                end_crystal::DATA_SHOW_BOTTOM.index,
                                MetaValue::Boolean(false),
                            );
                        }
                        if let Some(p) = block_pos(tag, "beam_target") {
                            a.meta.init(
                                end_crystal::DATA_BEAM_TARGET.index,
                                MetaValue::OptionalBlockPos(Some(p)),
                            );
                        }
                    }
                    _ => {}
                }
                return Some(a);
            }
            let info = entities::by_name(kind)?;
            let mut e = new_mob(id, info, pos, entity_rng())?;
            e.load_mob(tag);
            Some(e)
        }
    }
}

/// Speed a fireball or wind charge gains each tick.
pub(crate) fn acceleration(tag: &Compound) -> Option<f64> {
    const MOST: f64 = 10.0;
    let saved = tag.get("acceleration_power").and_then(finite)?;
    Some(saved.clamp(-MOST, MOST))
}

// Arrow fields beyond the pickup rule and the crit flag.
fn load_arrow(e: &mut Entity<Infallible>, tag: &Compound) {
    let Some(ThingKind::Arrow {
        life,
        shake,
        trident,
        pierce,
        dealt,
        weapon,
        killed,
        ..
    }) = e.thing_mut().map(|t| &mut t.kind)
    else {
        return;
    };
    *life = int(tag, "life").unwrap_or(0);
    *shake = int(tag, "shake").unwrap_or(0);
    *pierce = int(tag, "PierceLevel").unwrap_or(0);
    if *pierce > 0 {
        *killed = Some(Vec::new());
    }
    *dealt = flag(tag, "DealtDamage") == Some(true);
    let item = tag
        .get("item")
        .and_then(Tag::as_compound)
        .and_then(item_from_nbt);
    let fired = tag
        .get("weapon")
        .and_then(Tag::as_compound)
        .and_then(item_from_nbt);
    let pickup_item = if *trident { None } else { item.clone() };
    *weapon = if *trident { item } else { fired }.map(Box::new);
    let sound = tag
        .get("SoundEvent")
        .and_then(Tag::as_str)
        .map(str::to_owned);
    let glow = int(tag, "Duration");
    let spectral = e.kind.name == "minecraft:spectral_arrow";
    if let Some(t) = e.thing_mut() {
        t.api.item = pickup_item;
        t.api.hit_sound = sound;
        t.api.glow_ticks = glow.filter(|_| spectral);
    }
    e.read_trident();
}

const STAND_FLAGS: u8 = 15;
const STAND_SLOTS: [&str; 6] = ["mainhand", "offhand", "feet", "legs", "chest", "head"];
const STAND_POSES: [(&str, u8); 6] = [
    ("Head", 16),
    ("Body", 17),
    ("LeftArm", 18),
    ("RightArm", 19),
    ("LeftLeg", 20),
    ("RightLeg", 21),
];

// Flags, pose, locks and equipment of an armor stand.
fn save_stand<P>(e: &Entity<P>, tag: &mut Compound) {
    let flags = match e.meta.get(STAND_FLAGS) {
        Some(MetaValue::Byte(b)) => *b as u8,
        _ => 0,
    };
    for (k, bit) in [("Small", 1), ("ShowArms", 4), ("NoBasePlate", 8)] {
        tag.insert(k.into(), Tag::from(flags & bit != 0));
    }
    if flags & 16 != 0 {
        tag.insert("Marker".into(), Tag::from(true));
    }
    let invisible = matches!(e.meta.get(0), Some(MetaValue::Byte(b)) if *b & INVISIBLE_BIT != 0);
    tag.insert("Invisible".into(), Tag::from(invisible));
    tag.insert("DisabledSlots".into(), Tag::Int(e.stand_disabled()));
    e.save_mob_attrs(tag);
    if let (Some(health), Some(fire)) = (e.stand_health(), e.stand_fire()) {
        tag.insert("Health".into(), Tag::Float(health));
        tag.insert("Fire".into(), Tag::Short(fire.clamp(-32768, 32767) as i16));
    }
    let mut equipment = Compound::new();
    for (slot, stack) in e.stand_slots(false) {
        equipment.insert(
            STAND_SLOTS[slot as usize].into(),
            Tag::Compound(item_to_nbt(&stack)),
        );
    }
    if !equipment.is_empty() {
        tag.insert("equipment".into(), Tag::Compound(equipment));
    }
    let mut pose = Compound::new();
    for (k, index) in STAND_POSES {
        if let Some(MetaValue::Rotations(x, y, z)) = e.meta.get(index) {
            pose.insert(
                k.into(),
                Tag::List(vec![Tag::Float(*x), Tag::Float(*y), Tag::Float(*z)]),
            );
        }
    }
    tag.insert("Pose".into(), Tag::Compound(pose));
}

fn load_stand(e: &mut Entity<Infallible>, tag: &Compound) {
    let mut flags = 0u8;
    for (k, bit) in [
        ("Small", 1),
        ("ShowArms", 4),
        ("NoBasePlate", 8),
        ("Marker", 16),
    ] {
        if flag(tag, k) == Some(true) {
            flags |= bit;
        }
    }
    e.meta.init(STAND_FLAGS, MetaValue::Byte(flags as i8));
    let mut items: [ItemStack; 6] = Default::default();
    if let Some(Tag::Compound(eq)) = tag.get("equipment") {
        for (i, k) in STAND_SLOTS.iter().enumerate() {
            if let Some(c) = eq.get(*k).and_then(Tag::as_compound)
                && let Some(s) = item_from_nbt(c)
            {
                items[i] = s;
            }
        }
    }
    e.stand_load(items, int(tag, "DisabledSlots").unwrap_or(0));
    e.load_mob_attrs(tag);
    let fire = int(tag, "Fire").unwrap_or(0);
    e.stand_load_life(float(tag, "Health").unwrap_or(20.0), fire);
    if fire > 0 {
        set_shared(e, 1, true);
    }
    if flag(tag, "Invisible") == Some(true) {
        set_shared(e, INVISIBLE_BIT, true);
    }
    if let Some(Tag::Compound(pose)) = tag.get("Pose") {
        for (k, index) in STAND_POSES {
            if let Some([x, y, z]) = read_doubles::<3>(pose, k) {
                e.meta
                    .init(index, MetaValue::Rotations(x as f32, y as f32, z as f32));
            }
        }
    }
}

// Sets a bit of the shared flags without marking it dirty.
fn set_shared(e: &mut Entity<Infallible>, bit: i8, on: bool) {
    let cur = match e.meta.get(base::DATA_SHARED_FLAGS_ID.index) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    };
    let v = if on { cur | bit } else { cur & !bit };
    e.meta
        .init(base::DATA_SHARED_FLAGS_ID.index, MetaValue::Byte(v));
}

// Fields every entity saves.
fn apply_common(e: &mut Entity<Infallible>, tag: &Compound) {
    let [x, y, z] = read_doubles::<3>(tag, "Motion").unwrap_or_default();
    // Vanilla drops a motion over ten blocks per tick on each axis.
    let c = |v: f64| if v.abs() <= 10.0 { v } else { 0.0 };
    e.vel = Vec3::new(c(x), c(y), c(z));
    let [yaw, pitch] = read_doubles::<2>(tag, "Rotation")
        .map(|r| r.map(|n| n as f32))
        .filter(|r| r.iter().all(|n| n.is_finite()))
        .unwrap_or_default();
    e.yaw = yaw;
    e.pitch = pitch;
    e.head_yaw = e.yaw;
    e.body_yaw = e.yaw;
    if let Some(u) = tag.get("UUID").and_then(uuid_from_tag) {
        e.uuid = u;
    }
    if let Some(f) = tag.get("fall_distance").and_then(finite) {
        e.fall_distance = f;
    }
    e.leash_save = match tag.get("leash") {
        Some(Tag::Compound(c)) => c
            .get("UUID")
            .and_then(uuid_from_tag)
            .map(crate::LeashSave::Uuid),
        Some(Tag::IntArray(a)) if a.len() == 3 => Some(crate::LeashSave::Knot([a[0], a[1], a[2]])),
        _ => None,
    };
    e.on_ground = flag(tag, "OnGround").unwrap_or(false);
    e.birth = crate::birth::Birth::load(tag);
    e.load_plugin_state(tag);
    if let Some(t) = int(tag, "Fire").filter(|t| *t > 0) {
        e.set_burn(t);
    }
    let owner = tag.get(owner_key(e.kind.name)).and_then(uuid_from_tag);
    if let Some(t) = e.thing_mut() {
        t.owner_uuid = owner;
        t.api.shot = flag(tag, "HasBeenShot") == Some(true);
        t.api.left_owner = flag(tag, "LeftOwner") == Some(true);
    }
    let no_gravity = flag(tag, "NoGravity").unwrap_or(false);
    // Things that never fall keep that.
    if matches!(e.body, Body::Thing(_)) {
        e.no_gravity |= no_gravity;
    } else {
        e.no_gravity = no_gravity;
    }
    if no_gravity {
        e.meta
            .init(base::DATA_NO_GRAVITY.index, MetaValue::Boolean(true));
    }
    if flag(tag, "Silent") == Some(true) {
        e.meta
            .init(base::DATA_SILENT.index, MetaValue::Boolean(true));
    }
    if let Some(t) = int(tag, "TicksFrozen").filter(|t| *t > 0) {
        e.meta
            .init(base::DATA_TICKS_FROZEN.index, MetaValue::Int(t));
    }
    if let Some(a) = int(tag, "Air").filter(|a| *a != 300) {
        e.meta
            .init(base::DATA_AIR_SUPPLY_ID.index, MetaValue::Int(a));
    }
    if flag(tag, "Glowing") == Some(true) {
        set_shared(e, GLOWING_BIT, true);
    }
    if e.kind.is_living() && flag(tag, "FallFlying") == Some(true) {
        set_shared(e, GLIDING_BIT, true);
    }
    if let Some(name) = tag.get("CustomName") {
        e.meta.init(
            base::DATA_CUSTOM_NAME.index,
            MetaValue::OptionalComponent(Some(text_from_tag(name))),
        );
    }
    if flag(tag, "CustomNameVisible") == Some(true) {
        e.meta.init(
            base::DATA_CUSTOM_NAME_VISIBLE.index,
            MetaValue::Boolean(true),
        );
    }
    e.start_way();
}

#[cfg(test)]
#[path = "saved_number_tests.rs"]
mod number_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::registries::ITEM;

    fn stack_of(name: &str) -> ItemStack {
        let id = ITEM.id(name).unwrap_or(0);
        ItemStack::new(id as i32, 1)
    }

    #[test]
    fn item_roundtrip() {
        let stack = ItemStack::new(ITEM.id("minecraft:apple").unwrap() as i32, 5);
        let mut e = new_item(
            3,
            Vec3::new(1.5, 70.0, -2.5),
            stack.clone(),
            Some(Vec3::new(0.1, 0.0, 0.2)),
            7,
            entity_rng(),
        );
        e.yaw = 33.0;
        let tag = entity_to_nbt(&e).unwrap();
        assert_eq!(tag.get("id"), Some(&Tag::from("minecraft:item")));
        let back = entity_from_tag(&tag, 9).unwrap();
        assert_eq!(back.id, 9);
        assert_eq!(back.pos, e.pos);
        assert_eq!(back.vel, e.vel);
        assert_eq!(back.yaw, 33.0);
        assert_eq!(back.uuid, e.uuid);
        let i = back.item().unwrap();
        assert_eq!((i.stack.clone(), i.pickup_delay), (stack, 7));
    }

    #[test]
    fn tnt_and_orb_roundtrip() {
        let t = new_tnt(1, Vec3::new(0.0, 64.0, 0.0), 33, None, false, entity_rng());
        let tag = entity_to_nbt(&t).unwrap();
        assert!(tag.get("block_state").is_some());
        let back = entity_from_tag(&tag, 2).unwrap();
        match &back.body {
            Body::Thing(th) => assert!(matches!(th.kind, ThingKind::Tnt { fuse: 33, .. })),
            _ => panic!("not tnt"),
        }
        let o = new_orb(1, Vec3::new(5.0, 60.0, 5.0), Vec3::ZERO, 17, entity_rng());
        let back = entity_from_tag(&entity_to_nbt(&o).unwrap(), 3).unwrap();
        assert_eq!(back.orb().unwrap().value, 17);
    }

    // Fields the server does not model come back unchanged.
    #[test]
    fn unknown_fields_survive_a_roundtrip() {
        let mut tag = Compound::new();
        tag.insert("id".into(), Tag::from("minecraft:cow"));
        tag.insert("Pos".into(), doubles([0.5, 64.0, 0.5]));
        tag.insert("Health".into(), Tag::Float(7.0));
        tag.insert("Glowing".into(), Tag::from(true));
        tag.insert("Silent".into(), Tag::from(true));
        let mut data = Compound::new();
        data.insert("k".into(), Tag::Int(4));
        tag.insert("data".into(), Tag::Compound(data.clone()));
        let mut brain = Compound::new();
        let mut mem = Compound::new();
        mem.insert("minecraft:home".into(), Tag::Int(1));
        brain.insert("memories".into(), Tag::Compound(mem));
        tag.insert("Brain".into(), Tag::Compound(brain.clone()));
        let mut eq = Compound::new();
        let saddle = item_to_nbt(&stack_of("minecraft:saddle"));
        eq.insert("saddle".into(), Tag::Compound(saddle.clone()));
        tag.insert("equipment".into(), Tag::Compound(eq));
        tag.insert("Tags".into(), Tag::List(vec![Tag::from("x")]));
        let e = entity_from_tag(&tag, 1).unwrap();
        assert_eq!(e.mob().unwrap().health, 7.0);
        let out = entity_to_nbt(&e).unwrap();
        assert_eq!(out.get("data"), Some(&Tag::Compound(data)));
        assert_eq!(out.get("Brain"), Some(&Tag::Compound(brain)));
        assert_eq!(out.get("Glowing"), Some(&Tag::from(true)));
        assert_eq!(out.get("Silent"), Some(&Tag::from(true)));
        assert_eq!(out.get("Health"), Some(&Tag::Float(7.0)));
        assert!(out.get("Tags").is_none(), "tags belong to the game");
        let eq = out.get("equipment").and_then(Tag::as_compound).unwrap();
        assert_eq!(eq.get("saddle"), Some(&Tag::Compound(saddle)));
    }

    #[test]
    fn choices_of_plugins_outlive_a_restart() {
        let mut zombie = parse(&[], "minecraft:zombie");
        let plain = entity_to_nbt(&zombie).unwrap();
        for key in [
            "Paper.FireOverride",
            "Paper.FrictionState",
            "Bukkit.invisible",
        ] {
            assert!(!plain.contains_key(key), "{key} is only saved once set");
        }
        let state = zombie.plugin_state_mut();
        state.visual_fire = 0;
        state.friction = 0;
        state.freeze_locked = true;
        state.invisible = true;
        zombie.mob_mut().unwrap().x.sun_sensitive = Some(false);
        let tag = entity_to_nbt(&zombie).unwrap();
        assert_eq!(tag.get("Paper.FireOverride"), Some(&Tag::from("FALSE")));
        let back = entity_from_tag(&tag, 2).unwrap();
        let state = back.plugin_state().expect("state");
        assert_eq!((state.visual_fire, state.friction), (0, 0));
        assert!(state.freeze_locked && state.invisible);
        assert_eq!(back.mob().unwrap().x.sun_sensitive, Some(false));
        let shown = back.meta.get(base::DATA_SHARED_FLAGS_ID.index);
        assert_eq!(shown, Some(&MetaValue::Byte(32)), "still invisible");
        assert!(!back.burns_in_daylight());
        assert!(back.discards_friction());
    }

    #[test]
    fn flags_of_plugins_survive_a_save() {
        let mut zombie = parse(&[], "minecraft:zombie");
        zombie.set_plugin_aware(false);
        zombie.set_shared_flag(7, true);
        let shown = base::DATA_CUSTOM_NAME_VISIBLE.index;
        zombie.meta.set(shown, MetaValue::Boolean(true));
        let tag = entity_to_nbt(&zombie).unwrap();
        assert_eq!(tag.get("Bukkit.Aware"), Some(&Tag::from(false)));
        assert_eq!(tag.get("FallFlying"), Some(&Tag::from(true)));
        let back = entity_from_tag(&tag, 2).unwrap();
        assert!(!back.plugin_aware());
        assert_eq!(back.meta.get(shown), Some(&MetaValue::Boolean(true)));
        let shared = back.meta.get(base::DATA_SHARED_FLAGS_ID.index);
        assert_eq!(shared, Some(&MetaValue::Byte(GLIDING_BIT)));
        let plain = entity_to_nbt(&parse(&[], "minecraft:zombie")).unwrap();
        assert_eq!(plain.get("Bukkit.Aware"), Some(&Tag::from(true)));
        assert!(!plain.contains_key("CustomNameVisible"));
    }

    #[test]
    fn a_tnt_keeps_the_block_it_looks_like() {
        let stone = magnetite_data::blocks::default_state("stone").expect("block");
        let mut e = new_tnt(1, Vec3::new(0.5, 70.0, 0.5), 30, None, false, entity_rng());
        let slot = primed_tnt::DATA_BLOCK_STATE_ID.index;
        let state = MetaValue::BlockState(stone as i32);
        e.meta.set(slot, state.clone());
        let back = entity_from_tag(&entity_to_nbt(&e).unwrap(), 2).unwrap();
        assert_eq!(back.meta.get(slot), Some(&state));
    }

    #[test]
    fn a_falling_block_remembers_that_it_never_expires() {
        let sand = magnetite_data::blocks::default_state("sand").expect("block");
        let mut e = crate::falling::new_falling(1, Vec3::new(0.5, 70.0, 0.5), sand, entity_rng());
        let expires = |e: &Entity<Infallible>| {
            let back = entity_from_tag(&entity_to_nbt(e).unwrap(), 2).unwrap();
            back.falling().expect("falling").auto_expire
        };
        assert!(expires(&e));
        let Body::Falling(f) = &mut e.body else {
            panic!("not falling");
        };
        f.auto_expire = false;
        assert!(!expires(&e));
    }

    #[test]
    fn an_entity_that_is_never_saved_still_has_data() {
        let knot = crate::new_knot(1, [4, 70, -2], entity_rng());
        assert!(entity_to_nbt(&knot).is_none());
        let data = entity_state_nbt(&knot);
        assert_eq!(data.get("id"), Some(&Tag::from("minecraft:leash_knot")));
        assert!(data.contains_key("Motion") && data.contains_key("Air"));
        let cow = parse(&[], "minecraft:cow");
        assert_eq!(Some(entity_state_nbt(&cow)), entity_to_nbt(&cow));
    }

    // Parses saved data written the way a summon command would give it.
    fn parse(pairs: &[(&str, Tag)], kind: &str) -> Entity<Infallible> {
        let mut tag = Compound::new();
        tag.insert("id".into(), Tag::from(kind));
        tag.insert("Pos".into(), doubles([0.5, 64.0, 0.5]));
        for (k, v) in pairs {
            tag.insert((*k).into(), v.clone());
        }
        entity_from_tag(&tag, 1).expect("loads")
    }

    #[test]
    fn mob_variants_owner_and_trades_roundtrip() {
        let owner = Tag::IntArray(vec![1, 2, 3, 4]);
        let wolf = parse(
            &[
                ("variant", Tag::from("minecraft:black")),
                ("CollarColor", Tag::Byte(3)),
                ("Owner", owner.clone()),
                ("Sitting", Tag::from(true)),
                ("Age", Tag::Int(-500)),
            ],
            "minecraft:wolf",
        );
        let out = entity_to_nbt(&wolf).unwrap();
        assert_eq!(out.get("variant"), Some(&Tag::from("minecraft:black")));
        assert_eq!(out.get("CollarColor"), Some(&Tag::Byte(3)));
        assert_eq!(out.get("Owner"), Some(&owner));
        assert_eq!(out.get("Sitting"), Some(&Tag::from(true)));
        assert_eq!(out.get("Age"), Some(&Tag::Int(-500)));
        let mut data = Compound::new();
        data.insert("type".into(), Tag::from("minecraft:desert"));
        data.insert("profession".into(), Tag::from("minecraft:farmer"));
        data.insert("level".into(), Tag::Int(2));
        let mut offer = Compound::new();
        offer.insert(
            "buy".into(),
            Tag::Compound(item_to_nbt(&stack_of("minecraft:wheat"))),
        );
        offer.insert(
            "sell".into(),
            Tag::Compound(item_to_nbt(&stack_of("minecraft:emerald"))),
        );
        offer.insert("uses".into(), Tag::Int(3));
        let mut offers = Compound::new();
        offers.insert("Recipes".into(), Tag::List(vec![Tag::Compound(offer)]));
        let villager = parse(
            &[
                ("VillagerData", Tag::Compound(data.clone())),
                ("Offers", Tag::Compound(offers)),
                ("Xp", Tag::Int(15)),
            ],
            "minecraft:villager",
        );
        let out = entity_to_nbt(&villager).unwrap();
        assert_eq!(out.get("VillagerData"), Some(&Tag::Compound(data)));
        assert_eq!(out.get("Xp"), Some(&Tag::Int(15)));
        let recipes = out
            .get("Offers")
            .and_then(Tag::as_compound)
            .and_then(|o| o.get("Recipes"));
        match recipes {
            Some(Tag::List(l)) => assert_eq!(
                l[0].as_compound().and_then(|c| c.get("uses")),
                Some(&Tag::Int(3))
            ),
            other => panic!("offers {other:?}"),
        }
        // An empty list is kept and a missing one stays missing.
        let none = Tag::Compound(Compound::new());
        let sold_out = parse(&[("Offers", none.clone())], "minecraft:villager");
        let out = entity_to_nbt(&sold_out).unwrap();
        assert_eq!(out.get("Offers"), Some(&none));
        let out = entity_to_nbt(&parse(&[], "minecraft:villager")).unwrap();
        assert_eq!(out.get("Offers"), None);
        let sheep = parse(&[("Color", Tag::Byte(5))], "minecraft:sheep");
        assert_eq!(
            sheep
                .meta
                .get(magnetite_data::entity_data::sheep::DATA_WOOL_ID.index),
            Some(&MetaValue::Byte(5))
        );
        let slime = parse(&[("Size", Tag::Int(3))], "minecraft:slime");
        assert_eq!(
            entity_to_nbt(&slime).unwrap().get("Size"),
            Some(&Tag::Int(3))
        );
        let mut slot = item_to_nbt(&stack_of("minecraft:dirt"));
        slot.insert("Slot".into(), Tag::Byte(1));
        let boat = parse(
            &[("Items", Tag::List(vec![Tag::Compound(slot)]))],
            "minecraft:oak_chest_boat",
        );
        let out = entity_to_nbt(&boat).expect("chest boats save");
        assert!(matches!(out.get("Items"), Some(Tag::List(l)) if l.len() == 1));
        let zombie = parse(&[("IsBaby", Tag::from(true))], "minecraft:zombie");
        let out = entity_to_nbt(&zombie).unwrap();
        assert_eq!(out.get("IsBaby"), Some(&Tag::from(true)));
        assert!(out.get("Age").is_none(), "zombies are not ageable");
    }

    #[test]
    fn arrows_and_fireballs_keep_their_fields() {
        let mut a = crate::shoot_arrow(
            1,
            "minecraft:arrow",
            Vec3::new(0.0, 70.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            2.0,
            0.0,
            None,
            false,
            Pickup::Yes,
            true,
            entity_rng(),
        );
        if let Some(ThingKind::Arrow { life, pierce, .. }) = a.thing_mut().map(|t| &mut t.kind) {
            *life = 40;
            *pierce = 2;
        }
        let new = entity_to_nbt(&a).unwrap();
        assert_eq!(new.get("HasBeenShot"), Some(&Tag::from(false)));
        assert_eq!(new.get("LeftOwner"), None);
        if let Some(t) = a.thing_mut() {
            t.api.shot = true;
            t.api.left_owner = true;
        }
        let tag = entity_to_nbt(&a).unwrap();
        assert_eq!(tag.get("HasBeenShot"), Some(&Tag::from(true)));
        assert_eq!(tag.get("LeftOwner"), Some(&Tag::from(true)));
        let back = entity_from_tag(&tag, 2).unwrap();
        assert!(back.thing().is_some_and(|t| t.api.shot && t.left_owner()));
        match back.thing().map(|t| &t.kind) {
            Some(ThingKind::Arrow {
                life, pierce, crit, ..
            }) => assert_eq!((*life, *pierce, *crit), (40, 2, true)),
            _ => panic!("not an arrow"),
        }
        let f = new_fireball(
            1,
            "minecraft:dragon_fireball",
            Vec3::new(0.0, 80.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            None,
            false,
            entity_rng(),
        );
        let back = entity_from_tag(&entity_to_nbt(&f).unwrap(), 3).unwrap();
        assert_eq!(back.kind.name, "minecraft:dragon_fireball");
        assert!(!entity_to_nbt(&back).unwrap().contains_key("NoGravity"));
    }

    #[test]
    fn numbers_that_are_none_do_not_come_back_from_a_save() {
        let list = |v: &[f64]| Tag::List(v.iter().map(|n| Tag::Double(*n)).collect());
        let mut tag = Compound::new();
        tag.insert("id".into(), Tag::from("minecraft:cow"));
        tag.insert("Pos".into(), list(&[1.0, f64::NAN, 2.0]));
        assert!(entity_from_tag(&tag, 1).is_none());
        tag.insert("Pos".into(), list(&[1.0, 64.0, 2.0]));
        tag.insert("Motion".into(), list(&[f64::NAN, 1.0, f64::INFINITY]));
        let turn = Tag::List(vec![Tag::Float(f32::NAN), Tag::Float(10.0)]);
        tag.insert("Rotation".into(), turn);
        let e = entity_from_tag(&tag, 1).expect("a cow");
        assert_eq!(e.vel.to_array(), [0.0, 1.0, 0.0]);
        assert_eq!((e.yaw, e.pitch), (0.0, 0.0));
    }
}
