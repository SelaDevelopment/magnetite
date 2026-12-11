// Game side checks of scooping a sulfur cube into a bucket.

use super::click;
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_protocol::types::ItemStack;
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

fn count_of(p: &GameEntity, item: i32) -> i32 {
    let sim = p.player().expect("player");
    sim.inventory
        .slots
        .iter()
        .filter(|s| s.item == item)
        .map(|s| s.count)
        .sum()
}

#[test]
fn an_empty_bucket_scoops_up_an_adult_sulfur_cube() {
    let mut s = TestServer::new("sulfur-bucket");
    s.game.ensure_chunk(ChunkPos::new(0, 0));
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let baby = s
        .game
        .summon("minecraft:sulfur_cube", [3.5, y, 0.5])
        .expect("cube");
    let cube = s
        .game
        .summon("minecraft:sulfur_cube", [1.5, y, 0.5])
        .expect("cube");
    // Safe because the player and the cubes are different entities and nothing else runs.
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let e = unsafe { s.game.entities.get_unchecked(cube) }.expect("cube");
    let b = unsafe { s.game.entities.get_unchecked(baby) }.expect("cube");
    b.apply_age(-24000);
    let mut fx = Vec::new();
    hold(p, stack("bucket", 2));
    let h = held(p);
    assert_eq!(click(p, b, &h, true, &mut fx), None, "babies stay out");
    assert!(!b.removed);
    assert_eq!(click(p, e, &h, true, &mut fx), Some(true));
    assert!(e.removed, "the cube went into the bucket");
    assert_eq!(held(p).count, 1, "one empty bucket left in hand");
    let full = stack("sulfur_cube_bucket", 1).item;
    assert_eq!(count_of(p, full), 1, "the filled one went to the inventory");
    let filled = p
        .player()
        .and_then(|sim| sim.inventory.slots.iter().find(|s| s.item == full).cloned())
        .expect("filled bucket");
    let data = magnetite_entity::mob::sulfur_bucket::sulfur_bucket_spawn_data(&filled);
    assert!(
        data.contains_key("Health"),
        "the bucket keeps the cube health"
    );
}
