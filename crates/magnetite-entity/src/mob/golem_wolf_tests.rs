// Unit tests of copper golem weathering and chest work, wolf armor and the skeleton horse trap.

use super::copper_golem::{MobWork, WAXED, put_into, take_from};
use super::wolf_armor::crackiness;
use crate::entity::{
    ContainerFacts, DamageSource, Effect, Entity, GameOp, Level, NearEntity, NearPlayer, spawned,
};
use crate::math::{Aabb, Rng, Vec3};
use crate::mob::equip::{BODY, MAINHAND};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_protocol::types::ItemStack;
use std::cell::{Cell, RefCell};

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    time: Cell<i64>,
    chests: RefCell<Vec<ContainerFacts>>,
    // What the chests hold in the same order.
    stacks: RefCell<Vec<Vec<ItemStack>>>,
    // Times a golem looked into a chest.
    looks: Cell<u32>,
    player: Option<NearPlayer>,
}

impl World {
    fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(0),
            time: Cell::new(0),
            chests: RefCell::new(Vec::new()),
            stacks: RefCell::new(Vec::new()),
            looks: Cell::new(0),
            player: None,
        }
    }

    fn chest(&mut self, name: &str, pos: [i32; 3], items: Vec<ItemStack>) {
        let state = magnetite_data::blocks::default_state(name).unwrap();
        self.blocks.blocks.insert(pos, state);
        let mut all = items;
        all.resize(27, ItemStack::empty());
        self.chests.borrow_mut().push(ContainerFacts {
            pos,
            state,
            ..Default::default()
        });
        self.stacks.borrow_mut().push(all);
    }

    fn place_of(&self, pos: [i32; 3]) -> usize {
        let chests = self.chests.borrow();
        chests.iter().position(|c| c.pos == pos).unwrap()
    }

    // The game moves the items a golem asked for.
    fn carry(&self, g: &mut Entity<()>, w: MobWork) {
        match w {
            MobWork::ChestTake { pos, .. } => {
                let taken = take_from(&mut self.stacks.borrow_mut()[self.place_of(pos)]);
                g.set_equipment(MAINHAND, taken);
            }
            MobWork::ChestPut { pos, .. } => {
                let held = g.equipment(MAINHAND);
                let left = put_into(&mut self.stacks.borrow_mut()[self.place_of(pos)], held);
                g.set_equipment(MAINHAND, left);
            }
            _ => {}
        }
    }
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
    fn game_time(&self) -> i64 {
        self.time.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|p| p.id == id)
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        let kind = magnetite_data::entities::by_name("player").unwrap();
        out.extend(self.player.map(|p| NearEntity {
            id: p.id,
            kind: kind.id,
            size: crate::Size::of_id(kind.id),
            pos: p.pos,
            alive: true,
            attackable: p.attackable,
            is_player: true,
            love: false,
            adult: true,
        }));
    }
    fn containers_near(&self, _c: [i32; 3], _h: i32, _v: i32, out: &mut Vec<ContainerFacts>) {
        out.extend(self.chests.borrow().iter().cloned());
    }
    fn container_at(&self, pos: [i32; 3]) -> Option<ContainerFacts> {
        self.chests.borrow().iter().find(|c| c.pos == pos).cloned()
    }
    fn container_holds(&self, pos: [i32; 3], item: Option<i32>) -> bool {
        self.looks.set(self.looks.get() + 1);
        let stacks = self.stacks.borrow();
        let mut filled = stacks[self.place_of(pos)].iter().filter(|s| !s.is_empty());
        filled.any(|s| item.is_none_or(|i| s.item == i))
    }
}

fn mob(name: &str, pos: Vec3) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    spawned(new_mob(5, kind, pos, Rng::new(8)).unwrap())
}

fn item(name: &str, n: i32) -> ItemStack {
    ItemStack::new(magnetite_data::registries::ITEM.id(name).unwrap() as i32, n)
}

fn work(fx: &[Effect]) -> Vec<MobWork> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::MobWork(w)) => Some(*w),
            _ => None,
        })
        .collect()
}

#[test]
fn golem_weathers_then_turns_to_a_statue() {
    let w = World::new();
    let mut g = mob("minecraft:copper_golem", Vec3::new(0.5, 0.0, 0.5));
    let mut fx = Vec::new();
    g.tick_mob(&w, &mut fx);
    let next = g.golem_state().unwrap().next_weather_age;
    assert!((504_000..=552_000).contains(&next), "next {next}");
    for stage in 1..=3 {
        w.time
            .set(g.golem_state().unwrap().next_weather_age.max(w.time.get()));
        w.now.set(w.now.get() + 1);
        g.tick_mob(&w, &mut fx);
        assert_eq!(g.golem_weather(), stage);
    }
    assert_eq!(g.golem_state().unwrap().next_weather_age, 0);
    assert_eq!(
        g.voice(crate::mob::voice::Voice::Hurt),
        Some("minecraft:entity.copper_golem_oxidized.hurt")
    );
    let mut statue = false;
    for _ in 0..5000 {
        w.now.set(w.now.get() + 1);
        let mut fx = Vec::new();
        g.tick_mob(&w, &mut fx);
        if work(&fx)
            .iter()
            .any(|x| matches!(x, MobWork::Statue { golem: 5, .. }))
        {
            statue = true;
            break;
        }
    }
    assert!(statue, "an oxidized golem never became a statue");
}

#[test]
fn wax_stops_weathering_and_axe_and_lightning_scrape() {
    let w = World::new();
    let mut g = mob("minecraft:copper_golem", Vec3::new(0.5, 0.0, 0.5));
    assert!(g.set_golem_waxed(true));
    assert!(!g.set_golem_waxed(true));
    w.time.set(10_000_000);
    let mut fx = Vec::new();
    g.tick_mob(&w, &mut fx);
    assert_eq!(g.golem_weather(), 0);
    assert_eq!(g.golem_state().unwrap().next_weather_age, WAXED);
    assert!(g.set_golem_waxed(false));
    g.set_golem_weather(2);
    assert!(g.scrape_golem());
    assert_eq!(g.golem_weather(), 1);
    let bolt = |n: u64| uuid::Uuid::from_u64_pair(7, n);
    g.set_golem_weather(3);
    g.golem_struck(bolt(1));
    g.golem_struck(bolt(1));
    assert_eq!(g.golem_weather(), 2, "one stage for each bolt");
    g.set_golem_waxed(true);
    g.golem_struck(bolt(2));
    assert_eq!(g.golem_weather(), 2, "wax protects it");
    g.set_golem_waxed(false);
    for n in 3..6 {
        g.golem_struck(bolt(n));
    }
    assert_eq!(g.golem_weather(), 0);
    assert!(!g.scrape_golem());
}

#[test]
fn golem_carries_items_from_a_copper_chest_to_a_chest() {
    let mut w = World::new();
    w.chest(
        "minecraft:copper_chest",
        [4, 0, 0],
        vec![item("cobblestone", 40)],
    );
    w.chest("minecraft:chest", [-4, 0, 0], Vec::new());
    let mut g = mob("minecraft:copper_golem", Vec3::new(0.5, 0.0, 0.5));
    let mut seen = Vec::new();
    for _ in 0..1500 {
        w.now.set(w.now.get() + 1);
        let mut fx = Vec::new();
        g.tick_mob(&w, &mut fx);
        for x in work(&fx) {
            w.carry(&mut g, x);
            seen.push(x);
        }
        if seen.iter().any(|x| matches!(x, MobWork::ChestPut { .. })) {
            break;
        }
    }
    let opened = seen.iter().any(|x| {
        matches!(
            x,
            MobWork::ChestLid {
                pos: [4, 0, 0],
                open: true,
                ..
            }
        )
    });
    assert!(opened, "the copper chest lid never opened, saw {seen:?}");
    assert!(
        seen.iter()
            .any(|x| matches!(x, MobWork::ChestTake { pos: [4, 0, 0], .. })),
        "no items taken, saw {seen:?}"
    );
    assert!(
        seen.iter().any(|x| matches!(
            x,
            MobWork::ChestPut {
                pos: [-4, 0, 0],
                ..
            }
        )),
        "no items put away, saw {seen:?}"
    );
    let stacks = w.stacks.borrow();
    let count = |pos| stacks[w.place_of(pos)][0].count;
    assert_eq!(count([-4, 0, 0]), 16, "a golem carries sixteen at most");
    assert_eq!(count([4, 0, 0]), 24);
    assert!(
        w.looks.get() <= 8,
        "a golem looks into a chest at the start and the end of its work, not {} times",
        w.looks.get()
    );
}

#[test]
fn a_waiting_golem_does_not_look_into_chests() {
    let mut w = World::new();
    w.chest(
        "minecraft:copper_chest",
        [2, 0, 0],
        vec![item("cobblestone", 40)],
    );
    w.chests.borrow_mut()[0].viewers = 1;
    let mut g = mob("minecraft:copper_golem", Vec3::new(0.5, 0.0, 0.5));
    let mut run = |w: &World| {
        let mut fx = Vec::new();
        for _ in 0..200 {
            w.now.set(w.now.get() + 1);
            g.tick_mob(w, &mut fx);
        }
        work(&fx)
    };
    assert!(run(&w).is_empty());
    assert_eq!(w.looks.get(), 0);
    w.chests.borrow_mut()[0].viewers = 0;
    let takes = |x: &MobWork| matches!(x, MobWork::ChestTake { .. });
    assert!(run(&w).iter().any(takes), "its turn came");
}

// Runs a golem next to a full copper chest or with an item next to a chest.
fn busy_golem(holds: bool) -> Vec<MobWork> {
    let mut w = World::new();
    let name = if holds { "chest" } else { "copper_chest" };
    w.chest(
        &format!("minecraft:{name}"),
        [2, 0, 0],
        vec![item("cobblestone", 40)],
    );
    let mut g = mob("minecraft:copper_golem", Vec3::new(0.5, 0.0, 0.5));
    if holds {
        g.set_equipment(MAINHAND, item("dirt", 4));
    }
    let mut fx = Vec::new();
    for _ in 0..400 {
        w.now.set(w.now.get() + 1);
        g.tick_mob(&w, &mut fx);
    }
    work(&fx)
}

#[test]
fn plugins_choose_the_chests_and_items_of_golems() {
    use crate::plugin_hooks::{CANCELLED, fake, ids};
    let takes = |w: &MobWork| matches!(w, MobWork::ChestTake { .. });
    let puts = |w: &MobWork| matches!(w, MobWork::ChestPut { .. });
    fake::listen();
    fake::fired();
    assert!(busy_golem(false).iter().any(takes));
    assert!(fake::fired().iter().any(|f| f.0 == ids::GOLEM_TARGET));
    fake::answer(ids::GOLEM_TARGET, vec![CANCELLED]);
    assert!(busy_golem(false).is_empty());
    fake::clear_answers();
    // Dirt does not belong to cobblestone.
    assert!(!busy_golem(true).iter().any(puts));
    assert!(fake::fired().iter().any(|f| f.0 == ids::GOLEM_SORT));
    fake::answer_with(ids::GOLEM_SORT, 0, |p| {
        p.int(1);
    });
    assert!(busy_golem(true).iter().any(puts));
    fake::clear_answers();
}

#[test]
fn golem_rests_when_no_chest_is_near() {
    let w = World::new();
    let mut g = mob("minecraft:copper_golem", Vec3::new(0.5, 0.0, 0.5));
    let mut fx = Vec::new();
    for _ in 0..200 {
        w.now.set(w.now.get() + 1);
        g.tick_mob(&w, &mut fx);
    }
    assert!(work(&fx).is_empty());
    assert!(g.golem_state().unwrap().transport_cooldown > 0);
}

#[test]
fn put_into_stacks_then_fills_empty_slots() {
    let mut items = vec![item("cobblestone", 60), ItemStack::empty(), item("dirt", 1)];
    let left = put_into(&mut items, item("cobblestone", 10));
    assert!(left.is_empty());
    assert_eq!(items[0].count, 64);
    assert_eq!(items[1].count, 6);
    let mut full = vec![item("cobblestone", 64)];
    let left = put_into(&mut full, item("dirt", 3));
    assert_eq!(left.count, 3);
}

#[test]
fn wolf_armor_takes_the_hit_cracks_and_breaks() {
    let mut wolf = mob("minecraft:wolf", Vec3::new(0.5, 0.0, 0.5));
    wolf.set_equipment(BODY, item("wolf_armor", 1));
    let health = wolf.mob().unwrap().health;
    let mut fx = Vec::new();
    let hit = DamageSource::mob_attack(9, Vec3::new(2.0, 0.0, 0.5));
    wolf.hurt(&hit, 3.5, 1, &mut fx);
    assert_eq!(
        wolf.mob().unwrap().health,
        health,
        "the wolf itself was hurt"
    );
    let armor = wolf.equipment(BODY);
    assert_eq!(crate::item_info::damage(&armor), 4);
    let crack = |fx: &[Effect]| {
        fx.iter().any(|f| match f {
            Effect::Sound { packet, .. } => {
                let mut r = packet.as_slice();
                let _ = magnetite_protocol::read_varint(&mut r);
                <magnetite_protocol::packets::play::Sound as magnetite_protocol::Decode>::decode(
                    &mut r,
                )
                .ok()
                .is_some_and(|s| {
                    matches!(&s.sound, magnetite_protocol::types::Holder::Reference(id)
                        if magnetite_data::registries::SOUND_EVENT.name(*id as u32)
                            == Some("minecraft:item.wolf_armor.crack"))
                })
            }
            _ => false,
        })
    };
    assert!(crack(&fx), "crossing to low cracks made no sound");
    // Magic gets past the armor once the hurt cooldown is over.
    wolf.mob_mut().unwrap().damage_cooldown = 0;
    let mut fx = Vec::new();
    wolf.hurt(&DamageSource::plain("minecraft:magic"), 2.0, 40, &mut fx);
    assert!(wolf.mob().unwrap().health < health);
    // Enough damage breaks it.
    wolf.mob_mut().unwrap().damage_cooldown = 0;
    let mut fx = Vec::new();
    wolf.hurt(&hit, 100.0, 80, &mut fx);
    assert!(wolf.equipment(BODY).is_empty());
    assert!(fx.iter().any(|f| matches!(f, Effect::Tracking { .. })));
}

#[test]
fn scutes_mend_the_armor_of_a_sitting_wolf() {
    let mut wolf = mob("minecraft:wolf", Vec3::new(0.5, 0.0, 0.5));
    let mut armor = item("wolf_armor", 1);
    crate::enchant_fx::set_damage(&mut armor, 30);
    wolf.set_equipment(BODY, armor);
    let mut fx = Vec::new();
    assert!(!wolf.repair_wolf_armor(&item("armadillo_scute", 1), &mut fx));
    wolf.sit(true);
    assert!(!wolf.repair_wolf_armor(&item("bone", 1), &mut fx));
    assert!(wolf.repair_wolf_armor(&item("armadillo_scute", 1), &mut fx));
    assert_eq!(crate::item_info::damage(&wolf.equipment(BODY)), 22);
    assert_eq!(crackiness(0, 64), 0);
    assert_eq!(crackiness(4, 64), 1);
    assert_eq!(crackiness(30, 64), 2);
    assert_eq!(crackiness(50, 64), 3);
}

#[test]
fn trap_horse_springs_when_a_player_comes() {
    let mut w = World::new();
    let mut h = mob("minecraft:skeleton_horse", Vec3::new(0.5, 0.0, 0.5));
    h.set_horse_trap(true);
    assert!(h.is_horse_trap());
    let mut fx = Vec::new();
    w.now.set(1);
    h.tick_mob(&w, &mut fx);
    assert!(work(&fx).is_empty());
    w.player = Some(NearPlayer {
        id: 30,
        pos: Vec3::new(6.0, 0.0, 0.5),
        eye_height: 1.62,
        attackable: true,
    });
    for t in 2..5 {
        w.now.set(t);
        h.tick_mob(&w, &mut fx);
    }
    assert_eq!(work(&fx), vec![MobWork::SkeletonTrap { horse: 5 }]);
    assert!(!h.is_horse_trap());
    let mut tag = magnetite_nbt::Compound::new();
    h.set_horse_trap(true);
    h.save_mob(&mut tag);
    let mut back = mob("minecraft:skeleton_horse", Vec3::ZERO);
    back.load_mob(&tag);
    assert!(back.is_horse_trap());
}

#[test]
fn unsprung_trap_vanishes_after_its_life() {
    let w = World::new();
    let mut h = mob("minecraft:skeleton_horse", Vec3::new(0.5, 0.0, 0.5));
    h.set_horse_trap(true);
    let mut fx = Vec::new();
    for t in 0..=super::horse_trap::TRAP_MAX_LIFE as u64 + 1 {
        w.now.set(t);
        h.tick_mob(&w, &mut fx);
        if h.removed {
            break;
        }
    }
    assert!(h.removed, "the trap never went away");
}
