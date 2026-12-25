use crate::entity::{Entity, spawned};
use crate::mob::new_mob;
use crate::{Rng, Vec3};
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;

fn item(name: &str, count: i32) -> ItemStack {
    ItemStack::new(
        magnetite_data::registries::ITEM.id(name).unwrap() as i32,
        count,
    )
}

fn mob(kind: &str) -> Entity<()> {
    let info = magnetite_data::entities::by_name(kind).unwrap();
    spawned(new_mob(1, info, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).unwrap())
}

#[test]
fn piglin_inventories_save_load_and_drop() {
    let mut p = mob("piglin");
    let fx = &mut Vec::new();
    assert!(p.set_slot_item(300, item("gold_ingot", 70), fx));
    assert!(p.set_slot_item(307, item("gold_ingot", 10), fx));
    assert_eq!(
        p.slot_item(300).map(|s| s.count),
        Some(64),
        "a slot holds one full stack"
    );
    assert_eq!(p.slot_item(308), None);
    let mut tag = Compound::new();
    p.save_carried(&mut tag);
    let mut q = mob("piglin");
    q.load_carried(&tag);
    let loaded = q.carried_items().unwrap();
    assert_eq!(loaded[0].count, 64);
    assert_eq!(
        loaded[1].count, 10,
        "a full stack leaves the rest for the next slot"
    );
    let mut drops = Vec::new();
    q.drop_carried(&mut drops);
    assert_eq!(drops.len(), 2);
    assert!(q.carried_items().unwrap().iter().all(ItemStack::is_empty));
}
