// Unit tests of copper golem weathering and chest work, wolf armor and the skeleton horse trap.

use super::copper_golem::MobWork;
use crate::entity::{
    ContainerFacts, Effect, Entity, GameOp, Level, NearEntity, NearPlayer, spawned,
};
use crate::math::{Aabb, Rng, Vec3};
use crate::mob::equip::MAINHAND;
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
