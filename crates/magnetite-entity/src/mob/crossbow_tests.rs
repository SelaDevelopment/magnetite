// Unit tests of pillagers and piglins with a crossbow.

use super::{CrossbowAttack, MOST_LOADED, angle, charged, set_charged, turned};
use crate::entity::{Effect, Entity, Level, NearPlayer, spawned};
use crate::fresh::Fresh;
use crate::item_info::item_name;
use crate::math::{Rng, Vec3};
use crate::mob::equip::{MAINHAND, OFFHAND};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::thing::{Pickup, ThingKind};
use magnetite_data::entity_data::pillager::IS_CHARGING_CROSSBOW;
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::cell::Cell;

const PLAYER: i32 = 30;

struct Range {
    blocks: TestWorld,
    now: Cell<u64>,
    player: Option<Vec3>,
}

impl Range {
    fn new(x: f64) -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(0),
            player: Some(Vec3::new(x, 0.0, 0.5)),
        }
    }
}

impl BlockView for Range {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Range {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player(PLAYER)
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|_| id == PLAYER).map(|pos| NearPlayer {
            id,
            pos,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.player(id)
    }
}

fn crossbow(enchants: &[(&str, i32)]) -> ItemStack {
    crate::enchant_fx::enchanted_stack("crossbow", enchants)
}

fn shooter(name: &str, bow: ItemStack) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).expect("a type");
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(new_mob(7, kind, at, Rng::new(5)).expect("a mob"));
    e.on_ground = true;
    e.set_equipment(MAINHAND, bow);
    e.m().x.target = Some(PLAYER);
    e
}

fn charging(e: &Entity<()>) -> bool {
    e.meta.get(IS_CHARGING_CROSSBOW.index) == Some(&MetaValue::Boolean(true))
}

fn step(e: &mut Entity<()>, w: &Range, fx: &mut Vec<Effect>) {
    w.now.set(w.now.get() + 1);
    e.m().x.target = w.player.map(|_| PLAYER);
    e.tick_mob(w, fx);
}

// Runs until something flies and returns it with the ticks it took.
fn until_shot(e: &mut Entity<()>, w: &Range) -> (Vec<Fresh>, u32) {
    for t in 1..=200 {
        let mut fx = Vec::new();
        step(e, w, &mut fx);
        let shots: Vec<Fresh> = fx
            .into_iter()
            .filter_map(|f| match f {
                Effect::Spawn(s) => Some(*s),
                _ => None,
            })
            .collect();
        if !shots.is_empty() {
            return (shots, t);
        }
    }
    (Vec::new(), 0)
}

#[test]
fn a_pillager_loads_waits_and_shoots() {
    let w = Range::new(6.5);
    let mut e = shooter("pillager", crossbow(&[]));
    let mut pulls = 0;
    let mut fx = Vec::new();
    while charged(&e.equipment(MAINHAND)).is_empty() && pulls < 100 {
        step(&mut e, &w, &mut fx);
        pulls += i32::from(charging(&e));
    }
    assert_eq!(pulls, 25, "it shows the pull while it loads");
    assert!(!charging(&e), "the string is back");
    assert!(!e.using_item());
    let load = charged(&e.equipment(MAINHAND));
    assert_eq!(load.len(), 1);
    assert_eq!(item_name(load[0].item), "arrow");
    let spawned = fx.iter().any(|f| matches!(f, Effect::Spawn(_)));
    assert!(!spawned, "not yet");
    let (shots, waited) = until_shot(&mut e, &w);
    assert!((20..=41).contains(&waited), "after {waited} ticks");
    assert_eq!(shots.len(), 1);
    assert!((1.2..2.0).contains(&shots[0].vel.length()));
    assert!(shots[0].vel.x > 1.0, "toward the player");
    let kind = shots[0].thing().map(|t| &t.kind);
    let left = matches!(
        kind,
        Some(ThingKind::Arrow {
            pickup: Pickup::No,
            ..
        })
    );
    assert!(left, "nobody picks up the arrow of a mob");
    let bow = e.equipment(MAINHAND);
    assert!(charged(&bow).is_empty());
    assert_eq!(crate::item_info::damage(&bow), 1);
}

#[test]
fn quick_charge_and_multishot_count() {
    let w = Range::new(6.5);
    let bow = crossbow(&[("quick_charge", 3), ("multishot", 1)]);
    let mut e = shooter("pillager", bow);
    let mut pulls = 0;
    let mut fx = Vec::new();
    while charged(&e.equipment(MAINHAND)).is_empty() && pulls < 100 {
        step(&mut e, &w, &mut fx);
        pulls += i32::from(charging(&e));
    }
    assert_eq!(pulls, 10);
    assert_eq!(charged(&e.equipment(MAINHAND)).len(), 3);
    let (shots, _) = until_shot(&mut e, &w);
    assert_eq!(shots.len(), 3);
    let side = |i: usize| shots[i].vel.z / shots[i].vel.x;
    assert!(side(1) * side(2) < 0.0, "one to each side");
    let angles: Vec<f64> = (0..3).map(|i| angle(i, 3, 10.0)).collect();
    assert_eq!(angles, [0.0, -10.0, 10.0]);
    assert_eq!(angle(0, 1, 10.0), 0.0);
    let d = turned(Vec3::new(1.0, 0.0, 0.0), 90.0);
    assert!(d.x.abs() < 1.0e-9 && d.z.abs() > 0.999);
}

#[test]
fn a_rocket_in_the_other_hand_is_used_up() {
    let w = Range::new(6.5);
    let mut e = shooter("pillager", crossbow(&[]));
    let rocket = magnetite_data::registries::ITEM
        .id("firework_rocket")
        .expect("a rocket");
    e.set_equipment(OFFHAND, ItemStack::new(rocket as i32, 2));
    let (shots, _) = until_shot(&mut e, &w);
    assert_eq!(shots.len(), 1);
    assert_eq!(shots[0].kind.name, "minecraft:firework_rocket");
    assert_eq!(e.equipment(OFFHAND).count, 1);
    assert_eq!(crate::item_info::damage(&e.equipment(MAINHAND)), 3);
}

#[test]
fn a_pillager_walks_up_to_a_far_target_and_lowers_the_crossbow_without_one() {
    let mut w = Range::new(16.5);
    let mut e = shooter("pillager", crossbow(&[]));
    let mut fx = Vec::new();
    for _ in 0..20 {
        step(&mut e, &w, &mut fx);
    }
    assert!(e.pos.x > 0.8, "it walks");
    assert!(!charging(&e), "too far to load");
    w.player = Some(e.pos + Vec3::new(5.0, 0.0, 0.0));
    for _ in 0..14 {
        step(&mut e, &w, &mut fx);
    }
    assert!(charging(&e));
    w.player = None;
    for _ in 0..4 {
        step(&mut e, &w, &mut fx);
    }
    assert!(!charging(&e) && !e.using_item());
}

#[test]
fn a_piglin_backs_up_and_shoots() {
    let w = Range::new(2.0);
    let mut e = shooter("piglin", crossbow(&[]));
    let mut goal = CrossbowAttack::new();
    let mut fx = Vec::new();
    assert!(goal.can_use(&mut e, &w));
    for _ in 0..160 {
        e.m().x.target = Some(PLAYER);
        goal.tick(&mut e, &w, &mut fx);
    }
    let shots = fx.iter().filter(|f| matches!(f, Effect::Spawn(_))).count();
    assert!(shots >= 2, "{shots} shots");
    assert!(!e.m().nav.is_done(), "it backs up from a close player");
    // It holds still at a good distance.
    let w = Range::new(6.5);
    goal.tick(&mut e, &w, &mut fx);
    assert!(e.m().nav.is_done());
    // Far away it comes closer before it loads.
    let w = Range::new(12.5);
    let mut goal = CrossbowAttack::new();
    e.stop_using(&mut fx);
    goal.tick(&mut e, &w, &mut fx);
    assert!(!e.m().nav.is_done() && !e.using_item());
    goal.stop(&mut e, &w, &mut fx);
    assert_eq!(e.m().x.target, Some(PLAYER), "its brain keeps the target");
    e.set_equipment(MAINHAND, ItemStack::empty());
    assert!(!goal.can_use(&mut e, &w));
}

#[test]
fn a_crossbow_holds_only_so_many_projectiles() {
    let arrow = crate::mob::brain::item_id("minecraft:arrow");
    let mut bow = crossbow(&[]);
    set_charged(&mut bow, vec![ItemStack::new(arrow, 1); 3]);
    assert_eq!(charged(&bow).len(), 3);
    set_charged(&mut bow, vec![ItemStack::new(arrow, 1); MOST_LOADED + 5]);
    assert_eq!(charged(&bow).len(), MOST_LOADED);
}
