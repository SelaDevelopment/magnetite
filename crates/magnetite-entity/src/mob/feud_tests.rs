// Unit tests of the feuds of piglins and hoglins.

use super::*;
use crate::entity::{NearEntity, NearPlayer};
use crate::math::Aabb;
use crate::mob::goals::GoalSelector;
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use crate::spawned;
use std::cell::{Cell, RefCell};
use std::convert::Infallible;

const ME: i32 = 1;
const PLAYER_ID: i32 = 9;

#[derive(Clone, Copy)]
struct Actor {
    id: i32,
    kind: &'static str,
    pos: Vec3,
    health: f32,
    adult: bool,
}

/// A flat nether with other mobs and players.
#[derive(Default)]
struct Waste {
    blocks: TestWorld,
    now: Cell<u64>,
    actors: RefCell<Vec<Actor>>,
    gold: Cell<bool>,
    holds: Cell<i32>,
    every: Cell<bool>,
}

impl Waste {
    fn add(&self, id: i32, kind: &'static str, x: f64) {
        self.actors.borrow_mut().push(Actor {
            id,
            kind,
            pos: Vec3::new(x, 0.0, 0.5),
            health: 20.0,
            adult: true,
        });
    }

    fn actor(&self, id: i32) -> Option<Actor> {
        self.actors.borrow().iter().find(|a| a.id == id).copied()
    }

    // Runs the feuds for some ticks.
    fn run(&self, e: &mut Entity<Infallible>, ticks: u64) -> Vec<GameOp> {
        let mut fx = Vec::new();
        for _ in 0..ticks {
            self.now.set(self.now.get() + 1);
            e.feud_tick(self, &mut fx);
        }
        ops(&fx)
    }

    // Runs whole ticks of the mob.
    fn live(&self, e: &mut Entity<Infallible>, ticks: u64) -> Vec<GameOp> {
        let mut fx = Vec::new();
        for _ in 0..ticks {
            self.now.set(self.now.get() + 1);
            e.tick_mob(self, &mut fx);
        }
        ops(&fx)
    }
}

fn ops(fx: &[Effect]) -> Vec<GameOp> {
    let game = |f: &Effect| match f {
        Effect::Game(op) => Some(*op),
        _ => None,
    };
    fx.iter().filter_map(game).collect()
}

fn type_id(kind: &str) -> u32 {
    let name = format!("minecraft:{kind}");
    magnetite_data::entities::by_name(&name).expect("type").id
}

fn near(a: &Actor) -> NearPlayer {
    NearPlayer {
        id: a.id,
        pos: a.pos,
        eye_height: 1.5,
        attackable: a.health > 0.0,
    }
}

impl BlockView for Waste {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Waste {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player(PLAYER_ID)
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        let a = self.actor(id).filter(|a| a.kind == "player")?;
        Some(near(&a))
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.actor(id).map(|a| near(&a))
    }
    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        for a in self.actors.borrow().iter() {
            let n = NearEntity {
                id: a.id,
                kind: type_id(a.kind),
                size: crate::size::Size {
                    width: 0.6,
                    height: 1.9,
                    eye: 1.5,
                    shell: None,
                },
                pos: a.pos,
                alive: a.health > 0.0,
                attackable: true,
                is_player: a.kind == "player",
                love: false,
                adult: a.adult,
            };
            if n.bbox().intersects(area) {
                out.push(n);
            }
        }
    }
    fn kind_of(&self, id: i32) -> Option<u32> {
        self.actor(id).map(|a| type_id(a.kind))
    }
    fn place_of(&self, id: i32) -> Option<(Vec3, u32)> {
        self.actor(id).map(|a| (a.pos, type_id(a.kind)))
    }
    fn health_of(&self, id: i32) -> Option<f32> {
        self.actor(id).map(|a| a.health)
    }
    fn uuid_of(&self, id: i32) -> Option<Uuid> {
        self.actor(id).map(|a| Uuid::from_u128(a.id as u128))
    }
    fn find_uuid(&self, _near: Vec3, uuid: Uuid) -> Option<i32> {
        let all = self.actors.borrow();
        all.iter()
            .map(|a| a.id)
            .find(|id| self.uuid_of(*id) == Some(uuid))
    }
    fn wears_gold(&self, _id: i32) -> bool {
        self.gold.get()
    }
    fn universal_anger(&self) -> bool {
        self.every.get()
    }
    fn holds(&self, id: i32, test: &dyn Fn(i32) -> bool) -> bool {
        id == PLAYER_ID && test(self.holds.get())
    }
}

fn mob(name: &str) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(&format!("minecraft:{name}")).expect("type");
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(new_mob(ME, kind, at, Rng::new(5)).expect("mob"));
    e.on_ground = true;
    e.m().x.persistent = true;
    e
}

// A wall with one oak door in the way to the east.
fn walled(open: bool) -> Waste {
    let state = |name: &str, with: &[(&str, &str)]| {
        let block = magnetite_data::blocks::by_name(name).expect("a block");
        block.state_with(with).expect("a state")
    };
    let mut w = Waste::default();
    for z in -20..=20 {
        for y in 0..4 {
            w.blocks.blocks.insert([3, y, z], state("stone", &[]));
        }
    }
    let swing = if open { "true" } else { "false" };
    for (y, half) in [(0, "lower"), (1, "upper")] {
        let door = [("facing", "east"), ("open", swing), ("half", half)];
        w.blocks.blocks.insert([3, y, 0], state("oak_door", &door));
    }
    w
}

fn swings(found: &[GameOp], opens: bool) -> bool {
    let door = [3, 0, 0];
    found.iter().any(
        |op| matches!(op, GameOp::DoorOpen { pos, open, by: ME } if *pos == door && *open == opens),
    )
}

#[test]
fn grudges_and_homes_survive_a_save() {
    let w = Waste::default();
    w.add(4, "wither_skeleton", 6.5);
    let mut e = mob("piglin_brute");
    w.run(&mut e, 20);
    e.hear(Call::Attack(4));
    w.run(&mut e, 1);
    assert!(e.resents());
    let tag = crate::nbt::entity_to_nbt(&e).expect("a save");
    let kind = "minecraft:piglin_brute";
    let mut back = crate::nbt::entity_from_nbt(kind, e.pos, &tag, ME).expect("a brute");
    let (was, now) = (e.feud().unwrap(), back.feud().unwrap());
    assert_eq!(was.home, now.home);
    let (was, now) = (was.angry.unwrap(), now.angry.unwrap());
    assert_eq!((was.uuid, was.left), (now.uuid, now.left));
    w.run(&mut back, 20);
    assert_eq!(back.feud().unwrap().angry.map(|g| g.id), Some(4));
}

#[test]
fn plugins_keep_a_door_shut_for_piglins() {
    fake::listen();
    fake::answer(ids::PHYSICAL, vec![CANCELLED]);
    let shut = walled(false);
    let mut e = mob("piglin");
    e.m().nav.opens_doors = true;
    e.m().goals = GoalSelector::default();
    let there = Vec3::new(9.5, 0.0, 0.5);
    assert!(crate::mob::nav::move_to(&mut e, &shut, there, 0.6));
    let found = shut.live(&mut e, 120);
    assert!(!swings(&found, true));
    assert!(fake::fired().iter().any(|f| f.0 == ids::PHYSICAL));
    fake::clear_answers();
}
