// Unit tests of fish.

use super::*;
use crate::entity::spawned;
use crate::math::{Rng, Vec3};
use crate::nbt::entity_from_nbt;
use magnetite_data::entity_data::abstract_fish;

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    spawned(super::super::new_mob(1, kind, Vec3::ZERO, Rng::new(4)).unwrap())
}

fn item(name: &str) -> i32 {
    magnetite_data::registries::ITEM.id(name).unwrap() as i32
}

fn back(kind: &str, bucket: &ItemStack, seed: u64) -> Entity<()> {
    let mut rng = Rng::new(seed);
    let mut roll = |b: i32| rng.next_int(b);
    let data = fish_bucket_spawn_data(kind, bucket, &mut roll);
    spawned(entity_from_nbt(kind, Vec3::ZERO, &data, 2).expect("a mob"))
}

fn data(bucket: &ItemStack) -> Compound {
    match patched(bucket, "minecraft:bucket_entity_data") {
        Some(ComponentValue::Nbt(Tag::Compound(c))) => c.clone(),
        other => panic!("no bucket data, got {other:?}"),
    }
}

#[test]
fn a_tropical_fish_comes_back_with_its_pattern_colors_and_name() {
    let mut f = mob("tropical_fish");
    // Betty.
    let variant = 0x401 | (14 << 16);
    f.meta.set(
        tropical_fish::DATA_ID_TYPE_VARIANT.index,
        MetaValue::Int(variant),
    );
    f.set_health(2.0);
    f.m().x.no_ai = true;
    let name = magnetite_text::Component::text("Nemo");
    f.meta.set(
        base::DATA_CUSTOM_NAME.index,
        MetaValue::OptionalComponent(Some(name.clone())),
    );
    let bucket = fish_bucket(&f).expect("a bucket");
    assert_eq!(bucket.item, item("tropical_fish_bucket"));
    let d = data(&bucket);
    assert_eq!(d.get("Health"), Some(&Tag::Float(2.0)));
    assert_eq!(d.get("NoAI"), Some(&Tag::Byte(1)));
    assert!(!d.contains_key("Silent"), "unset flags stay out");
    assert!(!d.contains_key("Age"), "fish keep no age");
    assert_eq!(
        patched(&bucket, "minecraft:tropical_fish/pattern"),
        Some(&ComponentValue::VarInt(0x401))
    );
    assert_eq!(
        patched(&bucket, "minecraft:tropical_fish/base_color"),
        Some(&ComponentValue::VarInt(14))
    );
    assert_eq!(
        patched(&bucket, "minecraft:tropical_fish/pattern_color"),
        Some(&ComponentValue::VarInt(0))
    );
    let fish = back("minecraft:tropical_fish", &bucket, 3);
    assert_eq!(
        fish.meta.get(tropical_fish::DATA_ID_TYPE_VARIANT.index),
        Some(&MetaValue::Int(variant))
    );
    assert_eq!(fish.mob().unwrap().health, 2.0);
    assert!(fish.mob().unwrap().x.no_ai);
    assert_eq!(
        fish.meta.get(abstract_fish::FROM_BUCKET.index),
        Some(&MetaValue::Boolean(true))
    );
    assert_eq!(
        fish.meta.get(base::DATA_CUSTOM_NAME.index),
        Some(&MetaValue::OptionalComponent(Some(name)))
    );
}

#[test]
fn a_bucket_without_data_lets_out_a_random_tropical_fish() {
    let plain = ItemStack::new(item("tropical_fish_bucket"), 1);
    let variants: std::collections::HashSet<i32> = (0..40)
        .map(|seed| {
            let fish = back("minecraft:tropical_fish", &plain, seed);
            match fish.meta.get(tropical_fish::DATA_ID_TYPE_VARIANT.index) {
                Some(MetaValue::Int(v)) => *v,
                other => panic!("no variant, got {other:?}"),
            }
        })
        .collect();
    assert!(variants.len() > 5, "the variants differ, got {variants:?}");
    assert!(
        variants
            .iter()
            .all(|v| PATTERNS.contains(&(v & 0xffff)) && (v >> 16 & 0xff) < 16 && (v >> 24) < 16)
    );
}

#[test]
fn an_axolotl_keeps_its_variant_and_age() {
    let mut a = mob("axolotl");
    a.meta.set(axolotl::DATA_VARIANT.index, MetaValue::Int(4));
    a.apply_age(-1200);
    a.m().x.hunt_rest = 900;
    let bucket = fish_bucket(&a).expect("a bucket");
    assert_eq!(bucket.item, item("axolotl_bucket"));
    assert_eq!(
        patched(&bucket, "minecraft:axolotl/variant"),
        Some(&ComponentValue::VarInt(4))
    );
    let d = data(&bucket);
    assert_eq!(d.get("Age"), Some(&Tag::Int(-1200)));
    assert_eq!(d.get("AgeLocked"), Some(&Tag::Byte(0)));
    let back = back("minecraft:axolotl", &bucket, 1);
    assert_eq!(
        back.meta.get(axolotl::DATA_VARIANT.index),
        Some(&MetaValue::Int(4))
    );
    assert_eq!(back.mob().unwrap().x.age, -1200);
    assert_eq!(back.mob().unwrap().x.hunt_rest, 900);
    assert_eq!(
        back.meta.get(axolotl::FROM_BUCKET.index),
        Some(&MetaValue::Boolean(true))
    );
    // A creative bucket lets out a grown lucy axolotl.
    let plain = ItemStack::new(item("axolotl_bucket"), 1);
    let data = fish_bucket_spawn_data("minecraft:axolotl", &plain, &mut |_| 0);
    assert_eq!(data.get("Age"), Some(&Tag::Int(0)));
    assert!(!data.contains_key("Variant"));
}

#[test]
fn every_bucketable_mob_has_its_bucket_and_sounds() {
    for (name, bucket) in [
        ("cod", "cod_bucket"),
        ("salmon", "salmon_bucket"),
        ("pufferfish", "pufferfish_bucket"),
        ("tadpole", "tadpole_bucket"),
    ] {
        let m = mob(name);
        let b = fish_bucket(&m).unwrap_or_else(|| panic!("{name} fits a bucket"));
        assert_eq!(b.item, item(bucket), "{name}");
    }
    assert!(fish_bucket(&mob("squid")).is_none());
    assert_eq!(
        pickup_sound("minecraft:axolotl"),
        "minecraft:item.bucket.fill_axolotl"
    );
    assert_eq!(
        empty_sound("minecraft:tadpole"),
        "minecraft:item.bucket.empty_tadpole"
    );
    assert_eq!(
        empty_sound("minecraft:cod"),
        "minecraft:item.bucket.empty_fish"
    );
    // A tadpole keeps its age data and needs no bucket flag.
    let t = fish_bucket(&mob("tadpole")).unwrap();
    assert_eq!(data(&t).get("Age"), Some(&Tag::Int(0)));
    let spawn = fish_bucket_spawn_data("minecraft:tadpole", &t, &mut |_| 0);
    assert!(!spawn.contains_key("FromBucket"));
    assert_eq!(spawn.get("Age"), Some(&Tag::Int(0)));
}

#[test]
fn a_bucketed_tadpole_keeps_its_growth() {
    let mut t = mob("tadpole");
    let mut fx = Vec::new();
    t.set_tadpole_age(12_345, &mut fx);
    let b = fish_bucket(&t).unwrap();
    assert_eq!(data(&b).get("Age"), Some(&Tag::Int(12_345)));
    let out = back("minecraft:tadpole", &b, 1);
    assert_eq!(out.tadpole_age(), Some(12_345), "it grows on from there");
}

#[test]
fn salmon_keep_their_size_in_a_bucket() {
    use magnetite_data::entity_data::salmon;
    let size = |e: &Entity<()>| int(e, salmon::DATA_TYPE.index);
    for wanted in 0..3 {
        let mut fish = mob("salmon");
        fish.meta
            .set(salmon::DATA_TYPE.index, MetaValue::Int(wanted));
        let bucket = fish_bucket(&fish).expect("a bucket");
        assert_eq!(size(&back("minecraft:salmon", &bucket, 1)), wanted);
    }
    // A plain bucket holds a salmon of any size.
    let plain = ItemStack::new(item("salmon_bucket"), 1);
    let mut seen: Vec<i32> = (0..60)
        .map(|n: u64| n.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .map(|seed| size(&back("minecraft:salmon", &plain, seed)))
        .collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, [0, 1, 2]);
}
