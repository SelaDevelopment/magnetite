// Unit tests of the sniffer brain.

use super::*;
use crate::entity::{NearPlayer, spawned};
use crate::math::Rng;
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use std::cell::Cell;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    player: Option<NearPlayer>,
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for World {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|p| p.id == id)
    }
    fn holds(&self, _id: i32, test: &dyn Fn(i32) -> bool) -> bool {
        let seeds = magnetite_data::registries::ITEM
            .id("torchflower_seeds")
            .unwrap() as i32;
        test(seeds)
    }
}

// A wide field of dirt to dig in.
fn field() -> World {
    let mut blocks = TestWorld::default();
    let dirt = magnetite_data::blocks::default_state("dirt").unwrap();
    for x in -24..=24 {
        for z in -24..=24 {
            blocks.blocks.insert([x, -1, z], dirt);
        }
    }
    World {
        blocks,
        now: Cell::new(0),
        player: None,
    }
}

fn sniffer() -> Entity<()> {
    let kind = magnetite_data::entities::by_name("minecraft:sniffer").unwrap();
    spawned(new_mob(9, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).unwrap())
}

#[test]
fn sniffer_sniffs_searches_digs_and_drops_a_seed() {
    let w = field();
    let mut s = sniffer();
    let mut fx = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..30_000 {
        w.now.set(w.now.get() + 1);
        s.tick_mob(&w, &mut fx);
        seen.insert(s.sniffer_state());
        if s.sniffer_brain().is_some_and(|b| !b.explored.is_empty())
            && seen.contains(&FEELING_HAPPY)
        {
            break;
        }
    }
    for state in [SNIFFING, SEARCHING, DIGGING, RISING, FEELING_HAPPY] {
        assert!(
            seen.contains(&state),
            "never entered state {state}, saw {seen:?}"
        );
    }
    let b = s.sniffer_brain().unwrap();
    assert_eq!(b.explored.len(), 1);
    assert!(b.sniff_cooldown > 0);
    let seeds = fx
        .iter()
        .filter(|f| matches!(f, Effect::Spawn(e) if e.kind.name == "minecraft:item"))
        .count();
    assert!(seeds >= 1, "the dig dropped nothing");
}

#[test]
fn babies_never_sniff_or_dig() {
    let w = field();
    let mut s = sniffer();
    s.apply_age(-48_000);
    let mut fx = Vec::new();
    for _ in 0..4000 {
        w.now.set(w.now.get() + 1);
        s.tick_mob(&w, &mut fx);
        assert!(
            !matches!(s.sniffer_state(), SNIFFING | DIGGING),
            "a baby sniffer sniffed or dug"
        );
    }
}

#[test]
fn torchflower_seeds_tempt_and_stop_sniffing() {
    let mut w = field();
    w.player = Some(NearPlayer {
        id: 40,
        pos: Vec3::new(8.0, 0.0, 0.5),
        eye_height: 1.62,
        attackable: true,
    });
    let mut s = sniffer();
    let mut fx = Vec::new();
    for _ in 0..200 {
        w.now.set(w.now.get() + 1);
        s.tick_mob(&w, &mut fx);
        assert!(!matches!(s.sniffer_state(), SNIFFING | SEARCHING | DIGGING));
    }
    assert!(s.pos.x > 2.0, "the sniffer did not follow, at {:?}", s.pos);
}

#[test]
fn explored_spots_and_cooldown_survive_a_save() {
    let mut s = sniffer();
    {
        let b = s.sniffer();
        b.explored = vec![([3, -1, 4], 0), ([1, 2, 3], 1)];
        b.sniff_cooldown = 500;
    }
    let mut tag = Compound::new();
    s.save_mob(&mut tag);
    let mut back = sniffer();
    back.load_mob(&tag);
    let b = back.sniffer_brain().unwrap();
    assert_eq!(b.explored, vec![([3, -1, 4], 0), ([1, 2, 3], 1)]);
    assert_eq!(b.sniff_cooldown, 500);
}

#[test]
fn an_idle_sniffer_only_starts_what_fits() {
    let mut w = field();
    let mut fx = Vec::new();
    let mut s = sniffer();
    s.on_ground = true;
    let mut start = |s: &mut Entity<()>, w: &World, idle| s.start_idle(idle, w, &mut fx);
    assert!(!start(&mut s, &w, Idle::Look), "nobody to look at");
    assert!(!start(&mut s, &w, Idle::WalkToLook), "nobody to walk to");
    w.player = Some(NearPlayer {
        id: 50,
        pos: Vec3::new(5.0, 0.0, 0.5),
        eye_height: 1.62,
        attackable: true,
    });
    assert!(start(&mut s, &w, Idle::Look));
    assert!(!start(&mut s, &w, Idle::Look), "it looks at someone");
    assert!(start(&mut s, &w, Idle::WalkToLook));
    // A walking sniffer still scents but plans no other walk.
    assert!(!s.m().nav.is_done());
    for idle in [Idle::Stroll, Idle::WalkToLook, Idle::Sniff] {
        assert!(!start(&mut s, &w, idle), "{idle:?}");
    }
    assert!(start(&mut s, &w, Idle::Scent));
    assert!(start(&mut s, &w, Idle::Nothing));
}
