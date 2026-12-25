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
