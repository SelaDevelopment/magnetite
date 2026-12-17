// Unit tests of hunting, sheltering and defending foxes.

use super::{CROUCHES, FACEPLANTED, INTERESTED, POUNCES};
use crate::entity::{
    DamageSource, Effect, Entity, Fights, GameOp, Level, NearEntity, NearPlayer, kind_name, spawned,
};
use crate::math::{Aabb, Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use std::cell::Cell;
use uuid::Uuid;

const PREY: i32 = 40;
const FRIEND: i32 = 50;
const FOE: i32 = 60;
const DEFENDS: i8 = i8::MIN;
const NAME: Uuid = Uuid::from_u128(5);

#[derive(Default)]
struct Field {
    blocks: TestWorld,
    now: Cell<u64>,
    crowd: Vec<NearEntity>,
    storm: bool,
    night: bool,
    // The sky shows east of here.
    roof: i32,
    dark: bool,
    hurt: bool,
}

impl BlockView for Field {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Field {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn entity(&self, id: i32) -> Option<NearEntity> {
        self.crowd.iter().find(|n| n.id == id).copied()
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.entity(id).map(|n| NearPlayer {
            id,
            pos: n.pos,
            eye_height: 0.5,
            attackable: true,
        })
    }
    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.crowd.iter().filter(|n| n.bbox().intersects(area)));
    }
    fn kind_of(&self, id: i32) -> Option<u32> {
        self.entity(id).map(|n| n.kind)
    }
    fn find_uuid(&self, _: Vec3, uuid: Uuid) -> Option<i32> {
        (uuid == NAME).then_some(FRIEND)
    }
    fn fights(&self, id: i32) -> Option<Fights> {
        let at = 1;
        Some(Fights {
            hurt: self
                .hurt
                .then_some((DamageSource::named("minecraft:mob_attack"), at)),
            hurt_by: (self.hurt && id == FRIEND).then_some((FOE, at)),
            victim: (id == FOE).then_some((FRIEND, at)),
            target: None,
        })
    }
    fn is_day(&self) -> bool {
        !self.night
    }
    fn thundering(&self) -> bool {
        self.storm
    }
    fn sees_sky(&self, x: i32, _: i32, _: i32) -> bool {
        x >= self.roof
    }
    fn light_at(&self, _: i32, _: i32, _: i32) -> i32 {
        if self.dark { 0 } else { 15 }
    }
}

fn near(id: i32, kind: &str, pos: Vec3) -> NearEntity {
    let kind = magnetite_data::entities::by_name(kind).expect("a type").id;
    NearEntity {
        id,
        kind,
        size: crate::Size::of_id(kind),
        pos,
        alive: true,
        attackable: true,
        is_player: kind_name(kind) == "minecraft:player",
        love: false,
        adult: true,
    }
}

fn fox(seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("fox").expect("a fox");
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(new_mob(7, kind, at, Rng::new(seed)).expect("a mob"));
    e.m().x.persistent = true;
    e.on_ground = true;
    e
}

// Runs a fox and collects the flags it had.
fn live(e: &mut Entity<()>, w: &Field, ticks: u64, fx: &mut Vec<Effect>) -> i8 {
    let mut seen = 0;
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, fx);
        seen |= e.fox_flags();
    }
    seen
}

fn bites(fx: &[Effect], of: i32) -> usize {
    let hit =
        |f: &&Effect| matches!(f, Effect::Game(GameOp::Melee { target, .. }) if *target == of);
    fx.iter().filter(hit).count()
}

#[test]
fn a_fox_sneaks_up_on_a_chicken_and_pounces() {
    let w = Field {
        crowd: vec![near(PREY, "chicken", Vec3::new(9.5, 0.0, 0.5))],
        ..Default::default()
    };
    let (mut e, mut fx) = (fox(3), Vec::new());
    let mut order = Vec::new();
    for _ in 0..600 {
        live(&mut e, &w, 1, &mut fx);
        let now = e.fox_flags() & (CROUCHES | INTERESTED | POUNCES);
        if order.last() != Some(&now) {
            order.push(now);
        }
        if bites(&fx, PREY) > 0 {
            break;
        }
    }
    let low = CROUCHES | INTERESTED;
    assert_eq!(order, [0, low, CROUCHES | POUNCES]);
    assert_eq!(bites(&fx, PREY), 1);
}

#[test]
fn a_missed_jump_ends_in_the_snow() {
    let snow = magnetite_data::blocks::default_state("snow").expect("snow");
    let mut stuck = false;
    for seed in 0..12 {
        let mut w = Field {
            crowd: vec![near(PREY, "rabbit", Vec3::new(9.5, 0.0, 0.5))],
            ..Default::default()
        };
        for x in -24..24 {
            for z in -24..24 {
                w.blocks.blocks.insert([x, 0, z], snow);
            }
        }
        let (mut e, mut fx) = (fox(seed), Vec::new());
        e.m().x.target = Some(PREY);
        for _ in 0..400 {
            live(&mut e, &w, 1, &mut fx);
            if e.fox_flags() & POUNCES != 0 {
                // The rabbit is gone before the fox lands.
                w.crowd[0].pos = Vec3::new(9.5, 0.0, 9.5);
            }
            if e.fox_flags() & FACEPLANTED != 0 {
                stuck = true;
                assert!(e.m().x.target.is_none());
                live(&mut e, &w, 60, &mut fx);
                assert_eq!(e.fox_flags() & FACEPLANTED, 0, "it pulls its head out");
                break;
            }
        }
    }
    assert!(stuck);
}

#[test]
fn a_fox_runs_under_a_roof_in_a_storm() {
    let shelters = |storm: bool, dark: bool| {
        let w = Field {
            storm,
            dark,
            roof: -2,
            ..Default::default()
        };
        (0..12).any(|seed| super::FoxGoal::shelter().can_use(&mut fox(seed), &w))
    };
    assert!(shelters(true, true));
    assert!(!shelters(false, true));
    assert!(!shelters(true, false), "it wants a dark place");
}

#[test]
fn a_fox_defends_those_it_trusts() {
    let mut w = Field {
        crowd: vec![
            near(FRIEND, "player", Vec3::new(3.5, 0.0, 0.5)),
            near(FOE, "zombie", Vec3::new(5.5, 0.0, 0.5)),
        ],
        night: true,
        ..Default::default()
    };
    let (mut e, mut fx) = (fox(4), Vec::new());
    e.fox_trust(NAME);
    live(&mut e, &w, 60, &mut fx);
    assert_eq!(e.m().x.target, None);
    w.hurt = true;
    w.now.set(1);
    let flags = live(&mut e, &w, 60, &mut fx);
    assert_eq!(e.m().x.target, Some(FOE));
    assert!(flags & DEFENDS != 0);
    live(&mut e, &w, 200, &mut fx);
    assert!(bites(&fx, FOE) > 0);
    // It calms down once the attacker is gone.
    w.crowd.truncate(1);
    live(&mut e, &w, 80, &mut fx);
    assert_eq!(e.fox_flags() & DEFENDS, 0);
}

#[test]
fn snow_foxes_want_fish_first() {
    let order = |snowy: bool| {
        let mut e = fox(1);
        let kind = magnetite_data::entity_data::fox::DATA_TYPE_ID.index;
        let value = magnetite_protocol::types::MetaValue::Int(i32::from(snowy));
        e.meta.set(kind, value);
        live(&mut e, &Field::default(), 3, &mut Vec::new());
        let goals = e.mob().expect("a mob").goal_infos();
        let hunts = goals.iter().filter(|g| g.key == "nearest_attackable");
        hunts.map(|g| g.priority).collect::<Vec<_>>()
    };
    assert_eq!(order(false), [4, 4, 6]);
    assert_eq!(order(true), [6, 6, 4]);
}
