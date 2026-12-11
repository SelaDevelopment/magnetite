// Game side checks of scooping fish into a water bucket and letting them out again.

use super::click;
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_data::entity_data::{abstract_fish, entity as base, tropical_fish};
use magnetite_entity::player_hooks::ids;
use magnetite_entity::plugin_hooks::{CANCELLED, fake};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use magnetite_world::ChunkPos;

fn stack(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM
        .id(name)
        .expect("vanilla item");
    ItemStack::new(id as i32, count)
}

fn hold(p: &mut GameEntity, s: ItemStack) {
    let sim = p.player_mut().expect("player");
    let slot = sim.inventory.selected;
    sim.inventory.slots[slot] = s;
}

fn held(p: &GameEntity) -> ItemStack {
    let sim = p.player().expect("player");
    sim.inventory.slots[sim.inventory.selected].clone()
}

fn find(p: &GameEntity, item: i32) -> Option<ItemStack> {
    let sim = p.player().expect("player");
    sim.inventory.slots.iter().find(|s| s.item == item).cloned()
}

fn fishes(s: &mut TestServer) -> Vec<i32> {
    let ents = &mut s.game.entities;
    ents.ids()
        .into_iter()
        .filter(|&id| {
            ents.get(id)
                .is_some_and(|e| e.kind.name == "minecraft:tropical_fish" && !e.removed)
        })
        .collect()
}

#[test]
fn a_tropical_fish_goes_into_a_bucket_and_comes_back_the_same() {
    let mut s = TestServer::new("fish-bucket");
    s.game.ensure_chunk(ChunkPos::new(0, 0));
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    // Spotty, pink on light blue, with a name.
    let variant = 0x500 | (6 << 16) | (3 << 24);
    let mut nbt = Compound::new();
    nbt.insert("Variant".into(), Tag::Int(variant));
    nbt.insert(
        "CustomName".into(),
        magnetite_text::Component::text("Dory").to_nbt(),
    );
    let fish = s
        .game
        .cmd_summon_with("minecraft:tropical_fish", [1.5, y, 0.5], &nbt)
        .expect("fish");
    let fish_bucket = stack("tropical_fish_bucket", 1).item;
    {
        // Safe because the player and the fish are different entities and nothing else runs.
        let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
        let e = unsafe { s.game.entities.get_unchecked(fish) }.expect("fish");
        let mut fx = Vec::new();
        hold(p, stack("bucket", 1));
        let h = held(p);
        assert_eq!(
            click(p, e, &h, &mut fx),
            None,
            "an empty bucket does nothing"
        );
        hold(p, stack("water_bucket", 2));
        let h = held(p);
        assert_eq!(click(p, e, &h, &mut fx), Some(true));
        assert!(e.removed, "the fish went into the bucket");
        assert_eq!(held(p).count, 1, "one water bucket left in hand");
        assert!(
            find(p, fish_bucket).is_some(),
            "the fish bucket went to the inventory"
        );
    }
    s.tick();
    let filled = {
        let p = s.game.entities.get(pid).expect("player");
        find(p, fish_bucket).expect("fish bucket")
    };
    assert!(fishes(&mut s).is_empty());
    // Let out like a bucket use on the ground next to spawn.
    let at = [3, y.floor() as i32, 0];
    s.game.with_level(|l| {
        magnetite_block::items::bucket::spawn_mob(l, "minecraft:tropical_fish", at, &filled);
    });
    let back = fishes(&mut s);
    assert_eq!(back.len(), 1, "the fish is back");
    let e = s.game.entities.get(back[0]).expect("fish");
    assert_eq!(
        e.meta.get(tropical_fish::DATA_ID_TYPE_VARIANT.index),
        Some(&MetaValue::Int(variant)),
        "same pattern and colors"
    );
    assert_eq!(
        e.meta.get(abstract_fish::FROM_BUCKET.index),
        Some(&MetaValue::Boolean(true))
    );
    assert_eq!(
        e.meta.get(base::DATA_CUSTOM_NAME.index),
        Some(&MetaValue::OptionalComponent(Some(
            magnetite_text::Component::text("Dory")
        )))
    );
}

#[test]
fn a_cancelled_bucket_entity_event_leaves_the_fish() {
    let mut s = TestServer::new("fish-bucket-cancel");
    s.game.ensure_chunk(ChunkPos::new(0, 0));
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let cod = s.game.summon("minecraft:cod", [1.5, y, 0.5]).expect("cod");
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let e = unsafe { s.game.entities.get_unchecked(cod) }.expect("cod");
    let mut fx = Vec::new();
    hold(p, stack("water_bucket", 1));
    let h = held(p);
    fake::listen();
    fake::answer(ids::BUCKET_ENTITY, vec![CANCELLED]);
    let r = click(p, e, &h, &mut fx);
    fake::clear_answers();
    assert_eq!(r, Some(false), "the listener refused");
    assert!(!e.removed, "the cod stays");
    assert_eq!(held(p), h, "the hand keeps its water");
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::BUCKET_ENTITY)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!((r.int(), r.int()), (Some(pid), Some(cod)));
    // Allowed, the cod goes into the bucket in place of the water.
    let r = click(p, e, &h, &mut fx);
    assert_eq!(r, Some(true));
    assert!(e.removed);
    assert_eq!(held(p).item, stack("cod_bucket", 1).item);
}
