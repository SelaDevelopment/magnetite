// Unit tests of the spear goal of zombies, the approach, the charge and the retreat.

use super::super::{equip, new_mob};
use crate::entity::{Effect, Entity, GameOp, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_protocol::types::ItemStack;
use std::cell::Cell;

const PREY: i32 = 99;

struct Field {
    world: TestWorld,
    now: Cell<u64>,
    prey: Vec3,
}

impl BlockView for Field {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.world.block(x, y, z)
    }
}

impl Level for Field {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        self.player(PREY)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        (id == PREY).then_some(NearPlayer {
            id,
            pos: self.prey,
            eye_height: 1.62,
            attackable: true,
        })
    }
}

fn field(prey: Vec3) -> Field {
    Field {
        world: TestWorld::default(),
        now: Cell::new(0),
        prey,
    }
}

fn zombie(kind: &str, held: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(kind).unwrap();
    let mut e = spawned(new_mob(7, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(4)).unwrap());
    e.on_ground = true;
    let id = magnetite_data::registries::ITEM.id(held).unwrap();
    e.set_equipment(equip::MAINHAND, ItemStack::new(id as i32, 1));
    e.mob_mut().unwrap().x.target = Some(PREY);
    e
}

fn run(e: &mut Entity<()>, f: &Field, ticks: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        f.now.set(f.now.get() + 1);
        e.tick_mob(f, &mut fx);
    }
    fx
}

// Ticks of use the game was told about, in order.
fn charges(fx: &[Effect]) -> Vec<i32> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Charge { mob: 7, used }) => Some(*used),
            _ => None,
        })
        .collect()
}

#[test]
fn a_zombie_raises_its_spear_within_ten_blocks() {
    let mut f = field(Vec3::new(30.5, 0.0, 0.5));
    let mut z = zombie("zombie", "iron_spear");
    let fx = run(&mut z, &f, 20);
    assert!(charges(&fx).is_empty(), "the target is too far off");
    assert!(z.pos.x > 0.5, "it walks closer meanwhile");
    assert!(!z.using_item());
    f.prey = z.pos + Vec3::new(8.0, 0.0, 0.0);
    let fx = run(&mut z, &f, 10);
    let used = charges(&fx);
    assert!(!used.is_empty());
    assert!(z.using_item());
    let counted: Vec<i32> = (0..used.len() as i32).collect();
    assert_eq!(used, counted, "every tick counts once from zero");
}

#[test]
fn it_lowers_the_spear_when_the_hand_changes() {
    let f = field(Vec3::new(6.5, 0.0, 0.5));
    let mut z = zombie("zombie", "iron_spear");
    run(&mut z, &f, 10);
    assert!(z.using_item());
    let sword = magnetite_data::registries::ITEM.id("iron_sword").unwrap();
    z.set_equipment(equip::MAINHAND, ItemStack::new(sword as i32, 1));
    run(&mut z, &f, 4);
    assert!(!z.using_item());
    assert!(charges(&run(&mut z, &f, 10)).is_empty());
}

#[test]
fn it_runs_off_after_the_charge_and_comes_again() {
    let f = field(Vec3::new(4.5, 0.0, 0.5));
    let mut z = zombie("husk", "iron_spear");
    let fx = run(&mut z, &f, 1200);
    let starts = charges(&fx).iter().filter(|u| **u == 0).count();
    assert!(starts >= 2, "it charged {starts} times");
}

#[test]
fn only_walking_zombies_use_spears() {
    let key = |e: &Entity<()>| {
        let goals = e.mob().unwrap().goal_infos();
        goals
            .iter()
            .find(|g| g.key == "spear_use")
            .map(|g| g.priority)
    };
    assert_eq!(key(&zombie("zombie", "iron_spear")), Some(2));
    assert_eq!(key(&zombie("husk", "iron_spear")), Some(2));
    assert_eq!(key(&zombie("zombie_villager", "iron_spear")), Some(2));
    assert_eq!(key(&zombie("zombified_piglin", "iron_spear")), Some(1));
    assert_eq!(key(&zombie("drowned", "iron_spear")), None);
    let f = field(Vec3::new(4.5, 0.0, 0.5));
    let mut plain = zombie("zombie", "iron_sword");
    assert!(charges(&run(&mut plain, &f, 40)).is_empty());
}
