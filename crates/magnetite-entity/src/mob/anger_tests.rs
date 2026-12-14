// Unit tests of the lasting anger of neutral mobs.

use super::*;
use crate::entity::{DamageSource, NearEntity};
use crate::math::Rng;
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use std::cell::Cell;
use std::convert::Infallible;

const PLAYER: i32 = 9;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    player: Option<NearPlayer>,
    kin: Vec<i32>,
    universal: bool,
    difficulty: u8,
}

impl World {
    fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(100),
            player: Some(near_player(true)),
            kin: Vec::new(),
            universal: false,
            difficulty: 2,
        }
    }
}

fn near_player(attackable: bool) -> NearPlayer {
    NearPlayer {
        id: PLAYER,
        pos: Vec3::new(5.0, 0.0, 0.0),
        eye_height: 1.62,
        attackable,
    }
}

fn player_uuid() -> Uuid {
    Uuid::from_u128(9)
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
    fn nearest_attackable(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.nearest_player(pos, range).filter(|p| p.attackable)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|p| p.id == id)
    }
    fn uuid_of(&self, id: i32) -> Option<Uuid> {
        (id == PLAYER).then(player_uuid)
    }
    fn find_uuid(&self, _: Vec3, uuid: Uuid) -> Option<i32> {
        (uuid == player_uuid()).then_some(PLAYER)
    }
    fn difficulty(&self) -> u8 {
        self.difficulty
    }
    fn universal_anger(&self) -> bool {
        self.universal
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        let kind = magnetite_data::entities::by_name("zombified_piglin").unwrap();
        out.extend(self.kin.iter().map(|&id| NearEntity {
            id,
            kind: kind.id,
            size: crate::Size::of_id(kind.id),
            pos: Vec3::new(2.0, 0.0, 2.0),
            alive: true,
            attackable: true,
            is_player: false,
            love: false,
            adult: true,
        }));
    }
}

fn mob(name: &str) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = new_mob(1, kind, Vec3::ZERO, Rng::new(7)).unwrap();
    e.m().x.age = 0;
    e
}

fn strike(e: &mut Entity<Infallible>, w: &World) {
    let hit = DamageSource::mob_attack(PLAYER, Vec3::new(5.0, 0.0, 0.0));
    e.hurt(&hit, 1.0, w.now.get(), &mut Vec::new());
}

// One anger tick at the next game tick.
fn tick(e: &mut Entity<Infallible>, w: &World) -> Vec<Effect> {
    let mut fx = Vec::new();
    w.now.set(w.now.get() + 1);
    e.anger_tick(w, &mut fx);
    fx
}

fn speed(e: &Entity<Infallible>) -> f64 {
    e.mob_attribute("movement_speed").unwrap().1
}

#[test]
fn a_target_starts_anger_that_lasts_twenty_to_thirty_nine_seconds() {
    let w = World::new();
    let mut e = mob("zombified_piglin");
    let calm = speed(&e);
    e.m().x.target = Some(PLAYER);
    tick(&mut e, &w);
    let left = e.anger().unwrap().end - w.game_time();
    assert!((400..=780).contains(&left), "{left}");
    assert!(e.rages_at(PLAYER, player_uuid(), false, w.game_time()));
    tick(&mut e, &w);
    assert!(
        (speed(&e) - calm - BOOST).abs() < 1e-9,
        "anger makes it faster"
    );
    // Without a target the anger runs out and leaves nothing behind.
    e.m().x.target = None;
    let end = e.anger().unwrap().end as u64;
    w.now.set(end - 2);
    tick(&mut e, &w);
    assert!(e.raging(&w));
    tick(&mut e, &w);
    assert!(!e.raging(&w));
    assert!(!e.rages_at(PLAYER, player_uuid(), false, w.game_time()));
    tick(&mut e, &w);
    assert!((speed(&e) - calm).abs() < 1e-9);
}

#[test]
fn babies_do_not_run_faster_when_angry() {
    let w = World::new();
    let mut e = mob("zombified_piglin");
    e.apply_age(-1);
    let calm = speed(&e);
    e.m().x.target = Some(PLAYER);
    for _ in 0..3 {
        tick(&mut e, &w);
    }
    assert!((speed(&e) - calm).abs() < 1e-9);
}

#[test]
fn an_angry_piglin_hunts_its_player_again_and_leaves_creative_players_be() {
    let mut w = World::new();
    let mut e = mob("zombified_piglin");
    assert_eq!(e.anger_prey(&w), None, "a calm one hunts nobody");
    e.m().x.target = Some(PLAYER);
    tick(&mut e, &w);
    e.m().x.target = None;
    assert_eq!(e.anger_prey(&w), Some(PLAYER));
    w.difficulty = 0;
    assert_eq!(e.anger_prey(&w), None);
    w.difficulty = 2;
    w.player = Some(near_player(false));
    assert_eq!(e.anger_prey(&w), None);
    tick(&mut e, &w);
    assert!(!e.raging(&w), "a creative player ends the anger");
}

#[test]
fn the_first_sound_comes_within_a_second_and_the_kind_is_called_within_six() {
    let mut w = World::new();
    w.kin = vec![2, 3];
    let mut e = mob("zombified_piglin");
    e.m().x.target = Some(PLAYER);
    let (mut sounds, mut calls) = (Vec::new(), Vec::new());
    for at in 0..130 {
        for f in tick(&mut e, &w) {
            match f {
                Effect::Sound { .. } => sounds.push(at),
                Effect::AlertOthers { target, mobs, .. } => {
                    assert_eq!((target, mobs), (PLAYER, vec![2, 3]));
                    calls.push(at);
                }
                _ => {}
            }
        }
    }
    assert!(sounds.len() <= 1 && sounds.iter().all(|&t| t <= 20));
    assert_eq!(calls.len(), 1);
    assert!((80..=120).contains(&calls[0]), "{calls:?}");
}

#[test]
fn universal_anger_turns_a_hurt_piglin_and_its_kind_on_everyone() {
    let mut w = World::new();
    w.kin = vec![2];
    let mut e = mob("zombified_piglin");
    strike(&mut e, &w);
    assert!(!e.owes_universal_anger(&w), "the rule is off");
    w.universal = true;
    assert!(e.owes_universal_anger(&w));
    let mut fx = Vec::new();
    let mut goal = AngerGoal::Universal { kin: true };
    assert!(goal.can_use(&mut e, &w));
    goal.start(&mut e, &w, &mut fx);
    assert!(!goal.can_continue(&mut e, &w));
    assert!(
        fx.iter()
            .any(|f| matches!(f, Effect::Game(GameOp::UniversalAnger { mob: 2 })))
    );
    assert!(e.raging(&w));
    assert_eq!(e.m().x.target, None);
    let other = Uuid::from_u128(77);
    assert!(e.rages_at(50, other, true, w.game_time()));
    assert!(!e.rages_at(50, other, false, w.game_time()));
    assert_eq!(e.anger_prey(&w), Some(PLAYER));
}

#[test]
fn a_dead_player_is_forgiven_only_by_those_angry_at_it() {
    let w = World::new();
    let mut e = mob("iron_golem");
    e.m().x.target = Some(PLAYER);
    tick(&mut e, &w);
    e.forgive(Uuid::from_u128(77));
    assert!(e.raging(&w));
    e.forgive(player_uuid());
    assert!(!e.raging(&w));
    assert_eq!(e.m().x.target, None);
}

#[test]
fn anger_is_saved_and_a_wolf_shows_it() {
    let w = World::new();
    let mut e = mob("wolf");
    e.m().x.target = Some(PLAYER);
    tick(&mut e, &w);
    let end = e.anger().unwrap().end;
    assert_eq!(
        e.meta.get(wolf::DATA_ANGER_END_TIME.index),
        Some(&MetaValue::Long(end))
    );
    let tag = crate::nbt::entity_to_nbt(&e).unwrap();
    assert_eq!(tag.get("anger_end_time"), Some(&Tag::Long(end)));
    let mut back = mob("wolf");
    back.load_anger(&tag);
    assert_eq!(back.anger().unwrap().end, end);
    assert_eq!(back.anger_prey(&w), Some(PLAYER));
}

#[test]
fn a_bee_does_not_renew_its_anger() {
    let w = World::new();
    let mut e = mob("bee");
    e.m().x.target = Some(PLAYER);
    tick(&mut e, &w);
    let end = e.anger().unwrap().end;
    tick(&mut e, &w);
    assert_eq!(e.anger().unwrap().end, end);
    w.now.set(end as u64);
    tick(&mut e, &w);
    assert_eq!(e.m().x.target, None, "it gives up when the time is over");
}
