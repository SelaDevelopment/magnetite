use super::*;
use crate::entity::spawned;
use crate::math::Vec3;
use crate::mob::new_mob;

fn animal(kind: &str) -> Entity<()> {
    let kind = entities::by_name(kind).expect("a type");
    spawned(new_mob(1, kind, Vec3::ZERO, Rng::new(7)).expect("a mob"))
}

fn baby(a: &Entity<()>, b: &Entity<()>) -> Entity<()> {
    spawned(breed_child(a, b, &Cradle::plain()).expect("a baby"))
}

#[test]
fn a_horse_and_a_donkey_have_a_mule() {
    let (mut horse, mut donkey) = (animal("horse"), animal("donkey"));
    horse.set_mob_attribute_base("max_health", 30.0);
    donkey.set_mob_attribute_base("max_health", 28.0);
    for (a, b) in [(&horse, &donkey), (&donkey, &horse)] {
        let m = baby(a, b);
        assert_eq!(m.kind.name, "minecraft:mule");
        let health = m.mob().unwrap().max_health;
        assert!((15.0..=30.0).contains(&health) && health > 20.0);
        assert!(m.is_young());
    }
    let mule = animal("mule");
    assert!(breed_child(&mule, &mule, &Cradle::plain()).is_none());
    assert!(breed_child(&horse, &mule, &Cradle::plain()).is_none());
}

#[test]
fn tamed_parents_have_tamed_pups() {
    let owner = uuid::Uuid::from_u128(5);
    let (mut a, b) = (animal("wolf"), animal("wolf"));
    assert!(baby(&a, &b).owner_uuid().is_none());
    a.set_owner_uuid(owner);
    a.m().x.owner = Some(9);
    let pup = baby(&a, &b);
    assert_eq!(pup.owner_uuid(), Some(owner));
    let m = pup.mob().unwrap();
    assert_eq!((m.x.owner, m.max_health), (Some(9), 40.0));
}

#[test]
fn lambs_mix_the_wool_of_their_parents() {
    let (mut a, mut b) = (animal("sheep"), animal("sheep"));
    a.m().sheep_color = 14;
    b.m().sheep_color = 4;
    let mix = |x: u8, y: u8| (x == 14 && y == 4).then_some(1);
    let cradle = Cradle {
        mix: &mix,
        ..Cradle::plain()
    };
    let lamb = breed_child(&a, &b, &cradle).expect("a lamb");
    assert_eq!(lamb.mob().unwrap().sheep_color, 1);
    let lamb = breed_child(&b, &a, &cradle).expect("a lamb");
    assert!([4, 14].contains(&lamb.mob().unwrap().sheep_color));
}

#[test]
fn babies_look_like_one_parent() {
    let slot = data::axolotl::DATA_VARIANT.index;
    let (mut a, mut b) = (animal("axolotl"), animal("axolotl"));
    a.meta.set(slot, MetaValue::Int(1));
    b.meta.set(slot, MetaValue::Int(3));
    let mut seen = [0; 5];
    for _ in 0..60 {
        let c = baby(&a, &b);
        assert!(c.mob().unwrap().x.persistent);
        seen[c.number(slot) as usize] += 1;
    }
    assert!(seen[1] > 0 && seen[3] > 0 && seen[0] + seen[2] == 0);
}

#[test]
fn two_weak_pandas_have_a_weak_baby() {
    let mut a = animal("panda");
    for slot in [data::panda::MAIN_GENE_ID, data::panda::HIDDEN_GENE_ID] {
        a.meta.set(slot.index, MetaValue::Byte(5));
    }
    a.build_panda();
    assert_eq!(a.mob().unwrap().max_health, 10.0);
    let weak = (0..40)
        .filter(|_| baby(&a, &a).mob().unwrap().max_health == 10.0)
        .count();
    assert!(weak > 20, "{weak} of 40 were weak");
}

#[test]
fn a_fox_trusts_two_players() {
    let mut fox = animal("fox");
    let (x, y) = (uuid::Uuid::from_u128(1), uuid::Uuid::from_u128(2));
    fox.fox_trust(x);
    assert!(fox.fox_trusts(x) && !fox.fox_trusts(y));
    fox.fox_trust(y);
    assert!(fox.fox_trusts(x) && fox.fox_trusts(y));
}
