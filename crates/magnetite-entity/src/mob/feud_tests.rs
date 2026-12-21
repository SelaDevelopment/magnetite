// Unit tests of the feuds of piglins and hoglins.

use super::*;
use crate::entity::{NearEntity, NearPlayer};
use crate::math::Aabb;
use crate::mob::goals::GoalSelector;
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use crate::ride::VehicleOp;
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

    fn change(&self, id: i32, with: impl Fn(&mut Actor)) {
        let mut actors = self.actors.borrow_mut();
        actors.iter_mut().filter(|a| a.id == id).for_each(with);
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

// A piglin that rests from hunting.
fn piglin() -> Entity<Infallible> {
    let mut e = mob("piglin");
    e.rest_from_hunting();
    e
}

fn young(e: &mut Entity<Infallible>) {
    assert!(e.make_baby());
}

fn called(ops: &[GameOp], mob: i32, call: Call) -> bool {
    ops.contains(&GameOp::Feud { mob, call })
}

#[test]
fn a_robbed_piglin_goes_for_the_thief_it_sees() {
    let w = Waste::default();
    w.gold.set(true);
    w.add(PLAYER_ID, "player", 5.5);
    let mut e = piglin();
    w.run(&mut e, 20);
    assert_eq!(e.enemy(&w), None, "gold keeps the peace");
    e.hear(Call::Robbed {
        player: PLAYER_ID,
        seen: true,
    });
    w.run(&mut e, 1);
    assert_eq!(e.enemy(&w), Some(PLAYER_ID));
    w.run(&mut e, ANGER as u64);
    assert_eq!(e.enemy(&w), None, "the anger ends");
}

#[test]
fn a_thief_behind_a_wall_is_only_noticed_for_broken_gold() {
    let mut w = Waste::default();
    let stone = magnetite_data::blocks::default_state("stone").expect("stone");
    for y in 0..4 {
        for z in -20..20 {
            w.blocks.blocks.insert([3, y, z], stone);
        }
    }
    w.gold.set(true);
    w.add(PLAYER_ID, "player", 6.5);
    let mut e = piglin();
    let robbed = |seen| Call::Robbed {
        player: PLAYER_ID,
        seen,
    };
    e.hear(robbed(true));
    w.run(&mut e, 1);
    assert!(!e.resents());
    e.hear(robbed(false));
    w.run(&mut e, 1);
    assert!(e.resents());
}

#[test]
fn piglins_attack_players_without_gold() {
    let w = Waste::default();
    w.add(PLAYER_ID, "player", 5.5);
    let mut e = piglin();
    w.live(&mut e, 30);
    assert_eq!(e.m().x.target, Some(PLAYER_ID));
    w.gold.set(true);
    w.live(&mut e, 30);
    assert_eq!(e.m().x.target, None, "gold calms it");
}

#[test]
fn a_hit_piglin_calls_the_others() {
    let w = Waste::default();
    w.gold.set(true);
    w.add(PLAYER_ID, "player", 3.5);
    w.add(2, "piglin", 6.5);
    w.add(3, "piglin_brute", 7.5);
    let mut e = piglin();
    w.run(&mut e, 20);
    e.feud_struck(Some(PLAYER_ID));
    let ops = w.run(&mut e, 1);
    assert_eq!(e.enemy(&w), Some(PLAYER_ID));
    assert!(called(&ops, 2, Call::Attack(PLAYER_ID)));
    assert!(called(&ops, 3, Call::Attack(PLAYER_ID)));

    // A hit of another piglin means nothing.
    let mut e = piglin();
    w.run(&mut e, 20);
    e.feud_struck(Some(2));
    assert!(w.run(&mut e, 1).is_empty());
    assert!(!e.resents());
}

#[test]
fn with_universal_anger_they_go_for_every_player() {
    let w = Waste::default();
    w.gold.set(true);
    w.every.set(true);
    w.add(PLAYER_ID, "player", 8.5);
    w.add(8, "player", 2.5);
    w.add(2, "piglin", 6.5);
    let mut e = piglin();
    w.run(&mut e, 20);
    e.feud_struck(Some(PLAYER_ID));
    let ops = w.run(&mut e, 1);
    assert_eq!(e.enemy(&w), Some(8), "the nearest one");
    assert!(called(&ops, 2, Call::AttackPlayers));
}

#[test]
fn a_young_piglin_runs_and_calls_for_help() {
    let w = Waste::default();
    w.gold.set(true);
    w.add(PLAYER_ID, "player", 3.5);
    w.add(2, "piglin", 6.5);
    let mut e = piglin();
    young(&mut e);
    w.run(&mut e, 20);
    e.feud_struck(Some(PLAYER_ID));
    let ops = w.run(&mut e, 1);
    assert!(e.scared());
    assert!(called(&ops, 2, Call::Attack(PLAYER_ID)));
    assert_eq!(e.feud_voice(), Some("retreat"));
    w.run(&mut e, YOUNG_FEAR as u64);
    assert!(!e.scared());
}

#[test]
fn a_rested_piglin_hunts_a_hoglin() {
    let w = Waste::default();
    w.add(4, "hoglin", 6.5);
    let mut e = mob("piglin");
    let hunt = GameOp::HuntHoglin {
        piglin: ME,
        hoglin: 4,
    };
    assert!(w.run(&mut e, 20).contains(&hunt));
    e.hear(Call::Hunt(4));
    w.run(&mut e, 1);
    assert_eq!(e.enemy(&w), Some(4));
    assert!(e.rests_from_hunting());

    let mut e = piglin();
    assert!(w.run(&mut e, 20).is_empty(), "it hunted lately");
    let mut e = mob("piglin");
    e.set_kept("CannotHunt", Some(Tag::Byte(1)));
    assert!(w.run(&mut e, 20).is_empty(), "it may not hunt");
    e.hear(Call::Attack(4));
    w.run(&mut e, 1);
    assert_eq!(e.enemy(&w), None);
}

#[test]
fn only_grown_hoglins_that_may_be_hunted_are_prey() {
    let mut e = mob("hoglin");
    assert!(e.huntable());
    e.set_kept("CannotBeHunted", Some(Tag::Byte(1)));
    assert!(!e.huntable());
    let mut e = mob("hoglin");
    young(&mut e);
    assert!(!e.huntable());
    assert!(!mob("piglin").huntable());
}

#[test]
fn outnumbered_piglins_run_from_hoglins() {
    let w = Waste::default();
    for id in 4..7 {
        w.add(id, "hoglin", f64::from(id));
    }
    w.add(2, "piglin", 2.5);
    let mut e = piglin();
    w.run(&mut e, 20);
    e.feud_struck(Some(4));
    let ops = w.run(&mut e, 1);
    assert!(e.scared());
    assert!(called(&ops, 2, Call::Retreat(4)));

    // It calms down when the odds are even.
    w.change(5, |a| a.pos.x = 90.0);
    w.change(6, |a| a.pos.x = 90.0);
    w.run(&mut e, 21);
    assert!(!e.scared());
}

#[test]
fn piglins_fear_their_zombified_kin() {
    let w = Waste::default();
    w.add(PLAYER_ID, "player", 8.5);
    w.add(5, "zombified_piglin", 4.5);
    let mut e = piglin();
    w.run(&mut e, 20);
    assert!(e.scared());
    assert_eq!(e.enemy(&w), None);
    w.change(5, |a| a.pos.x = 90.0);
    w.run(&mut e, 21);
    assert!(!e.scared());
    assert_eq!(e.enemy(&w), Some(PLAYER_ID));
}

#[test]
fn a_piglin_runs_away_from_what_scares_it() {
    let w = Waste::default();
    w.add(5, "zombified_piglin", 3.5);
    let mut e = piglin();
    w.live(&mut e, 80);
    assert!(e.pos.x < -0.5, "it stands at {}", e.pos.x);
}

#[test]
fn piglins_celebrate_where_their_enemy_fell() {
    let w = Waste::default();
    w.add(4, "hoglin", 6.5);
    let slot = piglin::DATA_IS_DANCING.index;
    let mut dances = 0;
    for round in 0..200 {
        w.now.set(round * 1009);
        let mut e = piglin();
        e.m().x.target = Some(4);
        w.change(4, |a| a.health = 0.0);
        w.run(&mut e, 1);
        assert!(e.parties());
        assert_eq!(e.feud_voice(), Some("celebrate"));
        dances += i32::from(e.meta.get(slot) == Some(&MetaValue::Boolean(true)));
        e.m().x.target = None;
        w.run(&mut e, PARTY as u64);
        assert!(!e.parties());
        assert_ne!(e.meta.get(slot), Some(&MetaValue::Boolean(true)));
    }
    assert!((5..40).contains(&dances), "{dances} of 200 danced");
}

#[test]
fn a_grudge_against_a_player_lasts_until_it_is_forgiven() {
    let w = Waste::default();
    w.gold.set(true);
    w.add(PLAYER_ID, "player", 5.5);
    let mut e = piglin();
    e.hear(Call::Attack(PLAYER_ID));
    w.run(&mut e, 1);
    w.change(PLAYER_ID, |a| a.health = 0.0);
    w.run(&mut e, 1);
    assert!(e.resents());
    e.forgive(Uuid::from_u128(PLAYER_ID as u128));
    assert!(!e.resents());
}

#[test]
fn piglins_look_at_players_with_gold_in_their_hand() {
    let w = Waste::default();
    w.gold.set(true);
    let ingot = magnetite_data::registries::ITEM.id("gold_ingot");
    w.holds.set(ingot.expect("item") as i32);
    w.add(PLAYER_ID, "player", 5.5);
    let mut e = piglin();
    w.run(&mut e, 20);
    assert_eq!(e.feud_voice(), Some("jealous"));
    w.holds.set(0);
    w.run(&mut e, 20);
    assert_eq!(e.feud_voice(), None);
}

#[test]
fn hoglins_hate_warped_fungus() {
    let mut w = Waste::default();
    let fungus = magnetite_data::blocks::default_state("warped_fungus").expect("fungus");
    w.add(PLAYER_ID, "player", 5.5);
    let mut e = mob("hoglin");
    w.live(&mut e, 30);
    assert_eq!(e.m().x.target, Some(PLAYER_ID));
    let at = crate::gameevent::containing(e.pos.to_array());
    w.blocks.blocks.insert([at[0] - 2, at[1], at[2]], fungus);
    w.live(&mut e, 30);
    assert_eq!(e.m().x.target, None);
    assert_eq!(e.enemy(&w), None);
}

#[test]
fn a_soul_campfire_repels_piglins_only_while_it_burns() {
    let lit = magnetite_data::blocks::default_state("soul_campfire").expect("campfire");
    let info = magnetite_data::blocks::block_of_state(lit).expect("block");
    let values = [
        ("facing", "north"),
        ("lit", "false"),
        ("signal_fire", "false"),
        ("waterlogged", "false"),
    ];
    let out = info.state_with(&values).expect("state");
    assert!(repels(lit, "minecraft:piglin_repellents"));
    assert!(!repels(out, "minecraft:piglin_repellents"));
    let torch = magnetite_data::blocks::default_state("soul_torch").expect("torch");
    assert!(repels(torch, "minecraft:piglin_repellents"));
    assert!(!repels(torch, "minecraft:hoglin_repellents"));
}

#[test]
fn hoglins_stand_up_for_each_other() {
    let w = Waste::default();
    w.add(PLAYER_ID, "player", 3.5);
    w.add(4, "hoglin", 6.5);
    let mut e = mob("hoglin");
    w.run(&mut e, 20);
    e.feud_struck(Some(PLAYER_ID));
    let ops = w.run(&mut e, 1);
    assert_eq!(e.enemy(&w), Some(PLAYER_ID));
    assert!(called(&ops, 4, Call::Attack(PLAYER_ID)));

    // A young one runs.
    let mut e = mob("hoglin");
    young(&mut e);
    w.run(&mut e, 20);
    e.feud_struck(Some(PLAYER_ID));
    w.run(&mut e, 1);
    assert!(e.scared());
}

#[test]
fn a_hoglin_retreats_when_piglins_are_too_many() {
    let w = Waste::default();
    for id in 10..12 {
        w.add(id, "piglin", f64::from(id) - 7.0);
    }
    w.add(4, "hoglin", 8.5);
    let mut e = mob("hoglin");
    let mut fx = Vec::new();
    w.run(&mut e, 20);
    e.hoglin_bites(10, &w, &mut fx);
    assert!(!e.scared(), "two against two is fair");
    assert!(called(&ops(&fx), 4, Call::Attack(10)));
    w.add(13, "piglin", 7.0);
    w.run(&mut e, 20);
    fx.clear();
    e.hoglin_bites(10, &w, &mut fx);
    assert!(e.scared());
    assert!(called(&ops(&fx), 4, Call::Retreat(10)));
}

#[test]
fn brutes_attack_players_with_gold() {
    let w = Waste::default();
    w.gold.set(true);
    w.add(PLAYER_ID, "player", 5.5);
    let mut e = mob("piglin_brute");
    w.live(&mut e, 30);
    assert_eq!(e.m().x.target, Some(PLAYER_ID));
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
fn piglins_open_doors_and_shut_them_behind() {
    for name in ["piglin", "piglin_brute"] {
        let shut = walled(false);
        let mut e = mob(name);
        e.m().nav.opens_doors = true;
        // A mob without goals only walks this way.
        e.m().goals = GoalSelector::default();
        let there = Vec3::new(9.5, 0.0, 0.5);
        assert!(crate::mob::nav::move_to(&mut e, &shut, there, 0.6));
        let mut found = Vec::new();
        for _ in 0..120 {
            found.extend(shut.live(&mut e, 1));
            if swings(&found, true) {
                break;
            }
        }
        let way = e.m().nav.moving();
        assert!(
            swings(&found, true),
            "{name} at {:?} on {way:?} after {found:?}",
            e.pos
        );
        let open = walled(true);
        open.now.set(shut.now.get());
        assert!(crate::mob::nav::move_to(&mut e, &open, there, 0.6));
        let mut found = Vec::new();
        for _ in 0..150 {
            found.extend(open.live(&mut e, 1));
        }
        assert!(e.pos.x > 4.0, "{name} walked to {}", e.pos.x);
        assert!(swings(&found, false), "{name} shuts the door");
    }
}

#[test]
fn brutes_walk_back_to_where_they_came_to_life() {
    let w = Waste::default();
    let mut e = mob("piglin_brute");
    w.run(&mut e, 20);
    assert_eq!(e.feud().expect("feuds").home, Some((e.dim, [0, 0, 0])));
    e.pos = Vec3::new(30.5, 0.0, 0.5);
    w.live(&mut e, 2400);
    assert!(e.pos.x < 20.0, "it is still at {}", e.pos.x);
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
fn young_piglins_ride_young_hoglins_for_a_while() {
    let w = Waste::default();
    w.add(4, "hoglin", 5.5);
    w.change(4, |a| a.adult = false);
    let mut e = piglin();
    e.make_baby();
    let mut fx = Vec::new();
    let mut live = |e: &mut Entity<Infallible>, test: &dyn Fn(&VehicleOp) -> bool, most: i32| {
        (0..most).find(|_| {
            w.now.set(w.now.get() + 1);
            fx.clear();
            e.feud_tick(&w, &mut fx);
            let found = |f: &Effect| matches!(f, Effect::Vehicle(op) if test(op));
            e.wanted_ride(&w).is_some() && e.pos.x < 1.0 || fx.iter().any(found)
        })
    };
    let waited = live(&mut e, &|_| false, 1700).expect("it wants to ride");
    assert!(waited >= 199, "after {waited} ticks");
    e.pos.x = 5.2;
    let mounts = |op: &VehicleOp| {
        matches!(
            op,
            VehicleOp::Mount {
                passenger: ME,
                vehicle: 4,
                ..
            }
        )
    };
    assert_eq!(live(&mut e, &mounts, 5), Some(0));
    e.vehicle = Some(4);
    let leaves = |op: &VehicleOp| matches!(op, VehicleOp::Dismount { passenger: ME });
    let rode = live(&mut e, &leaves, 700).expect("it gets off");
    assert!(rode >= 190, "after {rode} ticks");
}

#[test]
fn a_hit_throws_young_riders_off() {
    let w = Waste::default();
    w.add(12, "piglin", 0.5);
    let mut e = mob("hoglin");
    e.make_baby();
    e.passengers = vec![12];
    let mut fx = Vec::new();
    e.feud_tick(&w, &mut fx);
    let off = |f: &Effect| matches!(f, Effect::Vehicle(VehicleOp::Dismount { passenger: 12 }));
    assert!(!fx.iter().any(off));
    e.feud_struck(Some(12));
    e.feud_tick(&w, &mut fx);
    assert!(fx.iter().any(off));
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
