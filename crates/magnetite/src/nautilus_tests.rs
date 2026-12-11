// Game side checks of nautilus clicks, taming, feeding, saddles, riding and the mount menu.

use super::click;
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_entity::mob::equip::{BODY, SADDLE};
use magnetite_entity::{Effect, VehicleOp};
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

// A flat world with one player and a nautilus next to them.
fn world(test: &str, kind: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(&format!("nautilus-{test}"));
    for x in -1..=1 {
        for z in -1..=1 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let nid = s
        .game
        .summon(&format!("minecraft:{kind}"), [1.5, y, 0.5])
        .expect("nautilus");
    (s, pid, nid)
}

#[test]
fn clicks_tame_feed_breed_saddle_and_ride_a_nautilus() {
    let (s, pid, nid) = world("clicks", "nautilus");
    // Safe because the player and the nautilus are different entities and nothing else runs.
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let e = unsafe { s.game.entities.get_unchecked(nid) }.expect("nautilus");
    let mut fx = Vec::new();
    hold(p, stack("cod", 5));
    let h = held(p);
    assert!(!click(p, e, &h, false, &mut fx), "a wild one ignores cod");
    assert!(
        e.mob().is_some_and(|m| m.x.persistent),
        "any click keeps it"
    );
    let mut tries = 0;
    while !e.nautilus_tame() {
        tries += 1;
        assert!(tries < 60, "taming takes a few buckets");
        hold(p, stack("pufferfish_bucket", 1));
        let h = held(p);
        assert!(click(p, e, &h, false, &mut fx));
        assert_eq!(
            held(p).item,
            stack("water_bucket", 1).item,
            "the water stays"
        );
    }
    assert_eq!(e.owner_uuid(), Some(p.uuid));
    hold(p, stack("cod", 5));
    let h = held(p);
    assert!(click(p, e, &h, false, &mut fx));
    assert_eq!(e.mob().map(|m| m.x.love), Some(600), "fish puts it in love");
    assert_eq!(held(p).count, 4);
    e.set_health(5.0);
    let h = held(p);
    assert!(click(p, e, &h, false, &mut fx));
    assert_eq!(e.mob().map(|m| m.health), Some(9.0), "cod heals twice two");
    hold(p, stack("saddle", 1));
    let h = held(p);
    assert!(click(p, e, &h, false, &mut fx));
    assert!(e.nautilus_saddled());
    assert!(held(p).is_empty());
    hold(p, stack("iron_nautilus_armor", 1));
    let h = held(p);
    assert!(click(p, e, &h, false, &mut fx));
    assert_eq!(e.equipment(BODY).item, stack("iron_nautilus_armor", 1).item);
    hold(p, ItemStack::empty());
    fx.clear();
    assert!(click(p, e, &ItemStack::empty(), false, &mut fx));
    let rides = fx.iter().any(|f| {
        matches!(f, Effect::Vehicle(VehicleOp::Mount { passenger, vehicle, .. })
            if *passenger == pid && *vehicle == nid)
    });
    assert!(rides, "an empty hand gets on");
    let items = crate::mount_menu::read(e).expect("a mount menu");
    assert_eq!(items.len(), 2, "saddle and armor, no chest");
    crate::mount_menu::write(e, &[ItemStack::empty(), items[1].clone()], &mut fx);
    assert!(
        e.equipment(SADDLE).is_empty(),
        "the saddle came off in the menu"
    );
    assert!(!e.nautilus_saddled());
}

#[test]
fn babies_grow_from_fish_and_zombies_tame_but_never_grow() {
    let (s, pid, nid) = world("baby", "nautilus");
    // Safe because the player and the nautilus are different entities and nothing else runs.
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let e = unsafe { s.game.entities.get_unchecked(nid) }.expect("nautilus");
    e.apply_age(-24000);
    let mut fx = Vec::new();
    hold(p, stack("salmon", 3));
    let h = held(p);
    assert!(click(p, e, &h, false, &mut fx));
    assert_eq!(e.mob().map(|m| m.x.age), Some(-24000 + 2400));
    assert_eq!(held(p).count, 2);
    let (s, pid, zid) = world("zombie", "zombie_nautilus");
    // Safe because the player and the nautilus are different entities and nothing else runs.
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let z = unsafe { s.game.entities.get_unchecked(zid) }.expect("zombie nautilus");
    let mut tries = 0;
    while !z.nautilus_tame() {
        tries += 1;
        assert!(tries < 60, "taming takes a few fish");
        hold(p, stack("pufferfish", 1));
        let h = held(p);
        assert!(click(p, z, &h, false, &mut fx));
    }
    assert!(held(p).is_empty(), "the last pufferfish was eaten");
    hold(p, stack("cod", 1));
    let h = held(p);
    assert!(
        click(p, z, &h, false, &mut fx),
        "a tamed zombie still falls in love"
    );
    assert!(crate::mount_menu::read(z).is_some());
}
