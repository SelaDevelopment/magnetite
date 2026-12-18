// Unit tests of hopping cubes and staring players and the events of mobs.

use super::nav;
use super::new_mob;
use super::turtle::TurtleGoal;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Aabb, Rng, Vec3};
use crate::mob_hooks::escape;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{Answer, CANCELLED, fake, ids};
use crate::thing::{Throwable, throw_item_along};
use magnetite_data::entity_data::{chicken, creeper, enderman};
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::cell::Cell;

const PLAYER: i32 = 9;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    player: Cell<Option<Vec3>>,
    look: Cell<(f32, f32)>,
    disguised: bool,
}

impl World {
    fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(100),
            player: Cell::new(None),
            look: Cell::new((0.0, 0.0)),
            disguised: false,
        }
    }

    fn with_player(x: f64, y: f64, z: f64) -> Self {
        let w = Self::new();
        w.player.set(Some(Vec3::new(x, y, z)));
        w
    }

    // Turns the player to a point.
    fn look_at(&self, at: Vec3) {
        let eye = self.player.get().unwrap() + Vec3::new(0.0, 1.62, 0.0);
        let d = at - eye;
        let flat = (d.x * d.x + d.z * d.z).sqrt();
        let yaw = d.z.atan2(d.x).to_degrees() as f32 - 90.0;
        self.look.set((yaw, -d.y.atan2(flat).to_degrees() as f32));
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
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player(PLAYER)
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player
            .get()
            .filter(|_| id == PLAYER)
            .map(|pos| NearPlayer {
                id,
                pos,
                eye_height: 1.62,
                attackable: true,
            })
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        let kind = magnetite_data::entities::by_name("player").unwrap();
        out.extend(self.player.get().map(|pos| NearEntity {
            id: PLAYER,
            kind: kind.id,
            size: crate::Size::of_id(kind.id),
            pos,
            alive: true,
            attackable: true,
            is_player: true,
            love: false,
            adult: true,
        }));
    }
    fn look_of(&self, id: i32) -> Option<(f32, f32)> {
        (id == PLAYER).then(|| self.look.get())
    }
    fn disguised(&self, _: i32) -> bool {
        self.disguised
    }
}

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).unwrap());
    e.on_ground = true;
    e
}

fn cube(name: &str, size: i32) -> Entity<()> {
    let mut e = mob(name);
    e.set_cube_size(size);
    e
}

fn run(e: &mut Entity<()>, w: &World, ticks: u32) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, &mut fx);
    }
    fx
}

// The ids of the events fired on this thread.
fn kinds() -> Vec<u16> {
    fake::fired().into_iter().map(|(k, _)| k).collect()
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

fn melee(fx: &[Effect]) -> Vec<(i32, f32)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Melee { target, damage, .. }) => Some((*target, *damage)),
            _ => None,
        })
        .collect()
}

fn spawns(fx: &[Effect]) -> Vec<&'static str> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Spawn(s) => Some(s.kind.name),
            _ => None,
        })
        .collect()
}

#[test]
fn a_slime_hops_and_stands_still_between_two_hops() {
    let w = World::new();
    let mut e = cube("slime", 2);
    let (mut hops, mut slid) = (0, 0.0f64);
    let mut grounded = true;
    for _ in 0..400 {
        let before = e.pos;
        run(&mut e, &w, 1);
        if grounded && !e.on_ground {
            hops += 1;
        }
        if grounded && e.on_ground {
            slid = slid.max((e.pos - before).horizontal_distance_sqr().sqrt());
        }
        grounded = e.on_ground;
    }
    assert!((8..=30).contains(&hops), "{hops} hops");
    assert!(slid < 0.1, "it slid {slid} in a tick");
    assert!(e.pos.distance_sqr(Vec3::new(0.5, 0.0, 0.5)) > 1.0);
}

#[test]
fn a_slime_turns_to_a_player_and_hurts_on_touch() {
    let w = World::with_player(6.5, 0.0, 0.5);
    let mut e = cube("slime", 4);
    let fx = run(&mut e, &w, 200);
    assert_eq!(e.m().x.target, Some(PLAYER));
    assert!(e.pos.x > 2.0, "it came closer and stands at {:?}", e.pos);
    let hits = melee(&fx);
    assert!(!hits.is_empty());
    assert!(hits.iter().all(|h| *h == (PLAYER, 4.0)), "{hits:?}");

    let w = World::with_player(1.0, 0.0, 0.5);
    let mut small = cube("slime", 1);
    assert!(melee(&run(&mut small, &w, 60)).is_empty());
    let mut magma = cube("magma_cube", 1);
    assert!(!melee(&run(&mut magma, &w, 60)).is_empty());
}

#[test]
fn a_slime_is_worth_its_size_and_high_players_are_out_of_reach() {
    for size in [1, 2, 4] {
        assert_eq!(cube("slime", size).mob_xp_reward(), size);
    }
    let w = World::with_player(3.5, 8.0, 0.5);
    let mut e = cube("slime", 2);
    run(&mut e, &w, 100);
    assert_eq!(e.m().x.target, None);
}

#[test]
fn plugins_steer_and_stop_a_slime() {
    let w = World::new();
    fake::listen();
    fake::answer_with(ids::CUBE_MOVE, 0, |p| {
        p.double(90.0);
    });
    let mut e = cube("slime", 2);
    run(&mut e, &w, 20);
    assert_eq!(e.yaw, 90.0);
    let mut asked: Vec<i32> = fake::fired()
        .iter()
        .filter(|(k, _)| *k == ids::CUBE_MOVE)
        .map(|(_, p)| {
            let mut r = fake::read(p);
            r.int();
            r.str();
            for _ in 0..3 {
                r.double();
            }
            r.int().unwrap()
        })
        .collect();
    asked.sort_unstable();
    asked.dedup();
    assert_eq!(asked, [0, 2], "it wanders and turns");
    fake::clear_answers();
    refuse(ids::CUBE_MOVE);
    let mut e = cube("slime", 2);
    let (start, yaw) = (e.pos, e.yaw);
    run(&mut e, &w, 100);
    assert!((e.pos - start).length() < 1.0e-6);
    let turned = (e.yaw - yaw).rem_euclid(360.0);
    assert!(turned.min(360.0 - turned) < 0.01, "it turned by {turned}");
    fake::clear_answers();
    refuse(ids::ENTITY_JUMP);
    let mut e = cube("slime", 2);
    run(&mut e, &w, 100);
    assert!(e.pos.y.abs() < 1.0e-6, "a cancelled jump stays down");
    assert!(kinds().contains(&ids::ENTITY_JUMP));
    fake::clear_answers();
}

// The eyes of an enderman.
fn eyes(e: &Entity<()>) -> Vec3 {
    e.pos + Vec3::new(0.0, e.eye_height(), 0.0)
}

fn flag(e: &Entity<()>, index: u8) -> bool {
    matches!(e.meta.get(index), Some(MetaValue::Boolean(true)))
}

#[test]
fn a_stare_angers_an_enderman_and_freezes_it() {
    let w = World::with_player(12.5, 0.0, 0.5);
    let mut e = mob("enderman");
    let calm = e.mob_attribute("movement_speed").unwrap().1;
    w.look.set((90.0, 80.0));
    run(&mut e, &w, 40);
    assert_eq!(e.m().x.target, None, "nobody looks at it");
    w.player.set(Some(e.pos + Vec3::new(12.0, 0.0, 0.0)));
    for _ in 0..12 {
        w.look_at(eyes(&e));
        run(&mut e, &w, 1);
    }
    assert_eq!(e.m().x.target, Some(PLAYER));
    assert!(flag(&e, enderman::DATA_CREEPY.index));
    assert!(flag(&e, enderman::DATA_STARED_AT.index));
    let fast = e.mob_attribute("movement_speed").unwrap().1;
    assert!((fast - calm - 0.15).abs() < 1.0e-6, "{calm} {fast}");
    let stood = e.pos;
    for _ in 0..20 {
        w.look_at(eyes(&e));
        run(&mut e, &w, 1);
    }
    let moved = (e.pos - stood).horizontal_distance_sqr().sqrt();
    assert!(moved < 1.0, "it moved {moved} while the player looked");
    w.look.set((90.0, 80.0));
    run(&mut e, &w, 20);
    assert!(
        e.pos.distance_sqr(w.player.get().unwrap()) < 100.0,
        "it comes once the player looks away"
    );
}

#[test]
fn a_mask_hides_a_stare_and_plugins_decide_about_it() {
    let mut w = World::with_player(12.5, 0.0, 0.5);
    w.disguised = true;
    let stare = |e: &mut Entity<()>, w: &World| {
        for _ in 0..12 {
            w.look_at(eyes(e));
            run(e, w, 1);
        }
        e.m().x.target
    };
    assert_eq!(stare(&mut mob("enderman"), &w), None);
    w.disguised = false;
    fake::listen();
    refuse(ids::ENDERMAN_ATTACK);
    assert_eq!(stare(&mut mob("enderman"), &w), None);
    let mut r = first(ids::ENDERMAN_ATTACK);
    assert_eq!((r.int(), r.int()), (Some(PLAYER), Some(1)));
    fake::clear_answers();
    fake::answer(ids::ENDERMAN_ATTACK, vec![0]);
    w.look.set((90.0, 80.0));
    let mut e = mob("enderman");
    run(&mut e, &w, 12);
    assert_eq!(e.m().x.target, Some(PLAYER), "a plugin set it off");
    fake::fired();
    fake::clear_answers();
}

#[test]
fn a_cancelled_escape_keeps_an_enderman_in_place() {
    let w = World::new();
    fake::listen();
    refuse(ids::ENDERMAN_ESCAPE);
    let mut e = mob("enderman");
    let arrow = DamageSource::projectile("minecraft:arrow", Some(5), true, Vec3::ZERO);
    assert!(!e.hurt(&arrow, 6.0, 1, &mut Vec::new()));
    let at = e.pos;
    e.owed_teleports(&w, &mut Vec::new());
    assert_eq!(e.pos, at);
    assert_eq!(
        first(ids::ENDERMAN_ESCAPE).str().as_deref(),
        Some(escape::INDIRECT)
    );
    fake::clear_answers();
}

#[test]
fn a_cancelled_path_stops_a_mob() {
    let w = World::new();
    let mut e = mob("cow");
    let to = Vec3::new(5.5, 0.0, 0.5);
    assert!(nav::move_to(&mut e, &w, to, 1.0));
    fake::listen();
    refuse(ids::PATHFIND);
    let to = Vec3::new(7.5, 0.0, 0.5);
    assert!(!nav::head_for(&mut e, &w, to, Some(4), 1.0));
    let mut r = first(ids::PATHFIND);
    assert_eq!(
        (r.double(), r.double(), r.double()),
        (Some(7.0), Some(0.0), Some(0.0))
    );
    assert_eq!(r.int(), Some(4));
    fake::clear_answers();
}

#[test]
fn a_turtle_asks_before_it_goes_home() {
    let w = World::new();
    let mut e = mob("turtle");
    e.set_has_egg(true);
    let mut home = TurtleGoal::go_home();
    assert!(super::turtle::can_use(&mut home, &mut e, &w));
    fake::listen();
    refuse(ids::TURTLE);
    assert!(!super::turtle::can_use(&mut home, &mut e, &w));
    assert_eq!(first(ids::TURTLE).int(), Some(0));
    fake::clear_answers();
}

#[test]
fn spells_and_wool_can_be_stopped() {
    let w = World::new();
    fake::listen();
    refuse(ids::SPELL_CAST);
    refuse(ids::WOOL_REGROW);
    let mut evoker = mob("evoker");
    let mut fx = Vec::new();
    evoker.cast_spell(super::spells::SUMMON_VEX, &w, &mut fx);
    assert!(fx.is_empty());
    assert_eq!(
        first(ids::SPELL_CAST).int(),
        Some(i32::from(super::spells::SUMMON_VEX))
    );
    let mut sheep = mob("sheep");
    sheep.m().sheared = true;
    sheep.ate(&mut fx);
    assert!(sheep.m().sheared && fx.is_empty());
    fake::clear_answers();
    sheep.ate(&mut fx);
    assert!(!sheep.m().sheared);
    fake::fired();
}

#[test]
fn a_creeper_is_lit_and_charged_only_when_allowed() {
    fake::listen();
    refuse(ids::CREEPER_IGNITE);
    refuse(ids::CREEPER_POWER);
    let mut e = mob("creeper");
    e.ignite_creeper();
    e.charge_creeper((77, [0.5, 2.0, 0.5]));
    assert!(!e.m().x.ignited && !e.m().x.powered);
    assert_eq!(first(ids::CREEPER_POWER).int(), Some(77));
    fake::clear_answers();
    fake::answer_with(ids::CREEPER_IGNITE, 0, |p| {
        p.int(0);
    });
    e.ignite_creeper();
    assert!(!e.m().x.ignited, "a plugin put it out");
    fake::clear_answers();
    e.ignite_creeper();
    e.charge_creeper((77, [0.5, 2.0, 0.5]));
    assert!(e.m().x.ignited && e.m().x.powered);
    assert!(flag(&e, creeper::DATA_IS_IGNITED.index));
    fake::fired();
    e.ignite_creeper();
    assert!(kinds().is_empty(), "a burning creeper is not lit again");
    fake::clear_answers();
}

#[test]
fn plugins_change_and_stop_the_phases_of_the_dragon() {
    use super::Phase;
    let mut e = mob("ender_dragon");
    let phase = |e: &Entity<_>| e.dragon().unwrap().phase();
    assert_eq!(phase(&e), Phase::Hover);
    e.set_phase(Phase::Hold);
    fake::listen();
    e.set_phase(Phase::Hold);
    assert!(kinds().is_empty(), "the same phase is no change");
    e.set_phase(Phase::Strafe);
    let mut r = first(ids::DRAGON_PHASE);
    assert_eq!((r.int(), r.int()), (Some(0), Some(1)));
    fake::answer_with(ids::DRAGON_PHASE, 0, |p| {
        p.int(Phase::Charging as i32);
    });
    e.set_phase(Phase::Landing);
    assert_eq!(phase(&e), Phase::Charging);
    fake::clear_answers();
    refuse(ids::DRAGON_PHASE);
    e.set_phase(Phase::Landing);
    assert_eq!(phase(&e), Phase::Charging);
    e.dragon_dies(0);
    assert!(e.is_alive(), "it lives on without its last phase");
    fake::fired();
    fake::clear_answers();
    for id in 0..11 {
        assert_eq!(Phase::of(id).map(|p| p as i32), Some(id));
    }
}

#[test]
fn a_new_dragon_tells_the_phases_it_starts_with() {
    use super::{Phase, first_phases};
    fake::listen();
    let new = || {
        let kind = magnetite_data::entities::by_name("ender_dragon").unwrap();
        new_mob(1, kind, Vec3::new(0.5, 80.0, 0.5), Rng::new(3)).unwrap()
    };
    let mut e = new();
    e.enter_phase(Phase::Hold);
    let e = first_phases(e, 2).expect("the dragon");
    assert_eq!(e.dragon().unwrap().phase(), Phase::Hold);
    let told = |fired: Vec<(u16, Vec<u8>)>| -> Vec<[i32; 2]> {
        let mine = fired.iter().filter(|f| f.0 == ids::DRAGON_PHASE);
        mine.map(|f| {
            let tail = &f.1[f.1.len() - 8..];
            [0, 4].map(|at| i32::from_le_bytes(tail[at..at + 4].try_into().unwrap()))
        })
        .collect()
    };
    assert_eq!(told(fake::fired()), [[-1, 10], [10, 0]]);
    let e = first_phases(new(), 2).expect("the dragon");
    assert_eq!(e.dragon().unwrap().phase(), Phase::Hover);
    assert_eq!(told(fake::fired()), [[-1, 10]]);
    fake::clear_answers();
}

#[test]
fn a_trap_springs_for_the_players_around_it() {
    let w = World::with_player(6.0, 0.0, 0.5);
    let mut e = mob("skeleton_horse");
    e.set_horse_trap(true);
    fake::listen();
    refuse(ids::HORSE_TRAP);
    let mut fx = Vec::new();
    assert!(e.trap_bait(&w));
    e.spring_trap(&w, &mut fx);
    assert!(e.is_horse_trap() && fx.is_empty());
    let mut r = first(ids::HORSE_TRAP);
    assert_eq!((r.int(), r.int()), (Some(1), Some(PLAYER)));
    fake::clear_answers();
    e.spring_trap(&w, &mut fx);
    assert!(!e.is_horse_trap());
    fake::fired();
}

// Throws an item at the floor until it breaks.
fn drop_item(what: Throwable, item: Option<ItemStack>) -> Vec<Effect> {
    let w = World::new();
    let down = (Vec3::new(0.5, 3.0, 0.5), Vec3::new(0.0, -1.0, 0.0));
    let mut e: Entity<()> = spawned(throw_item_along(
        8,
        what,
        down,
        (0.6, 0.0),
        Some(PLAYER),
        true,
        Rng::new(3),
    ));
    if let Some(i) = &item {
        crate::thing::set_thrown_item(&mut e, i);
    }
    let mut fx = Vec::new();
    for _ in 0..40 {
        if e.removed {
            break;
        }
        e.tick_thing(&w, &mut fx);
    }
    assert!(e.removed, "it never broke");
    fx
}

fn level_events(fx: &[Effect]) -> Vec<(i32, i32)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::LevelEvent { event, data, .. }) => Some((*event, *data)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_bottle_of_experience_splashes_and_plugins_set_its_worth() {
    let fx = drop_item(Throwable::ExperienceBottle, None);
    assert_eq!(level_events(&fx), [(2002, -13083194), (1053, 0)]);
    let worth = |fx: &[Effect]| -> i32 {
        fx.iter()
            .filter_map(|f| match f {
                Effect::Game(GameOp::Award(a)) => Some(a),
                _ => None,
            })
            .inspect(|a| {
                let who = (a.reason, a.trigger);
                assert_eq!(who, (crate::OrbReason::ExpBottle, Some(PLAYER)));
            })
            .map(|a| a.amount)
            .sum()
    };
    assert!((3..=11).contains(&worth(&fx)));
    fake::listen();
    fake::answer_with(ids::EXP_BOTTLE, 0, |p| {
        p.int(0).int(0);
    });
    let fx = drop_item(Throwable::ExperienceBottle, None);
    assert_eq!(level_events(&fx), [(1053, 0)]);
    assert_eq!(worth(&fx), 0);
    let mut r = first(ids::EXP_BOTTLE);
    assert_eq!((r.int(), r.int()), (Some(-1), Some(1)), "it hit a block");
    assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(-1), Some(0)));
    assert_eq!(r.int(), Some(1), "from above");
    assert!((3..=11).contains(&r.int().unwrap()));
    fake::clear_answers();
}

#[test]
fn plugins_choose_what_hatches_from_an_egg() {
    fake::listen();
    fake::answer_with(ids::EGG_HATCH, 0, |p| {
        p.int(1).int(3).str("minecraft:cow");
    });
    let fx = drop_item(Throwable::Egg, None);
    assert_eq!(spawns(&fx), ["minecraft:cow"; 3]);
    assert_eq!(first(ids::EGG_HATCH).int(), Some(PLAYER));
    fake::answer_with(ids::EGG_HATCH, 0, |p| {
        p.int(0).int(3).str("minecraft:cow");
    });
    assert!(spawns(&drop_item(Throwable::Egg, None)).is_empty());
    fake::fired();
    fake::clear_answers();
}

#[test]
fn a_colored_egg_hatches_its_own_chicken() {
    let id = magnetite_data::registries::ITEM.id("brown_egg").unwrap() as i32;
    let warm = magnetite_data::network::registry("minecraft:chicken_variant")
        .and_then(|r| r.id_of("minecraft:warm"))
        .unwrap() as i32;
    fake::listen();
    fake::answer_with(ids::EGG_HATCH, 0, |p| {
        p.int(1).int(1).str("minecraft:chicken");
    });
    let fx = drop_item(Throwable::Egg, Some(ItemStack::new(id, 1)));
    let chick = fx.iter().find_map(|f| match f {
        Effect::Spawn(s) => s.meta.get(chicken::DATA_VARIANT_ID.index).cloned(),
        _ => None,
    });
    assert!(matches!(chick, Some(MetaValue::ChickenVariant(v)) if v == warm));
    fake::fired();
    fake::clear_answers();
}

#[test]
fn a_stopped_rocket_vanishes_without_a_bang() {
    let w = World::new();
    fake::listen();
    refuse(ids::FIREWORK_EXPLODE);
    let item = ItemStack::new(
        magnetite_data::registries::ITEM
            .id("firework_rocket")
            .unwrap() as i32,
        1,
    );
    let mut e: Entity<()> = spawned(crate::firework::new_firework(
        8,
        item,
        Vec3::new(0.5, 30.0, 0.5),
        None,
        false,
        None,
        None,
        Rng::new(3),
    ));
    let mut fx = Vec::new();
    for _ in 0..80 {
        if e.removed {
            break;
        }
        e.tick_ext(&w, &mut fx);
    }
    assert!(e.removed);
    assert!(kinds().contains(&ids::FIREWORK_EXPLODE));
    fake::clear_answers();
}

#[test]
fn plugins_set_the_anger_of_a_zombified_piglin() {
    let w = World::with_player(4.5, 0.0, 0.5);
    fake::listen();
    fake::answer_with(ids::PIGLIN_ANGER, 0, |p| {
        p.int(50);
    });
    let mut e = mob("zombified_piglin");
    e.m().x.target = Some(PLAYER);
    e.anger_tick(&w, &mut Vec::new());
    assert_eq!(e.anger().unwrap().end, w.game_time() + 50);
    fake::clear_answers();
    refuse(ids::PIGLIN_ANGER);
    let mut e = mob("zombified_piglin");
    e.m().x.target = Some(PLAYER);
    e.anger_tick(&w, &mut Vec::new());
    assert!(!e.raging(&w));
    fake::fired();
    fake::clear_answers();
}
