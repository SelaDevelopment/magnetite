// Unit tests of bats and puffer fish and striders and other animals with their events.

use super::new_mob;
use crate::HitNote;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{Answer, CANCELLED, fake, ids};
use magnetite_data::blocks::default_state;
use std::cell::Cell;

const PLAYER: i32 = 9;

// A flat world with one player who may be away.
#[derive(Default)]
struct World {
    blocks: TestWorld,
    player: Cell<Option<Vec3>>,
    friends: bool,
}

impl World {
    fn near() -> Self {
        let w = Self::default();
        w.player.set(Some(Vec3::new(1.2, 0.0, 0.5)));
        w
    }
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for World {
    fn tick(&self) -> u64 {
        0
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player(PLAYER)
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        let pos = self.player.get().filter(|_| id == PLAYER)?;
        Some(NearPlayer {
            id,
            pos,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        let kind = magnetite_data::entities::by_name("player").unwrap().id;
        out.extend(self.player.get().map(|pos| NearEntity {
            id: PLAYER,
            kind,
            size: crate::Size::of_id(kind),
            pos,
            alive: true,
            attackable: true,
            is_player: true,
            love: false,
            adult: true,
        }));
    }
    fn teams_allow(&self, _: i32, _: i32) -> bool {
        !self.friends
    }
}

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).unwrap());
    e.on_ground = true;
    e
}

// Ticks a mob that never leaves its place.
fn pinned(e: &mut Entity<()>, w: &World, ticks: u32) -> Vec<Effect> {
    let at = e.pos;
    let mut fx = Vec::new();
    for _ in 0..ticks {
        e.tick_mob(w, &mut fx);
        e.pos = at;
    }
    fx
}

// A reader past the entity of the first event of a kind.
fn first(kind: u16) -> Answer {
    let fired = fake::fired();
    let (_, payload) = fired.iter().find(|(k, _)| *k == kind).expect("no event");
    let mut r = fake::read(payload);
    r.int();
    r.str();
    for _ in 0..3 {
        r.double();
    }
    r
}

fn refuse(kind: u16) {
    fake::answer(kind, vec![CANCELLED]);
}

fn stings(fx: &[Effect]) -> Vec<(i32, i32)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Sting { target, state, .. }) => Some((*target, *state)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_bat_hangs_until_its_roof_goes_or_a_player_comes() {
    fake::listen();
    let mut w = World::default();
    let stone = default_state("stone").unwrap();
    w.blocks.blocks.insert([0, 1, 0], stone);
    let mut bat = mob("bat");
    assert!(bat.bat_rests(), "a new bat hangs");
    pinned(&mut bat, &w, 50);
    assert!(bat.bat_rests(), "nothing wakes it");
    w.player.set(Some(Vec3::new(2.2, 0.0, 0.5)));
    refuse(ids::BAT_SLEEP);
    fake::fired();
    pinned(&mut bat, &w, 1);
    assert_eq!(first(ids::BAT_SLEEP).int(), Some(1));
    assert!(bat.bat_rests(), "a plugin keeps it asleep");
    fake::clear_answers();
    let fx = pinned(&mut bat, &w, 1);
    assert!(!bat.bat_rests());
    let took_off = |f: &Effect| matches!(f, Effect::Game(GameOp::LevelEvent { event: 1025, .. }));
    assert!(fx.iter().any(took_off));
    // Without a roof it wakes on its own.
    let mut other = mob("bat");
    pinned(&mut other, &World::default(), 1);
    assert!(!other.bat_rests());
}

#[test]
fn a_flying_bat_finds_a_roof_to_rest_under() {
    fake::listen();
    let mut w = World::default();
    let stone = default_state("stone").unwrap();
    w.blocks.blocks.insert([0, 1, 0], stone);
    let mut bat = mob("bat");
    bat.summon_awake();
    refuse(ids::BAT_SLEEP);
    pinned(&mut bat, &w, 3000);
    assert!(!bat.bat_rests(), "a plugin keeps it awake");
    assert_eq!(first(ids::BAT_SLEEP).int(), Some(0));
    fake::clear_answers();
    let rests = (0..3000).any(|_| {
        pinned(&mut bat, &w, 1);
        bat.bat_rests()
    });
    assert!(rests);
}

#[test]
fn hurting_wakes_a_bat() {
    let mut bat = mob("bat");
    let hit = DamageSource::player_attack(PLAYER, Vec3::ZERO);
    assert!(bat.hurt(&hit, 1.0, 1, &mut Vec::new()));
    assert!(!bat.bat_rests());
}

#[test]
fn a_puffer_fish_grows_near_a_player_and_shrinks_later() {
    fake::listen();
    let w = World::near();
    let mut fish = mob("pufferfish");
    refuse(ids::PUFF);
    let fx = pinned(&mut fish, &w, 10);
    assert_eq!(first(ids::PUFF).int(), Some(1));
    assert_eq!(fish.puff_state(), 0, "a plugin keeps it small");
    assert!(stings(&fx).is_empty());
    fake::clear_answers();
    pinned(&mut fish, &w, 10);
    assert_eq!(fish.puff_state(), 1);
    let fx = pinned(&mut fish, &w, 60);
    assert_eq!(fish.puff_state(), 2);
    assert!(stings(&fx).contains(&(PLAYER, 2)));
    w.player.set(None);
    pinned(&mut fish, &w, 80);
    assert_eq!(fish.puff_state(), 1);
    pinned(&mut fish, &w, 80);
    assert_eq!(fish.puff_state(), 0);
}

#[test]
fn a_puffer_fish_spares_its_own_team() {
    let mut w = World::near();
    w.friends = true;
    let mut fish = mob("pufferfish");
    let fx = pinned(&mut fish, &w, 80);
    assert_eq!(fish.puff_state(), 2);
    assert!(stings(&fx).is_empty());
}

#[test]
fn a_strider_shivers_away_from_lava() {
    fake::listen();
    let mut w = World::default();
    let mut strider = mob("strider");
    refuse(ids::STRIDER_COLD);
    pinned(&mut strider, &w, 3);
    assert_eq!(first(ids::STRIDER_COLD).int(), Some(1));
    assert!(!strider.strider_cold(), "a plugin keeps it warm");
    fake::clear_answers();
    let speed = |e: &Entity<()>| e.mob_attribute("movement_speed").unwrap().1;
    let warm = speed(&strider);
    pinned(&mut strider, &w, 3);
    assert!(strider.strider_cold());
    assert!(speed(&strider) < warm);
    let lava = default_state("lava").unwrap();
    w.blocks.blocks.insert([0, -1, 0], lava);
    pinned(&mut strider, &w, 3);
    assert!(!strider.strider_cold());
    assert_eq!(speed(&strider), warm);
}

#[test]
fn only_mounts_with_chests_drop_them() {
    let chests = |e: &mut Entity<()>| {
        let mut out = Vec::new();
        e.mount_loot(&mut out);
        e.lose_mount_items();
        out.len()
    };
    let mut strider = mob("strider");
    strider.set_strider_cold(true);
    assert_eq!(chests(&mut strider), 0, "shivering is no chest");
    assert!(strider.strider_cold());
    let mut axolotl = mob("axolotl");
    axolotl.hurt(&DamageSource::generic_kill(), 10.0, 1, &mut Vec::new());
    assert_eq!(chests(&mut axolotl), 0, "playing dead is no chest");
    let mut donkey = mob("donkey");
    donkey.set_strider_cold(true);
    assert_eq!(chests(&mut donkey), 1);
}

#[test]
fn a_second_hit_only_counts_for_what_it_adds() {
    let mut pig = mob("pig");
    let hit = DamageSource::mob_attack(PLAYER, Vec3::ZERO);
    let mut strike = |size: f32| {
        let before = pig.mob().unwrap().health;
        let counted = pig.hurt(&hit, size, 1, &mut Vec::new());
        (counted, before - pig.mob().unwrap().health)
    };
    assert_eq!(strike(3.0), (true, 3.0));
    assert_eq!(strike(3.0), (false, 0.0));
    assert_eq!(strike(5.0), (true, 2.0));
    assert_eq!(strike(90.0), (true, 5.0));
    assert_eq!(strike(90.0), (false, 0.0), "it is dead");
}

#[test]
fn a_golden_dandelion_locks_and_frees_the_age_of_a_baby() {
    let w = World::default();
    let mut pig = mob("pig");
    assert!(!pig.takes_golden_dandelion(), "a grown pig ignores it");
    pig.apply_age(-100);
    assert!(pig.takes_golden_dandelion());
    pig.toggle_age_lock(&mut Vec::new());
    assert!(pig.age_locked());
    assert!(!pig.takes_golden_dandelion(), "it waits for the particles");
    pinned(&mut pig, &w, 300);
    assert!(pig.is_young());
    assert!(pig.takes_golden_dandelion());
    pig.toggle_age_lock(&mut Vec::new());
    assert!(!pig.age_locked());
    pig.apply_age(-100);
    pinned(&mut pig, &w, 120);
    assert!(!pig.is_young());
}

#[test]
fn a_bullet_makes_an_open_shulker_leave_another_one() {
    fake::listen();
    let w = World::default();
    let children = |open: bool| {
        let mut made = 0;
        for seed in 0..60 {
            let mut shulker = mob("shulker");
            shulker.rng = Rng::new(seed);
            shulker.set_peek(if open { 100 } else { 0 }, &mut Vec::new());
            let bullet = DamageSource {
                note: HitNote {
                    bullet: true,
                    ..HitNote::default()
                },
                ..DamageSource::projectile("minecraft:mob_projectile", Some(5), false, Vec3::ZERO)
            };
            let mut fx = Vec::new();
            shulker.hurt(&bullet, 1.0, 1, &mut fx);
            shulker.tick_mob(&w, &mut fx);
            let born =
                |f: &&Effect| matches!(f, Effect::Spawn(s) if s.kind.name == "minecraft:shulker");
            made += fx.iter().filter(born).count();
        }
        made
    };
    assert!(children(true) > 0);
    assert!(
        fake::fired()
            .iter()
            .any(|(k, _)| *k == ids::SHULKER_DUPLICATE)
    );
    assert_eq!(children(false), 0, "a closed one stays");
    refuse(ids::SHULKER_DUPLICATE);
    assert_eq!(children(true), 0, "a plugin forbids it");
    fake::clear_answers();
}

#[test]
fn plugins_see_and_stop_horse_jumps() {
    fake::listen();
    let mut horse = mob("horse");
    refuse(ids::HORSE_JUMP);
    horse.horse_start_jump(90, &mut Vec::new());
    assert_eq!(first(ids::HORSE_JUMP).double(), Some(1.0));
    assert!(!horse.immobile());
    fake::clear_answers();
    horse.horse_start_jump(0, &mut Vec::new());
    assert!(!horse.immobile());
    horse.horse_start_jump(45, &mut Vec::new());
    assert!(horse.immobile(), "it rears for the jump");
    assert!((first(ids::HORSE_JUMP).double().unwrap() - 0.6).abs() < 1e-6);
}

#[test]
fn an_elder_guardian_curses_once_a_minute() {
    let w = World::default();
    let mut elder = mob("elder_guardian");
    let fx = pinned(&mut elder, &w, 2400);
    let curse = |f: &&Effect| matches!(f, Effect::Game(GameOp::ElderCurse { mob: 1 }));
    assert_eq!(fx.iter().filter(curse).count(), 2);
    elder.m().x.no_ai = true;
    let fx = pinned(&mut elder, &w, 2400);
    assert_eq!(fx.iter().filter(curse).count(), 0);
}

#[test]
fn fireproof_mobs_take_no_harm_from_lava() {
    let lava = DamageSource::named("lava");
    let fall = DamageSource::named("fall");
    for (name, burns, falls) in [
        ("strider", false, true),
        ("zombified_piglin", false, true),
        ("blaze", false, false),
        ("creaking", true, true),
        ("cow", true, true),
    ] {
        let hurt = |src: &DamageSource| mob(name).hurt(src, 1.0, 100, &mut Vec::new());
        assert_eq!(hurt(&lava), burns, "{name} in lava");
        assert_eq!(hurt(&fall), falls, "{name} after a fall");
    }
    let mut bound = mob("creaking");
    bound.set_creaking_home([0, 64, 0]);
    assert!(bound.fireproof());
}
