// Sulfur cubes caught in a bucket and let out again, like SulfurCube saveToBucketTag.

use super::equip::BODY;
use crate::entity::Entity;
use crate::item_nbt::{item_from_nbt, item_to_nbt};
use magnetite_data::entity_data::entity as base;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Flags a bucket keeps only while they are set, like saveDefaultDataToBucketTag.
const FLAGS: [&str; 6] = [
    "NoAI",
    "Silent",
    "NoGravity",
    "Glowing",
    "Invulnerable",
    "PersistenceRequired",
];
/// Bucket entity data component.
const DATA: &str = "minecraft:bucket_entity_data";
/// Swallowed block component.
const CONTENT: &str = "minecraft:sulfur_cube_content";
/// Custom name component.
const NAME: &str = "minecraft:custom_name";

fn is_true(t: Option<&Tag>) -> bool {
    t.and_then(Tag::as_i64).is_some_and(|v| v != 0)
}

/// The sulfur cube bucket an adult sulfur cube goes into with its state, none for others.
pub fn sulfur_cube_bucket<P>(e: &Entity<P>) -> Option<ItemStack> {
    let m = e.mob()?;
    if e.kind.name != "minecraft:sulfur_cube" || m.x.age < 0 || e.sulfur_primed() {
        return None;
    }
    let saved = crate::nbt::entity_to_nbt(e)?;
    let mut data = Compound::new();
    for key in FLAGS {
        if is_true(saved.get(key)) {
            data.insert(key.into(), Tag::Byte(1));
        }
    }
    data.insert("Health".into(), Tag::Float(m.health));
    data.insert("age".into(), Tag::Int(m.x.age));
    data.insert(
        "age_locked".into(),
        Tag::Byte(is_true(saved.get("AgeLocked")) as i8),
    );
    let mut comps = Compound::new();
    comps.insert(DATA.into(), Tag::Compound(data));
    if let Some(MetaValue::OptionalComponent(Some(name))) = e.meta.get(base::DATA_CUSTOM_NAME.index)
    {
        comps.insert(NAME.into(), name.to_nbt());
    }
    let body = e.equipment(BODY);
    if !body.is_empty() {
        comps.insert(CONTENT.into(), Tag::Compound(item_to_nbt(&body)));
    }
    let mut c = Compound::new();
    c.insert(
        "id".into(),
        Tag::String("minecraft:sulfur_cube_bucket".into()),
    );
    c.insert("count".into(), Tag::Int(1));
    c.insert("components".into(), Tag::Compound(comps));
    item_from_nbt(&c)
}

/// Saved data of the sulfur cube a bucket lets out, like MobBucketItem spawn.
pub fn sulfur_bucket_spawn_data(bucket: &ItemStack) -> Compound {
    let tag = item_to_nbt(bucket);
    let comps = tag
        .get("components")
        .and_then(Tag::as_compound)
        .cloned()
        .unwrap_or_default();
    let mut out = Compound::new();
    out.insert("from_bucket".into(), Tag::Byte(1));
    let data = comps
        .get(DATA)
        .and_then(Tag::as_compound)
        .cloned()
        .unwrap_or_default();
    for key in FLAGS {
        if let Some(v) = data.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    if let Some(h) = data.get("Health") {
        out.insert("Health".into(), h.clone());
    }
    let age = data.get("age").and_then(Tag::as_i64).unwrap_or(0);
    out.insert("Age".into(), Tag::Int(age as i32));
    if is_true(data.get("age_locked")) {
        out.insert("AgeLocked".into(), Tag::Byte(1));
    }
    if let Some(name) = comps.get(NAME) {
        out.insert("CustomName".into(), name.clone());
    }
    if let Some(Tag::Compound(item)) = comps.get(CONTENT) {
        let mut eq = Compound::new();
        eq.insert("body".into(), Tag::Compound(item.clone()));
        out.insert("equipment".into(), Tag::Compound(eq));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::spawned;
    use crate::math::{Rng, Vec3};
    use crate::nbt::entity_from_nbt;
    use crate::physics::tests::item;
    use magnetite_data::entity_data::sulfur_cube;

    fn cube() -> Entity<()> {
        let kind = magnetite_data::entities::by_name("sulfur_cube").unwrap();
        spawned(super::super::new_mob(1, kind, Vec3::ZERO, Rng::new(4)).unwrap())
    }

    #[test]
    fn a_bucketed_cube_comes_back_with_its_block_name_and_health() {
        let mut c = cube();
        let mut fx = Vec::new();
        assert!(c.sulfur_swallow(&item("clay"), &mut fx));
        c.set_health(5.0);
        c.m().x.no_ai = true;
        c.m().x.age = 1200;
        let name = magnetite_text::Component::text("Bouncy");
        c.meta.set(
            base::DATA_CUSTOM_NAME.index,
            MetaValue::OptionalComponent(Some(name.clone())),
        );
        let bucket = sulfur_cube_bucket(&c).expect("a bucket");
        assert_eq!(bucket.item, item("sulfur_cube_bucket").item);
        let saved = item_to_nbt(&bucket);
        let comps = saved.get("components").and_then(Tag::as_compound).unwrap();
        let data = comps.get(DATA).and_then(Tag::as_compound).unwrap();
        assert_eq!(data.get("Health"), Some(&Tag::Float(5.0)));
        assert_eq!(data.get("age"), Some(&Tag::Int(1200)));
        assert!(is_true(data.get("NoAI")));
        assert!(!data.contains_key("Silent"), "unset flags stay out");
        assert!(comps.contains_key(CONTENT), "the block rides along");
        let spawn = sulfur_bucket_spawn_data(&bucket);
        let back: Entity<()> = spawned(
            entity_from_nbt("minecraft:sulfur_cube", Vec3::ZERO, &spawn, 2).expect("a cube"),
        );
        let m = back.mob().unwrap();
        assert_eq!(m.health, 5.0);
        assert!(m.x.no_ai);
        assert_eq!(m.x.age, 1200);
        assert_eq!(back.equipment(BODY).item, item("clay").item);
        assert!(back.sulfur_full());
        assert_eq!(
            back.meta.get(sulfur_cube::FROM_BUCKET.index),
            Some(&MetaValue::Boolean(true))
        );
        assert_eq!(
            back.meta.get(base::DATA_CUSTOM_NAME.index),
            Some(&MetaValue::OptionalComponent(Some(name)))
        );
    }

    #[test]
    fn babies_and_lit_cubes_stay_out_of_buckets() {
        let mut baby = cube();
        baby.apply_age(-24000);
        assert!(sulfur_cube_bucket(&baby).is_none());
        let mut lit = cube();
        lit.meta
            .set(sulfur_cube::MAX_FUSE.index, MetaValue::Int(80));
        assert!(sulfur_cube_bucket(&lit).is_none());
        // A creative bucket without data still lets out a plain cube.
        let spawn = sulfur_bucket_spawn_data(&item("sulfur_cube_bucket"));
        let back: Entity<()> = spawned(
            entity_from_nbt("minecraft:sulfur_cube", Vec3::ZERO, &spawn, 3).expect("a cube"),
        );
        assert!(!back.sulfur_full());
        assert_eq!(back.mob().unwrap().x.age, 0);
    }
}
