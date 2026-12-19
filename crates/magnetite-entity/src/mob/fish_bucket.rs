// Fish.

use super::memories::remember;
use crate::entity::Entity;
use crate::item_info::patched;
use magnetite_data::entity_data::{
    ageable_mob, axolotl, entity as base, salmon, tadpole, tropical_fish,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack, MetaValue, TypedComponent};

/// How a bucket names the ticks before an axolotl hunts again.
const HUNTING: &str = "HuntingCooldown";
/// Flags a bucket keeps only while they are set.
const FLAGS: [&str; 5] = ["NoAI", "Silent", "NoGravity", "Glowing", "Invulnerable"];

// Packed tropical fish patterns in the order of TropicalFish Pattern values.
const PATTERNS: [i32; 12] = [
    0x000, 0x100, 0x200, 0x300, 0x400, 0x500, 0x001, 0x101, 0x201, 0x301, 0x401, 0x501,
];

// Pattern, base color and pattern color of the common tropical fish.
const COMMON: [(i32, i32, i32); 22] = [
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

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn is_true(t: Option<&Tag>) -> bool {
    t.and_then(Tag::as_i64).is_some_and(|v| v != 0)
}

fn flag<P>(e: &Entity<P>, index: u8) -> bool {
    matches!(e.meta.get(index), Some(MetaValue::Boolean(true)))
}

fn int<P>(e: &Entity<P>, index: u8) -> i32 {
    match e.meta.get(index) {
        Some(MetaValue::Int(v)) => *v,
        _ => 0,
    }
}

/// The bucket item a mob type goes into.
pub fn bucket_item(kind: &str) -> Option<&'static str> {
    Some(match short(kind) {
        "cod" => "minecraft:cod_bucket",
        "salmon" => "minecraft:salmon_bucket",
        "pufferfish" => "minecraft:pufferfish_bucket",
        "tropical_fish" => "minecraft:tropical_fish_bucket",
        "axolotl" => "minecraft:axolotl_bucket",
        "tadpole" => "minecraft:tadpole_bucket",
        _ => return None,
    })
}

/// The sound of a mob going into a bucket.
pub fn pickup_sound(kind: &str) -> &'static str {
    match short(kind) {
        "axolotl" => "minecraft:item.bucket.fill_axolotl",
        "tadpole" => "minecraft:item.bucket.fill_tadpole",
        _ => "minecraft:item.bucket.fill_fish",
    }
}

/// The sound of a bucket letting a mob out.
pub fn empty_sound(kind: &str) -> &'static str {
    match short(kind) {
        "axolotl" => "minecraft:item.bucket.empty_axolotl",
        "tadpole" => "minecraft:item.bucket.empty_tadpole",
        _ => "minecraft:item.bucket.empty_fish",
    }
}

fn component(stack: &mut ItemStack, name: &str, value: ComponentValue) {
    stack
        .components
        .added
        .push(TypedComponent::named(name, value));
}

// Tropical fish parts as their components see them.
fn fish_parts(variant: i32) -> (i32, i32, i32) {
    let pattern = variant & 0xffff;
    let pattern = if PATTERNS.contains(&pattern) {
        pattern
    } else {
        0
    };
    let dye = |v: i32| if (0..16).contains(&v) { v } else { 0 };
    (
        pattern,
        dye((variant >> 16) & 0xff),
        dye((variant >> 24) & 0xff),
    )
}

/// The filled bucket a living fish, axolotl or tadpole goes into. None for other mobs.
pub fn fish_bucket<P>(e: &Entity<P>) -> Option<ItemStack> {
    let m = e.mob()?;
    let name = short(e.kind.name);
    let item = bucket_item(name)?;
    let id = magnetite_data::registries::ITEM.id(item)?;
    let saved = crate::nbt::entity_to_nbt(e)?;
    let mut bucket = ItemStack::new(id as i32, 1);
    if let Some(MetaValue::OptionalComponent(Some(n))) = e.meta.get(base::DATA_CUSTOM_NAME.index) {
        component(
            &mut bucket,
            "minecraft:custom_name",
            ComponentValue::Text(n.clone()),
        );
    }
    let mut data = Compound::new();
    for key in FLAGS {
        if is_true(saved.get(key)) {
            data.insert(key.into(), Tag::Byte(1));
        }
    }
    if m.x.persistent {
        data.insert("PersistenceRequired".into(), Tag::Byte(1));
    }
    data.insert("Health".into(), Tag::Float(m.health));
    match name {
        "tropical_fish" => {
            let (pattern, base_color, pattern_color) =
                fish_parts(int(e, tropical_fish::DATA_ID_TYPE_VARIANT.index));
            let v = ComponentValue::VarInt;
            component(&mut bucket, "minecraft:tropical_fish/pattern", v(pattern));
            component(
                &mut bucket,
                "minecraft:tropical_fish/base_color",
                v(base_color),
            );
            component(
                &mut bucket,
                "minecraft:tropical_fish/pattern_color",
                v(pattern_color),
            );
        }
        "salmon" => {
            let size = int(e, salmon::DATA_TYPE.index).clamp(0, 2);
            let size = ComponentValue::VarInt(size);
            component(&mut bucket, "minecraft:salmon/size", size);
        }
        "axolotl" => {
            let variant = int(e, axolotl::DATA_VARIANT.index);
            let variant = if (0..5).contains(&variant) {
                variant
            } else {
                0
            };
            component(
                &mut bucket,
                "minecraft:axolotl/variant",
                ComponentValue::VarInt(variant),
            );
            data.insert("Age".into(), Tag::Int(m.x.age));
            let locked = flag(e, ageable_mob::AGE_LOCKED.index);
            data.insert("AgeLocked".into(), Tag::Byte(i8::from(locked)));
            if m.x.hunt_rest > 0 {
                data.insert(HUNTING.into(), Tag::Long(m.x.hunt_rest.into()));
            }
        }
        "tadpole" => {
            // A tadpole counts its own age toward a frog.
            let age = e.tadpole_age().unwrap_or(0);
            data.insert("Age".into(), Tag::Int(age));
            let locked = flag(e, tadpole::AGE_LOCKED.index);
            data.insert("AgeLocked".into(), Tag::Byte(i8::from(locked)));
        }
        _ => {}
    }
    component(
        &mut bucket,
        "minecraft:bucket_entity_data",
        ComponentValue::Nbt(Tag::Compound(data)),
    );
    Some(bucket)
}

// Salmon sizes by number with how often they come up.
const SALMON: [(&str, i32); 3] = [("small", 30), ("medium", 50), ("large", 15)];

fn random_salmon(roll: &mut dyn FnMut(i32) -> i32) -> usize {
    let mut left = roll(SALMON.iter().map(|s| s.1).sum());
    let hit = SALMON.iter().position(|&(_, weight)| {
        left -= weight;
        left < 0
    });
    hit.unwrap_or(0)
}

// A random tropical fish.
fn random_tropical(roll: &mut dyn FnMut(i32) -> i32) -> i32 {
    let (pattern, base_color, pattern_color) = if roll(10) < 9 {
        COMMON[roll(COMMON.len() as i32) as usize]
    } else {
        let pattern = PATTERNS[roll(PATTERNS.len() as i32) as usize];
        (pattern, roll(16), roll(16))
    };
    (pattern & 0xffff) | (base_color & 0xff) << 16 | (pattern_color & 0xff) << 24
}

fn var_int(bucket: &ItemStack, name: &str) -> Option<i32> {
    match patched(bucket, name)? {
        ComponentValue::VarInt(v) => Some(*v),
        _ => None,
    }
}

/// Saved data of the mob a fish bucket lets out.
pub fn fish_bucket_spawn_data(
    kind: &str,
    bucket: &ItemStack,
    roll: &mut dyn FnMut(i32) -> i32,
) -> Compound {
    let name = short(kind);
    let mut out = Compound::new();
    if let Some(ComponentValue::Text(n)) = patched(bucket, "minecraft:custom_name") {
        out.insert("CustomName".into(), n.to_nbt());
    }
    match name {
        "tropical_fish" => {
            let mut v = random_tropical(roll);
            if let Some(p) = var_int(bucket, "minecraft:tropical_fish/pattern") {
                v = (v & !0xffff) | (p & 0xffff);
            }
            if let Some(c) = var_int(bucket, "minecraft:tropical_fish/base_color") {
                v = (v & !0xff_0000) | (c & 0xff) << 16;
            }
            if let Some(c) = var_int(bucket, "minecraft:tropical_fish/pattern_color") {
                v = (v & 0xff_ffff) | (c & 0xff) << 24;
            }
            out.insert("Variant".into(), Tag::Int(v));
        }
        "salmon" => {
            let kept = var_int(bucket, "minecraft:salmon/size");
            let kept = kept.and_then(|v| usize::try_from(v).ok());
            let size = kept.unwrap_or_else(|| random_salmon(roll)).min(2);
            out.insert("type".into(), Tag::from(SALMON[size].0));
        }
        "axolotl" => {
            if let Some(v) = var_int(bucket, "minecraft:axolotl/variant") {
                out.insert("Variant".into(), Tag::Int(v));
            }
        }
        _ => {}
    }
    let data = match patched(bucket, "minecraft:bucket_entity_data") {
        Some(ComponentValue::Nbt(Tag::Compound(c))) => c.clone(),
        _ => Compound::new(),
    };
    for key in FLAGS {
        if let Some(v) = data.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    if is_true(data.get("PersistenceRequired")) {
        out.insert("PersistenceRequired".into(), Tag::Byte(1));
    }
    if let Some(h) = data.get("Health") {
        out.insert("Health".into(), h.clone());
    }
    match name {
        "axolotl" => {
            if let Some(left) = data.get(HUNTING).and_then(Tag::as_i64) {
                let memory = Compound::from_iter([
                    ("value".into(), Tag::Byte(1)),
                    ("ttl".into(), Tag::Long(left)),
                ]);
                let name = "minecraft:has_hunting_cooldown";
                let all = Compound::from_iter([(name.into(), Tag::Compound(memory))]);
                remember(&mut out, all);
            }
            let age = data.get("Age").and_then(Tag::as_i64).unwrap_or(0);
            out.insert("Age".into(), Tag::Int(age as i32));
            let locked = is_true(data.get("AgeLocked"));
            out.insert("AgeLocked".into(), Tag::Byte(i8::from(locked)));
        }
        "tadpole" => {
            if let Some(age) = data.get("Age").and_then(Tag::as_i64) {
                out.insert("Age".into(), Tag::Int(age as i32));
            }
            let locked = is_true(data.get("AgeLocked"));
            out.insert("AgeLocked".into(), Tag::Byte(i8::from(locked)));
        }
        _ => {}
    }
    // A tadpole always counts as coming from a bucket and keeps no flag for it.
    if name != "tadpole" {
        out.insert("FromBucket".into(), Tag::Byte(1));
    }
    out
}

#[cfg(test)]
#[path = "fish_bucket_tests.rs"]
mod tests;
